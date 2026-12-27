//! What `--replay` opens, in both binaries: a replay file, or a golden
//! fixture played as a one-frame recording; and the [`Writer`] both write
//! one with.
//!
//! A golden fixture (`crates/dmm-lib/tests/golden/<device-id>/<case>.yaml`)
//! holds one real frame as `raw_hex`, or, for a family whose replies are
//! text, as `raw_text`: the reply as the meter sent it, in a YAML literal
//! block. The directory the fixture sits in names the
//! meter. That is everything a one-frame replay needs, so a fixture opens as
//! one and shows how the apps render that frame — a meter nobody here owns
//! included. The fixture's other fields are what the golden test expects the
//! frame to parse to; playback parses the frame itself.

use crate::export::{ReadError, ReadReason};
use dmm_lib::error::{Error, Result};
use dmm_lib::measurement::Measurement;
use dmm_lib::protocol::registry;
use dmm_lib::replay::{self, Replay};
use dmm_lib::transport::Link;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

/// When `replay` was recorded, from its `# recorded:` header line.
///
/// `dmm-lib` keeps the line as written, having no date library of its own;
/// turning it into a session origin is the apps' job.
pub fn recorded_at(replay: &Replay) -> std::result::Result<SystemTime, ReadError> {
    crate::wall_time::parse(&replay.recorded).map_err(|e| {
        let text = format!("# recorded: {}", replay.recorded);
        ReadError::whole(not_a_date(&text, e))
    })
}

/// `t` as a replay's `# recorded:` header line holds it, and [`recorded_at`]
/// reads it back: RFC 3339 to the millisecond.
pub fn recorded_text(t: SystemTime) -> String {
    crate::wall_time::rfc3339_millis(t)
}

/// Writes a replay file a reading at a time, for both binaries: dmm-cli as
/// it streams, dmm-gui over its buffer. The lines come from
/// [`dmm_lib::replay`], which also parses them; this owns how they are put
/// together.
///
/// The header goes out with the first frame, dated from that frame's wall
/// time, so a copy of a replay keeps the times it was measured at. Offsets
/// count session time from the first frame's timestamp rather than wall
/// time, so a recording made on a scaled or preseeded clock plays back at the
/// spacing its readings arrived at, and a recording starts at zero however
/// long the meter took to answer. A marker goes after its frame.
#[derive(Debug)]
pub struct Writer {
    device: String,
    model: Option<String>,
    link: Option<Link>,
    query: Option<String>,
    /// Whether the family's payloads are text, which are then written as
    /// what the meter sent rather than as hex bytes.
    text: bool,
    view: Option<String>,
    /// The first frame's session time, once written.
    first: Option<Instant>,
}

/// A reading with no frame behind it, which a replay can't hold: a bare
/// offset is a line [`Replay::parse`] refuses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoFrame;

impl Writer {
    /// A replay of the meter registered as `device`, under the name it
    /// reported (`model`), over `link`.
    pub fn new(device: impl Into<String>, model: Option<String>, link: Option<Link>) -> Self {
        let device = device.into();
        let (query, text) = registry::find_device(&device)
            .map(|entry| {
                let protocol = (entry.new_protocol)();
                (
                    protocol.recording_query().map(str::to_string),
                    protocol.text_payloads(),
                )
            })
            .unwrap_or_default();
        Self {
            device,
            model,
            link,
            query,
            text,
            view: None,
            first: None,
        }
    }

    /// The graph view the recording is saved with, passed through: the
    /// viewer's business, not the file's.
    pub fn set_view(&mut self, view: Option<String>) {
        self.view = view;
    }

    /// Replace the query line the writer adds; a replay re-export keeps the
    /// query its frames were recorded under instead of today's.
    pub fn set_query(&mut self, query: Option<String>) {
        self.query = query;
    }

    /// Append `m`'s frame to `out`, with the number and note of the marker
    /// on it, if any; the header first when it is the first frame. A reading
    /// without a frame writes nothing, header included.
    pub fn push(
        &mut self,
        out: &mut String,
        m: &Measurement,
        marker: Option<(u32, &str)>,
    ) -> std::result::Result<(), NoFrame> {
        if m.raw_payload.is_empty() {
            return Err(NoFrame);
        }
        let first = match self.first {
            Some(first) => first,
            None => {
                let recorded = recorded_text(m.wall_time);
                out.push_str(&replay::header_with_query(
                    &self.device,
                    &recorded,
                    self.model.as_deref(),
                    self.link,
                    self.query.as_deref(),
                ));
                if let Some(view) = &self.view {
                    out.push_str(&replay::view_line(view));
                }
                *self.first.insert(m.timestamp)
            }
        };
        let offset = m.timestamp.saturating_duration_since(first);
        out.push_str(&replay::sample_line(offset, &m.raw_payload, self.text));
        if let Some((number, note)) = marker {
            out.push_str(&replay::marker_line(offset, number, note));
        }
        Ok(())
    }
}

/// Why `text`, meant as an RFC 3339 date, was refused — a replay's header or
/// an export's timestamp cell.
pub(crate) fn not_a_date(text: &str, e: jiff::Error) -> ReadReason {
    ReadReason::NotADate {
        text: text.to_string(),
        detail: e.to_string(),
    }
}

/// Open `path` as a recording: a golden fixture when it is a `.yaml` file,
/// else a replay file.
pub fn load(path: &Path) -> Result<Replay> {
    if path.extension().is_none_or(|e| e != "yaml") {
        return Replay::load(path);
    }
    let fail = |message: String| Error::Replay(format!("{}: {message}", path.display()));
    let text = std::fs::read_to_string(path).map_err(|e| fail(e.to_string()))?;
    let dir = path
        .canonicalize()
        .ok()
        .and_then(|p| Some(p.parent()?.file_name()?.to_string_lossy().into_owned()))
        .unwrap_or_default();
    fixture(&dir, &text).map_err(fail)
}

/// A golden fixture's text as a one-frame recording of the meter `dir_name`
/// names, recorded now: a fixture is a snapshot, and reads as one just taken.
fn fixture(dir_name: &str, text: &str) -> std::result::Result<Replay, String> {
    let device = registry::resolve_device(dir_name).ok_or_else(|| {
        format!(
            "a golden fixture's directory must be named after a device id, \
             e.g. `ut61eplus`; `{dir_name}` is not one"
        )
    })?;
    // At column 0 only: a capture report's samples carry `raw_hex` and
    // `raw_text` too, indented under their step, and one of those is not the
    // frame this file is about.
    let lines: Vec<&str> = text.lines().collect();
    let top_at = |key: &str| lines.iter().position(|line| line.starts_with(key));
    let payload = match (top_at("raw_text:"), top_at("raw_hex:")) {
        (Some(_), Some(_)) => {
            return Err("both a `raw_text:` and a `raw_hex:` line; a sample is one".to_string());
        }
        (Some(at), None) => raw_text_payload(&lines[at..])?,
        (None, Some(at)) => {
            let hex = lines[at]
                .strip_prefix("raw_hex:")
                .ok_or_else(|| "no `raw_hex:` value".to_string())?;
            decode_hex(unquote(hex.trim()))?
        }
        (None, None) => {
            return Err(
                "no top-level `raw_hex:` or `raw_text:` line; is this a golden fixture?"
                    .to_string(),
            );
        }
    };
    let recorded = recorded_text(SystemTime::now());
    // The poll the sample answers, when the fixture says: a sample taken
    // under an earlier poll keeps decoding after the live one changes. One
    // without the line answers the family's current poll.
    let recorded_query = text
        .lines()
        .find_map(|line| line.strip_prefix("query:"))
        .map(|q| unquote(q.trim()).to_string());
    let protocol = (device.new_protocol)();
    let text_payloads = protocol.text_payloads();
    let query = recorded_query
        .as_deref()
        .or_else(|| protocol.recording_query());
    let mut recording = replay::header_with_query(device.id, &recorded, None, None, query);
    recording.push_str(&replay::sample_line(
        Duration::ZERO,
        &payload,
        text_payloads,
    ));
    let mut recording = Replay::parse(&recording).map_err(|e| e.to_string())?;
    // A fixture doesn't record its link. Left alone, it would read as a cable
    // recording, as a replay file with no `# link:` line does.
    recording.link = None;
    Ok(recording)
}

/// A fixture's payload from its `raw_text` line and the lines after it: a
/// literal block (`|` with the reply's own last line break, `|-` without
/// one) holds the reply as the meter sent it, an indented line per reply
/// line and an empty line for an empty one. Any other form is refused: an
/// ending nobody agreed on must not read as the reply.
fn raw_text_payload(lines: &[&str]) -> std::result::Result<Vec<u8>, String> {
    let indicator = lines[0]
        .strip_prefix("raw_text:")
        .ok_or_else(|| "no `raw_text:` value".to_string())?
        .trim();
    if indicator == "|" || indicator == "|-" {
        let body = &lines[1..];
        let end = body
            .iter()
            .position(|l| !l.is_empty() && !l.starts_with([' ', '\t']))
            .unwrap_or(body.len());
        let block = &body[..end];
        let first = block
            .iter()
            .find(|l| !l.is_empty())
            .ok_or_else(|| "`raw_text` block has no lines".to_string())?;
        let indent = first.len() - first.trim_start_matches(' ').len();
        let pad = " ".repeat(indent);
        let mut text = String::new();
        for line in block {
            match line.strip_prefix(&pad) {
                Some(rest) => {
                    text.push_str(rest);
                    text.push('\n');
                }
                None if line.is_empty() => text.push('\n'),
                None => {
                    return Err(
                        "a `raw_text` block line is indented less than the block".to_string()
                    );
                }
            }
        }
        // Clip chomping: trailing empty lines belong to the file, and the
        // reply keeps exactly one last line break, its own.
        while text.ends_with('\n') {
            text.pop();
        }
        if indicator == "|" && !text.is_empty() {
            text.push('\n');
        }
        return Ok(text.into_bytes());
    }
    Err("`raw_text` holds neither a `|` nor a `|-` block".to_string())
}

/// `value` without one pair of surrounding YAML quotes.
fn unquote(value: &str) -> &str {
    ['"', '\'']
        .iter()
        .find_map(|&q| value.strip_prefix(q)?.strip_suffix(q))
        .unwrap_or(value)
}

/// The bytes of `hex`, spaces or not, as the golden test reads them.
fn decode_hex(hex: &str) -> std::result::Result<Vec<u8>, String> {
    let digits: Vec<char> = hex.chars().filter(|c| !c.is_whitespace()).collect();
    if digits.is_empty() {
        return Err("`raw_hex` is empty".to_string());
    }
    if !digits.len().is_multiple_of(2) {
        return Err(format!("`raw_hex` has an odd number of digits: {hex}"));
    }
    digits
        .chunks(2)
        .map(|pair| {
            let byte: String = pair.iter().collect();
            u8::from_str_radix(&byte, 16)
                .map_err(|_| format!("`raw_hex`: `{byte}` is not a hex byte"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use dmm_lib::Clock;
    use std::path::PathBuf;

    /// A reading on the meter's frame, `ms` after `at`.
    fn frame_at(at: Instant, ms: u64) -> Measurement {
        let mut m = dmm_lib::protocol::make_test_measurement(
            0x02,
            0x30,
            b" 1.6109",
            (0x03, 0x02),
            (0x30, 0x30, 0x30),
        );
        m.timestamp = at + Duration::from_millis(ms);
        m
    }

    /// The header goes out once, with the first frame, and offsets count
    /// from that frame wherever the session was; a marker follows its frame.
    #[test]
    fn the_writer_heads_the_first_frame_and_counts_from_it() {
        let at = Instant::now();
        let mut writer = Writer::new("ut61eplus", None, None);
        writer.set_view(Some("{}".to_string()));
        let mut out = String::new();
        writer.push(&mut out, &frame_at(at, 1000), None).unwrap();
        writer
            .push(&mut out, &frame_at(at, 1250), Some((3, "load on")))
            .unwrap();
        // A third frame, so "from the first" and "from the one before"
        // differ: 600 ms against 350.
        writer.push(&mut out, &frame_at(at, 1600), None).unwrap();
        let replay = Replay::parse(&out).expect("parses back");
        assert_eq!(replay.duration(), Duration::from_millis(600));
        for offset in [0, 250, 600] {
            let line = replay::sample_line(
                Duration::from_millis(offset),
                &frame_at(at, 0).raw_payload,
                false,
            );
            assert!(out.contains(&line), "no {line:?} in {out}");
        }
        assert_eq!(replay.view.as_deref(), Some("{}"));
        assert_eq!(
            replay.markers,
            [dmm_lib::replay::ReplayMarker {
                offset: Duration::from_millis(250),
                number: 3,
                note: "load on".to_string(),
            }]
        );
        assert_eq!(out.matches("# dmm-replay").count(), 1);
    }

    /// A polled family whose query may change records it for future
    /// decoders; a family with no such query writes no line.
    #[test]
    fn the_writer_records_the_polls_query() {
        let mut m = frame_at(Instant::now(), 0);
        m.raw_payload = b"sample".to_vec();
        let mut writer = Writer::new("opendm40", None, Some(Link::UsbCable));
        let mut out = String::new();
        writer.push(&mut out, &m, None).unwrap();
        let replay = Replay::parse(&out).expect("parses back");
        // The poll moves between releases; the writer's own source is the
        // expected value, so the test follows it.
        let query = (registry::find_device("opendm40").unwrap().new_protocol)()
            .recording_query()
            .unwrap();
        assert_eq!(replay.query.as_deref(), Some(query));
        let mut other = String::new();
        Writer::new("ut61eplus", None, None)
            .push(&mut other, &m, None)
            .unwrap();
        assert!(!other.contains("# query:"), "{other}");
    }

    /// A reading with no frame writes nothing, not even the header: a file
    /// begun on it would hold a header and no frame.
    #[test]
    fn a_frameless_reading_writes_nothing() {
        let mut m = frame_at(Instant::now(), 0);
        m.raw_payload.clear();
        let mut writer = Writer::new("ut61eplus", None, None);
        let mut out = String::new();
        assert_eq!(writer.push(&mut out, &m, None), Err(NoFrame));
        assert!(out.is_empty(), "{out}");
    }

    /// Both binaries word a bad header date with this one message.
    #[test]
    fn a_bad_recorded_date_names_the_header_line() {
        let mut text = replay::header("ut61eplus", "yesterday", None, None);
        text.push_str(&replay::sample_line(Duration::ZERO, &[0x02, 0x03], false));
        let replay = Replay::parse(&text).unwrap();
        let err = recorded_at(&replay).unwrap_err().to_string();
        assert!(
            err.starts_with("`# recorded: yesterday` is not an RFC 3339 date: "),
            "got {err}"
        );
        let good = replay::header("ut61eplus", "2026-10-31T10:00:00.000+01:00", None, None);
        let replay =
            Replay::parse(&(good + &replay::sample_line(Duration::ZERO, &[2, 3], false))).unwrap();
        assert!(recorded_at(&replay).is_ok());
    }

    /// The frame of dmm-lib's `ut61eplus/dcv_battery` fixture.
    const FIXTURE: &str = "\
# DC V across a battery
raw_hex: \"02 30 20 31 2E 36 31 30 39 03 02 30 30 30\"
mode: \"DC V\"
value: \"1.6109\"
";

    const FRAME: [u8; 14] = [
        0x02, 0x30, 0x20, 0x31, 0x2E, 0x36, 0x31, 0x30, 0x39, 0x03, 0x02, 0x30, 0x30, 0x30,
    ];

    /// The one frame a recording plays, decoded.
    fn first_reading(replay: &Replay) -> dmm_lib::measurement::Measurement {
        replay
            .open(Clock::manual())
            .expect("opens")
            .request_measurement()
            .expect("a reading")
    }

    #[test]
    fn a_fixture_plays_its_frame_as_the_meter_its_directory_names() {
        let replay = fixture("ut61eplus", FIXTURE).expect("a fixture");
        assert_eq!(replay.device.id, "ut61eplus");
        let m = first_reading(&replay);
        assert_eq!(m.mode, "DC V");
        assert_eq!(m.value.to_string(), "1.6109");
        assert_eq!(m.raw_payload, FRAME);
    }

    /// A Bluetooth meter's fixture said "USB cable" in the top bar.
    #[test]
    fn a_fixture_names_no_link() {
        assert_eq!(fixture("ut61eplus", FIXTURE).expect("a fixture").link, None);
    }

    /// A fixture's `query:` line is the poll its sample answers, played back
    /// as a replay's `# query:` line is.
    #[test]
    fn a_fixture_query_decides_how_its_frame_is_read() {
        let text = FIXTURE.replace(
            "raw_hex:",
            "query: 'READ?;UNIT:TEMP?;VOLT:RANG:AUTO?;CONF?'\nraw_hex:",
        );
        let replay = fixture("ut61eplus", &text).expect("a fixture");
        assert_eq!(
            replay.query.as_deref(),
            Some("READ?;UNIT:TEMP?;VOLT:RANG:AUTO?;CONF?")
        );
        // A family with no poll of its own writes none when the line is absent.
        assert_eq!(fixture("ut61eplus", FIXTURE).unwrap().query, None);
    }

    /// A text family's fixture holds its reply as the meter sent it, in the
    /// literal block a report writes it in.
    #[test]
    fn a_text_fixture_plays_its_reply() {
        let payload = "\"POW AUTO,AUTO\";C;1;1;1;1;1;0;+6.5E-10;AUTO,+6.000000E+00;AUTO,+6.000000E-04;+9.9000000E+37;DC;0\n";
        let text = format!(
            "\"DM40 power, autorange\"\nraw_text: {}\nmode: \"DC Power\"\n",
            dmm_lib::payload_text::yaml_block(
                dmm_lib::payload_text::block_text(payload.as_bytes()).unwrap()
            )
            .trim_end()
        );
        let replay = fixture("opendm40", &text).expect("a fixture");
        let m = first_reading(&replay);
        assert_eq!(m.raw_payload, payload.as_bytes());
        assert_eq!(m.mode, "DC Power");
        // Both forms is not a sample.
        let both = format!("{text}raw_hex: 22 0A\n");
        let e = fixture("opendm40", &both).err().expect("refused");
        assert!(e.contains("both a `raw_text:` and a `raw_hex:`"), "{e}");
    }

    /// A fixture holds its reply as the meter sent it in a literal block:
    /// `|` ends the block with the reply's own line break, `|-` without
    /// one, an empty block line is one of the reply's, and a blank line
    /// before the next key does not join the reply. Any other form is
    /// refused rather than read with a guessed ending.
    #[test]
    fn a_block_raw_text_reads_as_the_reply() {
        let payload = |text: &str| raw_text_payload(&text.lines().collect::<Vec<_>>());
        assert_eq!(
            payload("raw_text: |\n  \"POW\";F;1\n").unwrap(),
            b"\"POW\";F;1\n"
        );
        assert_eq!(
            payload("raw_text: |-\n  \"POW\";F;1").unwrap(),
            b"\"POW\";F;1"
        );
        // An empty line in the reply, and one before the next key.
        assert_eq!(payload("raw_text: |\n  a\n\n  b\n").unwrap(), b"a\n\nb\n");
        assert_eq!(
            payload("raw_text: |\n  a\n\nquery: 'READ?'\n").unwrap(),
            b"a\n"
        );
        // No other form reads — not even the quoted form a fixture held
        // its reply in before the block.
        for bad in [
            "raw_text: |+\n  a\n",
            "raw_text: |2\n  a\n",
            "raw_text: |\n  a\n b\n",
            "raw_text: |\n",
            "raw_text: \"a\\\\n\"\n",
        ] {
            assert!(payload(bad).is_err(), "{bad:?}");
        }
    }

    /// The writer holds a text family's frames as text, and still writes
    /// hex for a family whose payloads are bytes.
    #[test]
    fn the_writer_writes_a_text_family_as_text() {
        let at = Instant::now();
        let mut m = frame_at(at, 0);
        m.raw_payload =
            b"\"POW AUTO,AUTO\";C;1;1;1;1;1;0;+6.5E-10;AUTO,+6.000000E+00;AUTO,+6.000000E-04;+9.9000000E+37;DC;0\n"
                .to_vec();
        let mut out = String::new();
        Writer::new("opendm40", None, None)
            .push(&mut out, &m, None)
            .unwrap();
        assert!(
            out.contains(
                "0 | \"POW AUTO,AUTO\";C;1;1;1;1;1;0;+6.5E-10;AUTO,+6.000000E+00;AUTO,+6.000000E-04;+9.9000000E+37;DC;0\\n\n"
            ),
            "{out}"
        );
        assert!(out.contains("# query: "), "{out}");
        let replay = Replay::parse(&out).unwrap();
        assert_eq!(first_reading(&replay).raw_payload, m.raw_payload);
        // Bytes stay hex.
        let mut out = String::new();
        Writer::new("ut61eplus", None, None)
            .push(&mut out, &frame_at(at, 0), None)
            .unwrap();
        assert!(out.contains("0 02 30 20 31"), "{out}");
        assert!(!out.contains("# query:"), "{out}");
    }

    /// The golden test takes `raw_hex` with or without spaces, so a fixture
    /// that passes it must open here too.
    #[test]
    fn unspaced_hex_is_the_same_frame() {
        let unspaced = FIXTURE.replace(
            "02 30 20 31 2E 36 31 30 39 03 02 30 30 30",
            "023020312E363130390302303030",
        );
        let replay = fixture("ut61eplus", &unspaced).expect("a fixture");
        assert_eq!(first_reading(&replay).raw_payload, FRAME);
    }

    #[test]
    fn a_directory_that_names_no_meter_is_refused() {
        let e = fixture("my-captures", FIXTURE).err().expect("refused");
        assert!(e.contains("`my-captures`"), "got {e}");
    }

    /// A capture report's samples carry `raw_hex` indented under their step:
    /// the file is not one frame, so it is not played as one.
    #[test]
    fn a_capture_report_is_not_a_fixture() {
        let report = "steps:\n  - id: dcv\n    samples:\n      - raw_hex: \"02 30\"\n";
        let e = fixture("ut61eplus", report).err().expect("refused");
        assert!(e.contains("no top-level `raw_hex:`"), "got {e}");
    }

    #[test]
    fn a_bad_hex_digit_is_refused_by_name() {
        let bad = FIXTURE.replace("2E", "ZE");
        let e = fixture("ut61eplus", &bad).err().expect("refused");
        assert!(e.contains("`raw_hex`: `ZE`"), "got {e}");
    }

    #[test]
    fn an_empty_or_odd_raw_hex_is_refused() {
        let empty = FIXTURE.replace("02 30 20 31 2E 36 31 30 39 03 02 30 30 30", "");
        let e = fixture("ut61eplus", &empty).err().expect("refused");
        assert_eq!(e, "`raw_hex` is empty");
        let odd = FIXTURE.replace("02 30 20 31 2E 36 31 30 39 03 02 30 30 30", "02 3");
        let e = fixture("ut61eplus", &odd).err().expect("refused");
        assert_eq!(e, "`raw_hex` has an odd number of digits: 02 3");
    }

    fn repo_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    #[test]
    fn a_replay_file_loads_as_it_always_did() {
        let path = repo_root().join("assets/replays/ohm.replay");
        let (ours, plain) = (
            load(&path).expect("a replay"),
            Replay::load(&path).expect("a replay"),
        );
        assert_eq!(ours.device.id, plain.device.id);
        assert_eq!(ours.listing.id(), plain.listing.id());
        assert_eq!(ours.recorded, plain.recorded);
        assert_eq!(ours.model, plain.model);
        assert_eq!(ours.link, plain.link);
        assert_eq!(ours.markers, plain.markers);
        assert_eq!(ours.view, plain.view);
        assert_eq!(ours.duration(), plain.duration());
        assert_eq!(ours.cadence(), plain.cadence());
    }

    /// The promise: every golden fixture opens, and plays a reading.
    #[test]
    fn every_golden_fixture_opens() {
        let root = repo_root().join("crates/dmm-lib/tests/golden");
        let mut opened = 0;
        for dir in std::fs::read_dir(&root).expect("golden dir") {
            for file in std::fs::read_dir(dir.expect("entry").path()).expect("device dir") {
                let path = file.expect("entry").path();
                let replay = load(&path).unwrap_or_else(|e| panic!("{e}"));
                replay
                    .open(Clock::manual())
                    .and_then(|mut dmm| dmm.request_measurement())
                    .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
                opened += 1;
            }
        }
        assert!(opened > 0, "no fixtures in {}", root.display());
    }
}
