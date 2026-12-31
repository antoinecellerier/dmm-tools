pub(crate) mod bm78xbt;
pub(crate) mod bm86x;
mod capture_step;
pub mod command;
pub(crate) mod cycle;
pub(crate) mod eevblog121gw;
mod expect;
pub(crate) mod framing;
pub(crate) mod held;
pub(crate) mod owon;
pub mod registry;
pub(crate) mod scpi;
pub(crate) mod steps;
pub(crate) mod unrecognised;
pub(crate) mod ut171;
pub(crate) mod ut181a;
pub(crate) mod ut61eplus;
pub(crate) mod ut80x;
pub(crate) mod ut8802;
pub(crate) mod ut8803;
pub(crate) mod vc8x0;
pub(crate) mod zotek;

pub use capture_step::{CaptureStep, Need};
pub use expect::{Expect, Mismatch, RangeExpect, RangeShown, Shown, ValueExpect};
#[doc(hidden)]
pub use unrecognised::{Unrecognised, capture_reports, first_unrecognised};
/// A parsed UT61E+ reading, for the CLI's and GUI's tests.
#[cfg(any(test, feature = "test-support"))]
pub use ut61eplus::make_test_measurement;

use crate::error::{Error, Result, Unsupported};
use crate::flags::Flag;
use crate::measurement::{MeasuredValue, Measurement};
use crate::specs::{ModeSpecInfo, SpecInfo, SpecSheetTable};
use crate::transport::Transport;
use std::borrow::Cow;
use std::time::Duration;

/// The length guard every parser opens with: a payload shorter than the frame
/// its family defines cannot be indexed, so reject it before any field read.
///
/// `family` prefixes the message as each parser did.
pub(crate) fn check_len(family: &str, payload: &[u8], expected: usize) -> Result<()> {
    if payload.len() < expected {
        return Err(Error::invalid_response(
            format!(
                "{family} payload too short: {} bytes, expected {expected}",
                payload.len()
            ),
            payload,
        ));
    }
    Ok(())
}

/// Whether a display's whitespace-free text is the word OL, with an optional
/// sign and wherever a decimal point lands among the letters.
///
/// A UT61+ display field is a segment dump: the meter lights the decimal point
/// belonging to the rung it is on and puts `O` and `L` in the digit slots
/// either side of it, so overload arrives as ` .OL   `, `  O.L  ` or `  OL.  `
/// (ut61-family spec §5.8). Any other text around the letters is not OL, and
/// goes on to be reported.
pub(crate) fn spells_ol(text: &str) -> bool {
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    let mut letters = unsigned.bytes().filter(|&b| b != b'.');
    letters.next() == Some(b'O') && letters.next() == Some(b'L') && letters.next().is_none()
}

/// The number a display's text spells, for a family that has already handled
/// its own overload text: an optional sign, then digits and a decimal point.
///
/// Anything else, `nan`, `inf` and exponents included, is no reading, and is
/// reported as unrecognised display text under `device_id`, the registry entry
/// being read (its report hint names it as `--device`).
pub(crate) fn display_number(device_id: &'static str, text: &str) -> MeasuredValue {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    let spells_number = digits.bytes().any(|b| b.is_ascii_digit())
        && digits.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    if spells_number && let Some(value) = text.parse().ok().and_then(MeasuredValue::finite) {
        return value;
    }
    unrecognised::report_unknown(
        device_id,
        "display text",
        format_args!("{text:?}, shown as no reading"),
    );
    MeasuredValue::UNRECOGNISED
}

/// The `Unknown(0x..)` mode string a parser falls back to for a one-byte code
/// its table doesn't list.
pub(crate) fn unknown_mode(code: u8) -> Cow<'static, str> {
    Cow::Owned(format!("Unknown({code:#04x})"))
}

/// Same as [`unknown_mode`], for families whose mode code is two bytes wide.
pub(crate) fn unknown_mode16(code: u16) -> Cow<'static, str> {
    Cow::Owned(format!("Unknown({code:#06x})"))
}

/// [`unknown_mode`] for a one-byte mode code carried as a `u16`, as
/// [`Protocol::mode_label`] takes it; a wider code, which never came from
/// such a meter, as [`unknown_mode16`] spells it.
pub(crate) fn unknown_byte_mode(code: u16) -> Cow<'static, str> {
    match u8::try_from(code) {
        Ok(byte) => unknown_mode(byte),
        Err(_) => unknown_mode16(code),
    }
}

/// The unit of a reading whose scale rests on a code no table lists, such as
/// a range or a metric prefix: reported, and no unit. Never the base unit,
/// which would pass for a reading off by powers of a thousand.
pub(crate) fn unknown_scale(
    device_id: &'static str,
    what: &'static str,
    value: std::fmt::Arguments,
) -> &'static str {
    unrecognised::report_unknown(device_id, what, value);
    ""
}

/// Every label each family can produce, for [`crate::text::all_texts`].
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn all_labels(out: &mut crate::text::Labels) {
    ut61eplus::all_labels(out);
    ut171::all_labels(out);
    ut181a::all_labels(out);
    ut8802::all_labels(out);
    ut8803::all_labels(out);
    ut80x::all_labels(out);
    vc8x0::all_labels(out);
    eevblog121gw::all_labels(out);
    bm78xbt::all_labels(out);
    zotek::all_labels(out);
    owon::all_labels(out);
    scpi::all_labels(out);
    bm86x::all_labels(out);
    crate::mock::all_labels(out);
}

/// Unit strings, for [`all_units`].
#[cfg(test)]
pub(crate) type Units = std::collections::BTreeSet<&'static str>;

/// Every unit each family's tables can produce, for
/// the grammar check in `transform.rs`. [`assert_units_walked`] holds the walk
/// to what the parsers really produce. UT181A's free-form unit text is the one
/// source a table can't cover.
#[cfg(test)]
pub(crate) fn all_units() -> &'static Units {
    static UNITS: std::sync::OnceLock<Units> = std::sync::OnceLock::new();
    UNITS.get_or_init(|| {
        let mut out = Units::new();
        ut61eplus::all_units(&mut out);
        ut171::all_units(&mut out);
        ut181a::all_units(&mut out);
        ut8802::all_units(&mut out);
        ut8803::all_units(&mut out);
        ut80x::all_units(&mut out);
        vc8x0::all_units(&mut out);
        eevblog121gw::all_units(&mut out);
        bm78xbt::all_units(&mut out);
        zotek::all_units(&mut out);
        owon::all_units(&mut out);
        scpi::all_units(&mut out);
        bm86x::all_units(&mut out);
        crate::mock::all_units(&mut out);
        out
    })
}

/// Panic unless the units of reading `m` are ones [`all_units`] walked, so a
/// sweep catches a unit a parser emits and no family lists.
#[cfg(test)]
pub(crate) fn assert_units_walked(m: &crate::measurement::Measurement) {
    let units = all_units();
    let aux = m.aux_values.iter().map(|aux| aux.unit_or(""));
    for unit in std::iter::once(m.unit.as_ref()).chain(aux) {
        assert!(
            units.contains(unit),
            "unit {unit:?} of {:?} is in no family's all_units",
            m.mode
        );
    }
}

/// Panic unless the digits reading `m` exports spell its value, to within half
/// their last digit (a float-based family's text is its f32 rounded). The
/// exports write those digits as the value, so they have to be the same number.
#[cfg(test)]
pub(crate) fn assert_digits_spell_value(m: &crate::measurement::Measurement) {
    use crate::measurement::MeasuredValue;
    let check = |value: &MeasuredValue, exported: &str| {
        let MeasuredValue::Normal(value) = value else {
            return;
        };
        let shown: f64 = exported
            .parse()
            .unwrap_or_else(|_| panic!("{:?}: the digits {exported:?} are not a number", m.mode));
        let decimals = crate::measurement::decimals_in(exported) as i32;
        let half_step = 0.5 * 10f64.powi(-decimals) * (1.0 + 1e-9);
        assert!(
            (shown - value).abs() <= half_step,
            "{:?}: the digits {exported:?} do not spell the value {value}",
            m.mode
        );
    };
    check(&m.value, &m.value_export_str());
    for aux in &m.aux_values {
        check(&aux.value, &aux.value_export_str());
    }
}

/// The golden fixture directories, `tests/golden/<id>/`, by name, sorted.
#[cfg(test)]
pub(crate) fn golden_ids() -> Vec<String> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let mut ids: Vec<String> = std::fs::read_dir(&root)
        .unwrap_or_else(|e| panic!("{}: {e}", root.display()))
        .map(|entry| entry.unwrap())
        .filter(|entry| entry.path().is_dir())
        .map(|entry| entry.file_name().into_string().unwrap())
        .collect();
    ids.sort();
    ids
}

/// Whether reading `m` gets a spec row, panicking unless the spec table and
/// row it is given are ones `protocol`'s sheet lists, so the translated texts
/// (lib-specs.ftl) and the `dump_specs` review sheet cover every spec the
/// panel can show; a reading with a row has its table too. `by` names the
/// reading.
///
/// A spec that is a view of its sheet row ([`Protocol::spec_source`]) keeps
/// the row's resolution, or none, and lists some of the row's figures under
/// labels of its own; any other spec is the row itself.
#[cfg(test)]
pub(crate) fn assert_spec_on_sheet(
    protocol: &dyn Protocol,
    m: &crate::measurement::Measurement,
    by: &str,
) -> bool {
    let sheet = protocol.spec_sheet();
    let spec = protocol.spec_info(m);
    let source = protocol.spec_source(m);
    assert_eq!(
        spec.is_some(),
        source.is_some(),
        "{by}: {:?} has a spec without a sheet row, or one without a spec",
        m.mode
    );
    let Some(mode) = protocol.mode_spec_info(m) else {
        assert!(
            spec.is_none(),
            "{by}: {:?} has a spec row but no table",
            m.mode
        );
        return false;
    };
    let tables: Vec<_> = sheet
        .iter()
        .filter(|t| std::ptr::eq(t.mode, mode))
        .collect();
    assert!(
        !tables.is_empty(),
        "{by}: {:?}'s mode spec is not on the sheet",
        m.mode
    );
    let (Some(spec), Some(source)) = (spec, source) else {
        return false;
    };
    assert!(
        tables
            .iter()
            .flat_map(|t| &t.rows)
            .any(|row| std::ptr::eq(row.spec, source)),
        "{by}: {:?} {:?}'s spec row is not in its table on the sheet",
        m.mode,
        m.range_label
    );
    if !std::ptr::eq(spec, source) {
        let what = format!("{by}: {:?} {:?}'s view of its row", m.mode, m.range_label);
        assert!(
            spec.resolution.is_empty() || spec.resolution == source.resolution,
            "{what} has another resolution, {:?}",
            spec.resolution
        );
        assert!(!spec.accuracy.is_empty(), "{what} lists no band");
        for band in spec.accuracy {
            assert!(
                source.accuracy.iter().any(|b| b.accuracy == band.accuracy),
                "{what} lists {band:?}, a figure the row has not"
            );
        }
    }
    true
}

/// Device `id`'s protocol and each golden fixture under `tests/golden/<id>/`
/// decoded with it, by file name. Panics when `id` is not a registry id or
/// has no fixtures. Only the payload line (`raw_hex` or `raw_text`) and the
/// recorded `query` are read; `tests/golden_tests.rs` checks the rest of
/// each fixture.
#[cfg(test)]
pub(crate) fn golden_readings(
    id: &str,
) -> (
    Box<dyn Protocol>,
    Vec<(String, crate::measurement::Measurement)>,
) {
    let entry = registry::find_device(id)
        .unwrap_or_else(|| panic!("golden directory {id:?} is not a registry id"));
    let protocol = (entry.new_protocol)();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(id);
    let mut paths: Vec<_> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "yaml"))
        .collect();
    paths.sort();
    assert!(!paths.is_empty(), "no fixtures in {}", dir.display());
    let readings = paths
        .iter()
        .map(|path| {
            let yaml = std::fs::read_to_string(path).unwrap();
            // Read as YAML, as `tests/golden_tests.rs` does: a literal
            // block's text is the reply itself, a quoted hex line's escapes
            // are the reader's to undo.
            #[derive(serde::Deserialize)]
            struct Payload {
                #[serde(default)]
                raw_hex: Option<String>,
                #[serde(default)]
                raw_text: Option<String>,
                // The poll the reply answers, when the fixture records one.
                #[serde(default)]
                query: Option<String>,
            }
            let fields: Payload =
                serde_saphyr::from_str(&yaml).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            let payload = match (fields.raw_hex, fields.raw_text) {
                (Some(_), Some(_)) => panic!("{}: both raw_hex and raw_text", path.display()),
                (Some(hex), None) => test_support::try_hex(&hex)
                    .unwrap_or_else(|e| panic!("{}: raw_hex: {e}", path.display())),
                // The text is the reply itself, not a spelling of it.
                (None, Some(text)) => text.into_bytes(),
                (None, None) => panic!("{}: no raw_hex or raw_text", path.display()),
            };
            let query = fields.query;
            let m = protocol
                .parse_recorded(&payload, query.as_deref())
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            (name, m)
        })
        .collect();
    (protocol, readings)
}

/// Whether `mode` is the `Unknown(0x..)` fallback a parser writes for a mode
/// code its family's table doesn't list.
pub fn is_unknown_mode(mode: &str) -> bool {
    mode.starts_with("Unknown(")
}

/// Helpers shared by the per-family parser tests.
#[cfg(test)]
pub(crate) mod test_support {
    use crate::flags::{Flag, StatusFlags};
    use crate::measurement::Measurement;

    /// Panic unless every step of `who` that names `key` asks for a brief
    /// press of it: holding some keys turns the meter's Bluetooth off, which
    /// ends the run. In the clause around each mention (up to the nearest
    /// `. ; , : ( )`), "briefly" or "short" is said, nothing before the key
    /// holds, keeps or long-presses it, and no count of seconds follows it.
    /// A mention counts only as a whole word, so "△/ᛒ" is not found inside
    /// "Hz/Duty△/ᛒ". `not_presses` are phrases that name the key without
    /// pressing it, such as "(Δ shows)"; they are passed over.
    pub(crate) fn assert_pressed_briefly(
        who: &str,
        steps: &[super::CaptureStep],
        key: &str,
        not_presses: &[&str],
    ) {
        const BOUNDS: &[char] = &['.', ';', ',', ':', '(', ')'];
        for step in steps {
            let mut text = step.instruction.to_string();
            for phrase in not_presses {
                text = text.replace(phrase, "");
            }
            for (at, _) in text.match_indices(key) {
                let end = at + key.len();
                let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
                if word(text[..at].chars().next_back()) || word(text[end..].chars().next()) {
                    continue;
                }
                let start = text[..at].rfind(BOUNDS).map_or(0, |i| i + 1);
                let stop = text[end..].find(BOUNDS).map_or(text.len(), |i| end + i);
                let before = text[start..at].to_lowercase();
                let after = text[end..stop].to_lowercase();
                let clause = text[start..stop].trim();
                // Whole words: "shorted" is no short press, and "2s" or
                // "2-second" is a time.
                let tokens = |s: &str| -> Vec<String> {
                    s.split(|c: char| !c.is_alphanumeric())
                        .filter(|t| !t.is_empty())
                        .map(str::to_string)
                        .collect()
                };
                let (before, after) = (tokens(&before), tokens(&after));
                let has = |words: &[String], any: &[&str]| {
                    words.iter().any(|w| any.contains(&w.as_str()))
                };
                assert!(
                    has(&before, &["briefly", "short"]) || has(&after, &["briefly", "short"]),
                    "{who} {}: {key} is not pressed briefly in {clause:?}",
                    step.id
                );
                assert!(
                    !has(&before, &["hold", "held", "holding", "long", "keep"])
                        && !has(&after, &["hold", "held", "holding", "long", "keep"]),
                    "{who} {}: {key} is held in {clause:?}",
                    step.id
                );
                let number =
                    |w: &str| w.parse::<f32>().is_ok() || ["one", "two", "three", "a"].contains(&w);
                let timed = after.iter().any(|w| {
                    w.strip_suffix('s')
                        .is_some_and(|n| n.parse::<f32>().is_ok())
                }) || after
                    .windows(2)
                    .any(|w| (w[1].starts_with("second") || w[1] == "s") && number(&w[0]));
                assert!(!timed, "{who} {}: {key} is held in {clause:?}", step.id);
            }
        }
    }

    /// A small xorshift generator, so the fuzz tests need no new
    /// dependency. Each test seeds its own state, so its inputs stay fixed.
    pub(crate) fn pseudo_random(seed: &mut u64) -> u64 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        *seed
    }

    /// Feed `extract` 20 000 seeded buffers of up to `max_len` arbitrary
    /// bytes, half of them holding `planted`, a header or a whole frame, at
    /// a random offset (cut short when it lands on the last bytes, and with
    /// one byte changed half the time), and take frames off each as a read
    /// does, stepping one byte past an error. Nothing may panic, and every
    /// frame must consume at least one byte and no more than the buffer
    /// holds. A caller checks a frame's own bytes inside `extract`.
    pub(crate) fn assert_extractor_survives(
        seed: u64,
        planted: &[u8],
        max_len: usize,
        extract: impl Fn(&[u8]) -> crate::error::Result<Option<(Vec<u8>, usize)>>,
    ) {
        let mut seed = seed;
        for _ in 0..20_000 {
            let len = (pseudo_random(&mut seed) as usize) % (max_len + 1);
            let mut buf: Vec<u8> = (0..len).map(|_| pseudo_random(&mut seed) as u8).collect();
            if len > 0 && pseudo_random(&mut seed).is_multiple_of(2) {
                let at = (pseudo_random(&mut seed) as usize) % len;
                let n = planted.len().min(len - at);
                buf[at..at + n].copy_from_slice(&planted[..n]);
                if pseudo_random(&mut seed).is_multiple_of(2) {
                    let i = at + (pseudo_random(&mut seed) as usize) % n;
                    buf[i] ^= (pseudo_random(&mut seed) as u8) | 1;
                }
            }
            let mut rest = buf.as_slice();
            while !rest.is_empty() {
                match extract(rest) {
                    Ok(Some((_, consumed))) => {
                        assert!(
                            (1..=rest.len()).contains(&consumed),
                            "consumed {consumed} of {rest:02X?}"
                        );
                        rest = &rest[consumed..];
                    }
                    Ok(None) => break,
                    Err(_) => rest = &rest[1..],
                }
            }
        }
    }

    /// Wire bits and the flags each turns round, for [`assert_flag_bits`].
    pub(crate) type FlagBits<'a> = &'a [(u32, &'a [Flag])];

    /// Inputs and the flags each leaves on, for [`assert_flag_cases`].
    pub(crate) type FlagCases<'a, I> = &'a [(I, &'a [Flag])];

    /// Decode each case and assert the whole flag set: exactly the listed
    /// flags on, every other off, and nothing reported. Every failing case is
    /// listed before the panic, unless `decode` panics first (a family's own
    /// no-report helper does, on the first report).
    #[track_caller]
    pub(crate) fn assert_flag_cases<I: Copy + std::fmt::Debug>(
        cases: FlagCases<I>,
        decode: impl Fn(I) -> StatusFlags,
    ) {
        let mut failures = Vec::new();
        for &(input, on) in cases {
            let mut want = StatusFlags::default();
            for &flag in on {
                want.set(flag, true);
            }
            check_flags(&mut failures, &format!("{input:02X?}"), want, || {
                decode(input)
            });
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    /// Decode each bit of `sweep` set alone and assert the whole flag set: a
    /// bit `table` lists turns exactly its flags round from `base` (sets
    /// them, or clears them where the bit clears one, as an inverted AUTO
    /// bit does), any other bit changes none, and nothing is reported.
    ///
    /// `decode(0)` must give `base`, and every table key must be one bit
    /// inside `sweep`. Tables are wire literals from the family's spec, not
    /// the decoder's constants, so a constant at the wrong bit fails.
    #[track_caller]
    pub(crate) fn assert_flag_bits(
        sweep: u32,
        base: StatusFlags,
        table: FlagBits,
        decode: impl Fn(u32) -> StatusFlags,
    ) {
        for &(bit, _) in table {
            assert!(
                bit.is_power_of_two() && sweep & bit != 0,
                "table key {bit:#x} is not one bit of the sweep {sweep:#x}"
            );
        }
        let mut failures = Vec::new();
        check_flags(&mut failures, "no bit", base, || decode(0));
        for bit in (0..32).map(|n| 1u32 << n).filter(|bit| sweep & bit != 0) {
            let mut want = base;
            for (_, flags) in table.iter().filter(|(key, _)| *key == bit) {
                for &flag in *flags {
                    want.set(flag, !base.get(flag));
                }
            }
            check_flags(&mut failures, &format!("bit {bit:#x}"), want, || {
                decode(bit)
            });
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    /// Decode once, and add a line to `failures` naming the flags that
    /// differ from `want`, or what was reported.
    fn check_flags(
        failures: &mut Vec<String>,
        input: &str,
        want: StatusFlags,
        decode: impl FnOnce() -> StatusFlags,
    ) {
        let (got, reports) = super::capture_reports(decode);
        let names = |flags: Vec<Flag>| -> String {
            flags
                .iter()
                .map(|f| f.name())
                .collect::<Vec<_>>()
                .join(", ")
        };
        let extra: Vec<Flag> = got.active().filter(|&f| !want.get(f)).collect();
        let missing: Vec<Flag> = want.active().filter(|&f| !got.get(f)).collect();
        if !extra.is_empty() {
            failures.push(format!("{input}: also {}", names(extra)));
        }
        if !missing.is_empty() {
            failures.push(format!("{input}: not {}", names(missing)));
        }
        if !reports.is_empty() {
            failures.push(format!("{input}: reported {reports:?}"));
        }
    }

    /// Drive a family's read path through a pause, and return the reading
    /// that comes after it.
    ///
    /// `held` is a list of reads (each fits one 64-byte read) carrying
    /// reading X and then a whole second X, which the first read leaves in
    /// the family's buffer. `queued` is more of X, still waiting in the
    /// link. `fresh` is a different reading Y, sent after the discard. The
    /// read after `discard_input` must give Y: the held X would mean the
    /// buffer was kept, a queued X that the link was not drained. Both
    /// readings must come back the same from `parse_payload` (the replay
    /// and import path), the silent link afterwards must end in `Timeout`,
    /// and nothing may be reported on the way.
    #[track_caller]
    pub(crate) fn assert_driver_contract(
        proto: &mut dyn super::Protocol,
        held: Vec<Vec<u8>>,
        queued: Vec<Vec<u8>>,
        fresh: Vec<Vec<u8>>,
    ) -> Measurement {
        use crate::error::Error;
        use crate::transport::mock::MockTransport;
        let transport = MockTransport::new(held.into_iter().chain(queued).collect());
        // Failures come back out of the closure, so the panic names the
        // caller's line: `#[track_caller]` does not reach into a closure.
        let (steps, reports) = super::capture_reports(|| -> Result<_, String> {
            let x = proto
                .request_measurement(&transport)
                .map_err(|e| format!("reading X: {e:?}"))?;
            proto
                .discard_input(&transport)
                .map_err(|e| format!("discard: {e:?}"))?;
            for read in fresh {
                transport.push_response(read);
            }
            let y = proto
                .request_measurement(&transport)
                .map_err(|e| format!("reading Y: {e:?}"))?;
            Ok((x, y, proto.request_measurement(&transport)))
        });
        let (x, y, silent) = match steps {
            Ok(steps) => steps,
            Err(e) => panic!("{e}; reported: {reports:?}"),
        };
        assert!(reports.is_empty(), "{reports:?}");
        assert_ne!(
            snapshot(&x),
            snapshot(&y),
            "the read after the discard gave X again (or X and Y are alike)"
        );
        for m in [&x, &y] {
            let replayed = proto.parse_payload(&m.raw_payload).expect("replay");
            assert_eq!(snapshot(&replayed), snapshot(m));
            assert_eq!(replayed.raw_payload, m.raw_payload);
        }
        assert!(matches!(silent, Err(Error::Timeout)), "{silent:?}");
        y
    }

    /// The UT-D07B adapter's heartbeat (`transport/ble/issc.rs`), which
    /// shares a Bluetooth link with every family read over one.
    pub(crate) const UT_D07B_HEARTBEAT: [u8; 9] =
        [0xAB, 0xCD, 0x06, 0xAA, 0xAA, 0x6E, 0x67, 0x03, 0xA7];

    /// ZOTEK spec §9's four worked examples, as they arrive on air.
    pub(crate) const ZOTEK_ON_AIR: [&[u8]; 4] = [
        &[
            0x1B, 0x84, 0x70, 0x41, 0x08, 0x5C, 0x7D, 0x7F, 0x66, 0xFA, 0x3A,
        ],
        &[0x1B, 0x84, 0x72, 0xF3, 0x2F, 0x2E, 0xE9, 0xD6, 0x66, 0xAA],
        &[0x1B, 0x84, 0x71, 0x15, 0x3C, 0x2B, 0xD9, 0xFA, 0x66, 0xA9],
        &[
            0x1B, 0x84, 0x77, 0x51, 0xF2, 0x2A, 0xC9, 0x9A, 0xA1, 0x6D, 0x75, 0x5F, 0x5F, 0xA6,
            0x33, 0x14, 0x20, 0x1A, 0xAA,
        ],
    ];

    /// 121GW spec §13's worked example 1; bytes 1-4 are the spec's invented
    /// identity.
    pub(crate) const GW121_EXAMPLE_1: [u8; 19] = [
        0xF2, 0x12, 0x61, 0x23, 0x45, 0x01, 0x00, 0x30, 0x39, 0x64, 0x01, 0x00, 0xF3, 0x00, 0x00,
        0x0C, 0x40, 0x00, 0x35,
    ];

    /// The ack a UT61+ answers a command with, captured from our UT61E+
    /// over CP2110. A literal, apart from the driver's `ACK_FRAME`, so a
    /// test fed it does not share a mistake with the code it tests.
    pub(crate) const UT61_ACK: [u8; 7] = [0xAB, 0xCD, 0x04, 0xFF, 0x00, 0x02, 0x7B];

    /// A UT61+ ack, then its name reply, framed as the detection tests frame
    /// them.
    pub(crate) fn ut61_ack_and_name() -> Vec<u8> {
        let mut bytes = UT61_ACK.to_vec();
        bytes.extend(crate::protocol::framing::test_frame_be16(b"UT61E+"));
        bytes
    }

    /// Hex as the specs and capture reports write it (spaces optional).
    #[track_caller]
    pub(crate) fn hex(s: &str) -> Vec<u8> {
        // A `match`, not `unwrap_or_else`: the caller's line reaches no
        // closure.
        match try_hex(s) {
            Ok(bytes) => bytes,
            Err(e) => panic!("{e}"),
        }
    }

    /// [`hex`], or why `s` is not hex: a character other than a hex digit or
    /// a space, or an odd number of digits.
    pub(crate) fn try_hex(s: &str) -> Result<Vec<u8>, String> {
        let clean: String = s.chars().filter(|c| !c.is_whitespace()).collect();
        // Before slicing: a non-ASCII character would split a char boundary,
        // and `from_str_radix` would take a `+` as a sign.
        if let Some(c) = clean.chars().find(|c| !c.is_ascii_hexdigit()) {
            return Err(format!("{c:?} is not a hex digit: {clean}"));
        }
        if !clean.len().is_multiple_of(2) {
            return Err(format!("an odd number of hex digits: {clean}"));
        }
        Ok((0..clean.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&clean[i..i + 2], 16).expect("two hex digits"))
            .collect())
    }

    /// `from_str_radix` alone would take `+7` as a byte, so a fixture with a
    /// stray sign would read as a shorter payload.
    #[test]
    fn hex_takes_only_hex_digits() {
        assert_eq!(hex("AB cd\n01"), [0xAB, 0xCD, 0x01]);
        for bad in ["+7", "AB +7", "ABC", "AB G0", "AB é0"] {
            assert!(try_hex(bad).is_err(), "{bad:?} read as hex");
        }
    }

    /// Render a parsed [`Measurement`] as deterministic `key=value` lines.
    ///
    /// Every field a parser decides is printed, so a test that pins this
    /// string fails on *any* change to the parsed reading rather than only
    /// on the handful of fields the test thought to assert. The timestamp is
    /// excluded (it is `Instant::now()`) and the raw payload appears as a
    /// length — it is the test's own input.
    ///
    /// `progress`, `main_label` and the per-sub-value lines are printed only
    /// where the parser produced them, so a family whose wire carries none
    /// keeps the shorter snapshot.
    pub(crate) fn snapshot(m: &Measurement) -> String {
        let flags: Vec<&str> = m
            .flags
            .as_pairs()
            .iter()
            .filter(|(_, set)| *set)
            .map(|(name, _)| *name)
            .collect();
        let progress = match m.progress {
            Some(p) => format!("progress={p}\n"),
            None => String::new(),
        };
        let main_label = match m.main_label {
            Some(label) => format!("main_label={}\n", label.as_str()),
            None => String::new(),
        };
        let aux: String = m
            .aux_values
            .iter()
            .enumerate()
            .map(|(i, a)| {
                format!(
                    "\naux{}={} value={:?} unit={} display_raw={:?} elapsed_secs={:?}",
                    i + 1,
                    a.label,
                    a.value,
                    a.unit,
                    a.display_raw,
                    a.elapsed_secs,
                )
            })
            .collect();
        format!(
            "mode={}\n\
             mode_raw={:#04x}\n\
             range_raw={:#04x}\n\
             value={:?}\n\
             unit={}\n\
             range_label={}\n\
             {progress}\
             display_raw={:?}\n\
             {main_label}\
             flags={}\n\
             aux={}{aux}\n\
             raw_payload={}",
            m.mode,
            m.mode_raw,
            m.range_raw,
            m.value,
            m.unit,
            m.range_label,
            m.display_raw,
            flags.join(","),
            m.aux_values.len(),
            m.raw_payload.len(),
        )
    }
}

/// Protocol stability level.
///
/// Only `Verified` changes behaviour (no warning, no badge, capture starts
/// trusted). `PartlyVerified` is `Experimental` with a different label, so a
/// meter real hardware has answered for is not listed like one nobody has
/// run; the words come from [`Stability::label`] so every surface agrees.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stability {
    /// Verified against real hardware: every mode family, its flags and the
    /// entry's commands have run, short of localized checks listed in the
    /// family's `verification.md` (the gate is in `docs/adding-devices.md`).
    Verified,
    /// Connection and the main modes confirmed on real hardware; a whole
    /// mode family, command set or format still unrun.
    PartlyVerified,
    /// Based on reverse engineering, not yet verified against real hardware.
    Experimental,
}

impl Stability {
    /// Whether the protocol needs no warning: only `Verified` does.
    pub fn is_verified(self) -> bool {
        self == Stability::Verified
    }

    /// The word the docs, `--help` and the warnings use for this level.
    pub fn label(self) -> &'static str {
        match self {
            Stability::Verified => "verified",
            Stability::PartlyVerified => "partly verified",
            Stability::Experimental => "experimental",
        }
    }
}

/// How readings leave the meter: asked for one at a time, or sent on its own.
///
/// [`crate::stream::MeasurementStream`] paces a polled meter's requests to
/// the sample interval, and reads a streaming one continuously, keeping one
/// reading per interval; [`crate::Dmm`] drops what a streaming meter queued
/// while nobody read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// The meter answers a request and sends nothing unasked.
    Polled,
    /// The meter sends frames on its own clock, whether or not anyone reads.
    Streamed,
}

/// Static profile information about a device.
///
/// `Copy` so consumers can cache one without holding the protocol instance
/// alive — every field is already a `'static` reference or a small value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceProfile {
    /// The registry id of the entry this protocol was built for: what the
    /// binaries look its name up by, and how a meter's own name is told from
    /// the model it was opened as.
    pub id: &'static str,
    pub stability: Stability,
    pub supported_commands: &'static [&'static str],
    /// Most sub-values one frame can carry (`Measurement::aux_values`). Sizes the
    /// fixed CSV slot columns in the CLI and GUI; 0 for single-display meters.
    pub max_aux_values: usize,
    /// GitHub issue number for verification tracking (e.g. `Some(3)` → issue #3).
    pub verification_issue: Option<u16>,
    /// Keys that pick a function or apply to one, beyond the shared buttons
    /// of [`command`], and what this meter calls those buttons where the
    /// generic word would mislead; [`MeterKeys::NONE`] for most.
    pub meter_keys: MeterKeys,
}

/// A key on the meter a GUI can offer without knowing the family: the
/// command that presses it, its label, and when it applies to a reading.
#[derive(Debug, Clone, Copy)]
pub struct MeterKey {
    /// The name [`Protocol::send_command`] takes; always one of the
    /// profile's `supported_commands`.
    pub command: &'static str,
    /// What a menu entry or button shows.
    pub label: &'static str,
    /// `label` says in words what the key does, rather than what's printed on
    /// it. Only such a label is translated: a printed one is what the user
    /// looks for on the meter.
    pub in_words: bool,
    /// What a tooltip says when "press the key named `label`" wouldn't be
    /// true: how the meter's own keypad does it (a long press, or a key named
    /// otherwise), or what the press does. `None` when it would.
    pub hover: Option<&'static str>,
    /// In [`MeterKeys::functions`], whether the reading shows this key's
    /// function; in [`MeterKeys::context`], whether the key is offered
    /// while the reading shows.
    pub applies: fn(&Measurement) -> bool,
}

/// Keys compare by what they press and show: function pointers have no
/// stable identity to compare.
impl PartialEq for MeterKey {
    fn eq(&self, other: &Self) -> bool {
        (self.command, self.label) == (other.command, other.label)
    }
}

impl Eq for MeterKey {}

/// What a model shows on one of the shared buttons of [`command`] in place
/// of the GUI's generic word: what a command does there, in the meter's own
/// words where a source gives them (`MODE` for SELECT), and naming a state
/// the generic word would hide (`AVG`). It names nothing a command can't reach:
/// `SHIFT` for a key printed SHIFT/SETUP whose long press has no command. A
/// model no source covers has none. The generic MAX/MIN is one to replace on a
/// meter that prints or steps MIN first.
/// Shown as written in every language, as the generic words are.
///
/// The same goes for the tooltip, where the generic one isn't true of this
/// model: that one is translated, as [`crate::text::TextKind::KeyHover`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ButtonLabel {
    /// The shared button; always one of the profile's `supported_commands`.
    pub command: &'static str,
    /// What the button shows; `None` for the generic word.
    pub label: Option<&'static str>,
    /// What its tooltip says; `None` for the generic one.
    pub hover: Option<&'static str>,
}

/// What a family lists for a GUI to draw by data rather than by command name:
/// its own keys, and what it shows on the shared buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MeterKeys {
    /// Keys that each switch the meter to a function, in the order a menu
    /// lists them. A press is a press: picking the function already shown
    /// still sends it, as some keys cycle within their function.
    pub functions: &'static [MeterKey],
    /// Keys offered only while their `applies` holds for the reading.
    pub context: &'static [MeterKey],
    /// The context keys that switch a state a reading's flags show, by
    /// command: the button is lit while the flag is.
    pub lit: &'static [(&'static str, Flag)],
    /// The shared buttons this model names itself.
    pub button_labels: &'static [ButtonLabel],
}

impl MeterKeys {
    /// No keys beyond the named buttons.
    pub const NONE: MeterKeys = MeterKeys {
        functions: &[],
        context: &[],
        lit: &[],
        button_labels: &[],
    };

    /// The flag that lights the context key `command`, if one does.
    pub fn lit_by(&self, command: &str) -> Option<Flag> {
        self.lit
            .iter()
            .find(|(key, _)| *key == command)
            .map(|&(_, flag)| flag)
    }

    /// What this model shows on the shared button `command`, when it names
    /// that button itself.
    pub fn button_label(&self, command: &str) -> Option<&'static str> {
        self.button_labels
            .iter()
            .find(|button| button.command == command)
            .and_then(|button| button.label)
    }

    /// What this model's tooltip says of the shared button `command`, when
    /// the generic one isn't true of it.
    pub fn button_hover(&self, command: &str) -> Option<&'static str> {
        self.button_labels
            .iter()
            .find(|button| button.command == command)
            .and_then(|button| button.hover)
    }
}

const REPO_ISSUES_URL: &str = "https://github.com/antoinecellerier/dmm-tools/issues";

impl DeviceProfile {
    /// Brand and model, as the registry names the entry this protocol was
    /// built for; its id when no entry carries it (a protocol built in a
    /// test).
    pub fn display_name(&self) -> &'static str {
        registry::find_device(self.id).map_or(self.id, |d| d.display_name())
    }

    /// URL for verification feedback — links to the device-specific issue if available,
    /// otherwise the general issues page.
    pub fn feedback_url(&self) -> String {
        match self.verification_issue {
            Some(n) => format!("{REPO_ISSUES_URL}/{n}"),
            None => REPO_ISSUES_URL.to_string(),
        }
    }
}

/// The protocol a registry entry speaks. Each hardware family has one
/// fingerprint: detection tells families apart, and each entry picks its
/// model within one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceFamily {
    /// UNI-T's UT61+/UT161 protocol, the AB CD frames with a name query.
    Ut61EPlus,
    /// The UT8802's `0xAC` frames.
    Ut8802,
    /// The UT8803's AB CD frames.
    Ut8803,
    /// The UT803/UT804 packets; the UT71 and Voltcraft VC920 series send
    /// the UT804's.
    Ut80x,
    /// The UT171's frames.
    Ut171,
    /// The UT181A's frames.
    Ut181a,
    /// The VC-880's frames, which the VC650BT sends too.
    Vc880,
    /// The VC-890's frames.
    Vc890,
    /// ZOTEK's Bluetooth packets, one entry per packet layout.
    Zotek,
    /// The EEVblog 121GW's packets.
    Eevblog121gw,
    /// The Brymen BM78xBT's Bluetooth packets.
    Bm78xbt,
    /// The Brymen BM86x series on the BU-86X cable.
    Bm86x,
    /// The Brymen BM82x series on the BU-86X cable.
    Bm82x,
    /// The Brymen BM52x series on the BU-86X cable.
    Bm52x,
    /// OWON's Bluetooth frames, 6-byte or 15-byte, one entry per model code.
    Owon,
    /// SCPI over USBTMC.
    Scpi,
    /// Simulated device for testing and demos.
    Mock,
}

impl DeviceFamily {
    /// The family's name, as logs and the README's device table give it.
    pub(crate) fn name(self) -> &'static str {
        match self {
            DeviceFamily::Ut61EPlus => "UT61+/UT161",
            DeviceFamily::Ut8802 => "UT8802",
            DeviceFamily::Ut8803 => "UT8803",
            DeviceFamily::Ut80x => "UT803/UT804",
            DeviceFamily::Ut171 => "UT171",
            DeviceFamily::Ut181a => "UT181A",
            DeviceFamily::Vc880 => "VC880",
            DeviceFamily::Vc890 => "VC890",
            DeviceFamily::Zotek => "ZOTEK",
            DeviceFamily::Eevblog121gw => "121GW",
            DeviceFamily::Bm78xbt => "BM78xBT",
            DeviceFamily::Bm86x => "BM86x",
            DeviceFamily::Bm82x => "BM82x",
            DeviceFamily::Bm52x => "BM52x",
            DeviceFamily::Owon => "OWON",
            DeviceFamily::Scpi => "scpi",
            DeviceFamily::Mock => "mock",
        }
    }
}

impl std::fmt::Display for DeviceFamily {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// What one family contributes to auto-detection.
///
/// The engine in [`crate::detect`] owns the listen windows, the receive
/// buffer and the ranking of what the rules answer; everything
/// family-specific — the bytes a probe sends, the frame shapes that identify
/// the meter, the order constraint a trigger imposes — lives in the family
/// module, built from the constants it already puts on the wire. Which
/// fingerprints run at all comes from [`registry::DEVICES`], whose entries
/// point here. `docs/detection-design.md` is the algorithm and the reasons
/// behind its shape.
pub(crate) struct Fingerprint {
    /// The family this recognises: what the log and the ambiguity warning
    /// name, and what the rules that depend on what has been sent compare.
    pub(crate) family: DeviceFamily,
    /// Log label: what the probe is, e.g. `"ut61+ get name"`.
    pub(crate) label: &'static str,
    /// What to send before this family can answer; `None` for a meter that
    /// streams unprompted. Made of bytes the family already sends in normal
    /// use — its [`Protocol::init`], its name query or its reading request —
    /// so a meter that answers a probe is left in a state its own session
    /// would have produced anyway.
    pub(crate) trigger: Option<fn(&dyn Transport) -> Result<()>>,
    /// Families whose trigger must have gone out before this one may be sent.
    /// The UT171 declares `&[DeviceFamily::Ut181a]`: its connect frame is
    /// UT181A opcode `0x0A` (start recording), so a UT181A gets its own
    /// chance to answer first. A family not on the bridge is ignored —
    /// there is nothing to protect there.
    pub(crate) send_after: &'static [DeviceFamily],
    /// Whether the extractor this rule uses validates a checksum strong
    /// enough (16-bit) to outrank a checksummed `FamilyOnly`. Ranks its
    /// evidence above a rule that only pattern-matches (UT8802, UT80x) or
    /// checks an 8-bit XOR (the 121GW) when two of them claim the same
    /// bytes.
    pub(crate) checksummed: bool,
    /// Whether a link that read a device-information characteristic
    /// ([`Transport::info_characteristic`]) is this family's: its GATT profile
    /// is the one that reads one. Such a link runs these families' rules
    /// alone, as a heard name would narrow it, even when the meter was renamed
    /// or opened by address.
    pub(crate) claims_info_links: bool,
    /// Classify the whole receive buffer. Called after every read, so it has
    /// to tolerate partial frames and scan every candidate offset itself: a
    /// bridge can deliver one UART byte per report, and the buffer is never
    /// cleared between windows.
    pub(crate) recognise: fn(&[u8], &Probing) -> Option<Evidence>,
}

/// What a recogniser concluded from the bytes received so far.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Evidence {
    /// A frame that pins a [`registry::DEVICES`] entry.
    Model {
        /// The entry the frame names.
        device: &'static registry::SelectableDevice,
        /// The model name the meter reported, where it sent one.
        reported_name: Option<String>,
    },
    /// The family is settled but no frame named the model: open `fallback`
    /// unless something better arrives before the window ends. It outranks a
    /// model claimed by a rule that validates no checksum — a UT61+ reading
    /// must never be second-guessed by the checksum-less UT8802 rule.
    FamilyOnly {
        /// The entry to open when nothing names the model.
        fallback: &'static registry::SelectableDevice,
    },
}

/// Which triggers have gone out so far, and what the link already says about
/// the meter, for the rules that depend on it: the UT181A and the UT171
/// stream the same frame shape, and only what elicited one tells the two
/// apart.
#[derive(Default)]
pub(crate) struct Probing {
    /// The families whose trigger has been sent, in the order they went out.
    pub(crate) sent: Vec<DeviceFamily>,
    /// The meter with the radio built in that the peer's advertised name
    /// picked, when that name is one registry entry's alone
    /// ([`crate::built_in_meters`]); `None` on an adapter or a cable, and
    /// when several meters share the name.
    pub(crate) advertised: Option<&'static registry::SelectableDevice>,
    /// What the link read from the meter at bring-up
    /// ([`Transport::info_characteristic`]): OWON's FFF2, which names the
    /// model. `None` on every other link.
    pub(crate) info_characteristic: Option<Vec<u8>>,
}

impl Probing {
    /// The trigger that went out last; `None` before the first one.
    pub(crate) fn last(&self) -> Option<DeviceFamily> {
        self.sent.last().copied()
    }

    /// Whether `family`'s trigger has gone out at all.
    pub(crate) fn has_sent(&self, family: DeviceFamily) -> bool {
        self.sent.contains(&family)
    }
}

/// A meter setting the host can read the options of and switch between.
///
/// All six are implemented; which of them a given family offers is the
/// family's own answer, and an empty choice list means "not offered".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Setting {
    /// Measurement mode. Choice ids are the family's own mode ids (UT181A: the
    /// mode word; the cycling families: the mode byte).
    Mode,
    /// Measurement range. Choice id [`AUTO_RANGE_ID`] is autorange, and id
    /// `n >= 1` is the n-th rung of the current mode's ladder, counting from
    /// one — not the family's own range value, because the UT61+ range byte
    /// is 0-based and rung 0 would collide with autorange. On the UT181A `n`
    /// is exactly what SET_RANGE takes; elsewhere `n - 1` indexes the
    /// family's own table.
    Range,
    /// Display hold. Choice id 0 is off, 1 is on.
    Hold,
    /// Relative (delta) reading. Choice id 0 is off, 1 is on.
    Rel,
    /// Minimum/maximum tracking. Choice id 0 is off, 1 is MAX, 2 is MIN, and
    /// 3 is AVG on the Voltcraft meters, whose button cycles all three — the
    /// UT181A has only the 0/1 pair.
    MinMax,
    /// Peak hold. Choice id 0 is off, 1 is P-MAX, 2 is P-MIN.
    Peak,
}

impl Setting {
    /// Every setting, in the order the CLI and GUI list them.
    pub const ALL: [Setting; 6] = [
        Setting::Mode,
        Setting::Range,
        Setting::Hold,
        Setting::Rel,
        Setting::MinMax,
        Setting::Peak,
    ];

    /// The choice id the reading's flags put this setting in, by the same rule
    /// `choices` marks the current one: the first of its states whose badge is
    /// lit, and off when none is. `None` for [`Setting::Mode`] and
    /// [`Setting::Range`], which a reading reports as fields of their own.
    pub fn state_shown(self, flags: &crate::flags::StatusFlags) -> Option<u16> {
        cycle::FlagSetting::of(self).map(|setting| setting.state(flags))
    }

    /// The lowercase word the CLI takes and prints for this setting.
    pub fn name(self) -> &'static str {
        match self {
            Setting::Mode => "mode",
            Setting::Range => "range",
            Setting::Hold => "hold",
            Setting::Rel => "rel",
            Setting::MinMax => "minmax",
            Setting::Peak => "peak",
        }
    }
}

impl std::fmt::Display for Setting {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// A value the host can switch a meter setting to from where it sits now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    /// Family-specific id handed back to `select` (UT181A mode: the mode word).
    pub id: u16,
    /// Display name in the same vocabulary as `Measurement::mode`.
    pub label: Cow<'static, str>,
    /// The meter sits on this value now.
    pub current: bool,
}

/// The [`Setting::Range`] choice id that means autorange, listed first and
/// reached by a command of its own rather than by pressing RANGE.
pub const AUTO_RANGE_ID: u16 = 0;

/// Label of the autorange choice, in the vocabulary of
/// `Measurement::range_label`.
pub(crate) const AUTO_RANGE_LABEL: &str = "Auto";

/// The refusal a family returns for a setting it cannot drive, kept in one
/// place so every family words it the same way.
pub(crate) fn unsupported_setting(setting: Setting) -> Error {
    Unsupported::Setting(setting).into()
}

/// Each device family implements this trait. Object-safe.
///
/// The Protocol owns its internal state (rx buffer, streaming trigger state, etc).
/// I/O is performed through the Transport reference passed to each method.
pub trait Protocol: Send {
    /// Post-transport initialization (e.g. send streaming trigger, purge FIFOs).
    fn init(&mut self, transport: &dyn Transport) -> Result<()>;

    /// Get the next measurement.
    /// For polled protocols: sends request + reads response.
    /// For streaming protocols: reads the next frame from the stream.
    fn request_measurement(&mut self, transport: &dyn Transport) -> Result<Measurement>;

    /// Whether the meter answers requests or sends on its own. Decided by
    /// `init` where the link matters (the UT61+ polls on a cable and streams
    /// over Bluetooth), so it is asked after it.
    ///
    /// Required: a streaming family left on a polled default would be read
    /// only when asked, and hand back frames that queued in between.
    fn delivery(&self) -> Delivery;

    /// Drop what the meter sent that nobody read yet: the link's queue and
    /// anything the protocol holds from it (a partial frame, a display part
    /// kept for the next reading). [`crate::Dmm`] calls it before a read
    /// that must see the meter as it is now.
    ///
    /// Required: a family whose meter is not behind `transport` (a replay,
    /// a simulation) would otherwise drop nothing and look as if it had.
    fn discard_input(&mut self, transport: &dyn Transport) -> Result<()>;

    /// Whether there is nothing more to read: a replay past its last frame.
    /// A meter never ends; it goes quiet, which is a timeout.
    fn ended(&self) -> bool {
        false
    }

    /// Whether this family's payloads are text, so recordings hold them as
    /// text rather than hex bytes (see [`crate::payload_text`]). Declared by
    /// the family, never guessed from the bytes: a reply that is not clean
    /// text is one sample in hex, not a reason to change family.
    fn text_payloads(&self) -> bool {
        false
    }

    /// The poll query whose reply each recorded frame carries, when the
    /// family wants recordings to stay decodable after that query changes.
    /// Written into a replay's optional `# query:` header line and, next to
    /// each sample, into capture reports and golden fixtures.
    fn recording_query(&self) -> Option<&'static str> {
        None
    }

    /// Parse one measurement payload off the wire as a recording holds it,
    /// decoded with `query`, the poll query the sample was taken under
    /// (`recording_query`), when the sample carries one. Live sessions and
    /// families whose poll never changed go through [`Self::parse_payload`].
    fn parse_recorded(&self, payload: &[u8], query: Option<&str>) -> Result<Measurement> {
        let _ = query;
        self.parse_payload(payload)
    }

    /// Replace identifying data in one captured wire frame (the bytes behind
    /// a report's `hex` field) before the report is saved. The default leaves
    /// the frame alone. A report scrubs a whole run of consecutive received
    /// frames' bytes at once, so a redaction cannot assume its input is one
    /// link-level frame.
    fn redact_capture_frame(&self, payload: &[u8]) -> Vec<u8> {
        payload.to_vec()
    }

    /// Parse one measurement payload off the wire, with no I/O.
    ///
    /// `payload` is exactly what [`Measurement::raw_payload`] carries for this
    /// family, which is what a `dmm-cli capture` report writes to a sample's
    /// `raw_hex`, or its `raw_text` for a family whose payloads are text —
    /// so a sample is a golden fixture's as it stands.
    ///
    /// Required rather than defaulted: a family that skipped it would have its
    /// golden fixtures silently never run.
    fn parse_payload(&self, payload: &[u8]) -> Result<Measurement>;

    /// Send a named command ("hold", "range", "auto", etc.).
    /// Returns UnsupportedCommand for unknown commands.
    ///
    /// The default refuses every command, which is the whole answer for a
    /// family that only streams.
    fn send_command(&mut self, _transport: &dyn Transport, command: &str) -> Result<()> {
        Err(Unsupported::Command(command.to_string()).into())
    }

    /// Request device name. Returns None if the protocol doesn't support it.
    ///
    /// Default `None` — only the UT61+ family and the Voltcraft meters have a
    /// name query on the wire.
    fn get_name(&mut self, _transport: &dyn Transport) -> Result<Option<String>> {
        Ok(None)
    }

    /// The registry entry a name from [`Protocol::get_name`] names, for a
    /// family whose name identifies the model; [`crate::Dmm`] compares it
    /// with the model this protocol was opened as.
    ///
    /// Default `None`: a family whose names do not map one-to-one onto
    /// entries leaves it, so a correctly picked meter is never warned about.
    fn entry_named(&self, _name: &str) -> Option<&'static registry::SelectableDevice> {
        None
    }

    /// The registry entry whose data the meter sends, once a packet showed
    /// it is another model than this entry's, for the apps to say which to
    /// pick. Default `None`: a family whose packets don't tell its models
    /// apart.
    fn sends_other_entry(&self) -> Option<&'static registry::SelectableDevice> {
        None
    }

    /// Whether the meter wants [`Protocol::get_name`] answered before `init`
    /// starts it on `transport`. [`crate::Dmm`] asks, or uses the name it
    /// already has, then runs `init`; the protocol keeps no name of its own.
    ///
    /// Default `false`.
    fn name_before_init(&self, _transport: &dyn Transport) -> bool {
        false
    }

    /// Whether the meter itself sends some readings two at a time, so
    /// readings arriving in pairs say nothing about the link and get no
    /// notice ([`crate::stream::MeasurementStream::take_late_readings`]).
    ///
    /// Default `false`.
    fn groups_readings(&self) -> bool {
        false
    }

    /// The longest one exchange with a silent meter takes, a read or a press
    /// and the read after it: how long a caller that stops may have to wait.
    /// A setting change that reads the meter back more than once can outlast
    /// it.
    ///
    /// Default: the wait [`framing::read_frame`] uses. A family that waits
    /// longer for a reply, or for a press's ack before it reads, says so.
    fn read_wait(&self) -> Duration {
        framing::READ_TIMEOUT
    }

    /// Static device profile information.
    fn profile(&self) -> &DeviceProfile;

    /// Capture steps for the guided protocol capture wizard.
    /// Returns basic measurement mode steps that any user can run.
    fn capture_steps(&self) -> Vec<CaptureStep> {
        vec![]
    }

    /// Per-range resolution/accuracy specs for reading `m`. It takes the
    /// whole reading because the mode and range bytes alone may not pick the
    /// table (coupling, for one, can live elsewhere in the payload).
    /// Default `None` — families without a spec table can leave this unimplemented.
    fn spec_info(&self, _m: &Measurement) -> Option<&'static SpecInfo> {
        None
    }

    /// The sheet row whose figures [`Protocol::spec_info`] gives reading
    /// `m`, for checking a spec against the sheet: the spec itself, but where
    /// a family shows a reading a view of its row (a VC920 reading lists its
    /// own display's column of the two printed).
    #[cfg(test)]
    fn spec_source(&self, m: &Measurement) -> Option<&'static SpecInfo> {
        self.spec_info(m)
    }

    /// Whether a reading shows its row's bands under labels of its own
    /// ([`Protocol::spec_source`]): the sheet's band labels are then the
    /// review sheet's alone, not text to translate, and the family lists
    /// the labels a reading gets in its `all_labels`.
    #[cfg(any(test, feature = "test-support"))]
    fn relabels_sheet_bands(&self) -> bool {
        false
    }

    /// Per-mode specs (input impedance, overload protection, notes) for
    /// reading `m`.
    /// Default `None` — families without a spec table can leave this unimplemented.
    fn mode_spec_info(&self, _m: &Measurement) -> Option<&'static ModeSpecInfo> {
        None
    }

    /// Every spec table the model has, for checking the data against the
    /// manual (the `dump_specs` example). Default empty — families without a
    /// spec table can leave this unimplemented.
    fn spec_sheet(&self) -> Vec<SpecSheetTable> {
        Vec::new()
    }

    /// Values `setting` can be switched to without touching the dial, given
    /// the reading the meter is producing now.
    ///
    /// An empty list — the default — means the family cannot drive that
    /// setting remotely, so consumers hide the control rather than
    /// special-casing families. A one-entry list means the same: that entry is
    /// the value the meter already sits on, and offering it switches nothing.
    /// Return the family's own list either way; consumers decide what to draw.
    fn choices(&self, _setting: Setting, _current: &Measurement) -> Vec<Choice> {
        Vec::new()
    }

    /// Switch `setting` to the value `id` identifies, one of the ids
    /// [`Protocol::choices`] just returned for that setting.
    fn select(&mut self, _transport: &dyn Transport, setting: Setting, _id: u16) -> Result<()> {
        Err(unsupported_setting(setting))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_number_reads_a_sign_digits_and_a_point() {
        for (text, number) in [
            ("5", 5.0),
            ("-5.0", -5.0),
            ("+5.0", 5.0),
            ("5.", 5.0),
            (".5", 0.5),
            ("-.5", -0.5),
            ("00.123", 0.123),
        ] {
            let (value, reports) = capture_reports(|| display_number("test", text));
            assert!(
                matches!(value, MeasuredValue::Normal(v) if v == number),
                "{text}: {value:?}"
            );
            assert!(reports.is_empty(), "{text}: {reports:?}");
        }
    }

    /// `str::parse::<f64>` takes the first five of these, and the digits
    /// past f64's range parse as an infinity.
    #[test]
    fn display_number_reports_anything_else_as_no_reading() {
        let too_long = "9".repeat(400);
        for text in [
            "nan",
            "inf",
            "-infinity",
            "1e3",
            "1e999",
            too_long.as_str(),
            "CUT",
            "",
            "-",
            "+",
            ".",
            "1.2.3",
            "--1",
            "1-",
        ] {
            let (value, reports) = capture_reports(|| display_number("test", text));
            assert!(
                matches!(value, MeasuredValue::NoReading("?")),
                "{text}: {value:?}"
            );
            assert_eq!(
                reports,
                [format!(
                    "test: unrecognised display text: {text:?}, shown as no reading"
                )]
            );
        }
    }

    #[test]
    fn spells_ol_finds_the_word_wherever_the_point_lands() {
        for text in ["OL", ".OL", "O.L", "OL.", "-OL", "-O.L", "+OL"] {
            assert!(spells_ol(text), "{text}");
        }
        for text in [
            "", "1.234", "-0.5", "----", "EF", "CUT", "L0", "LO", "O", "L", "0L", "OLD", "HOLD",
            "COOL", "--OL",
        ] {
            assert!(!spells_ol(text), "{text}");
        }
    }

    #[test]
    fn the_unknown_mode_fallbacks_are_recognised() {
        assert!(is_unknown_mode(&unknown_mode(0x05)));
        assert!(is_unknown_mode(&unknown_mode16(0x1234)));
        assert!(!is_unknown_mode("DC V"));
        assert_eq!(unknown_byte_mode(0x05), unknown_mode(0x05));
        assert_eq!(unknown_byte_mode(0x0105), unknown_mode16(0x0105));
    }

    /// Every device's capture steps, with the device id for failure messages.
    fn all_steps() -> Vec<(&'static str, Stability, Vec<CaptureStep>)> {
        registry::DEVICES
            .iter()
            .map(|d| {
                let proto = (d.new_protocol)();
                (d.id, proto.profile().stability, proto.capture_steps())
            })
            .collect()
    }

    /// A key step's start state names a mode another step of the same device
    /// expects: a label nothing reaches would hold the key until Enter.
    #[test]
    fn every_start_state_names_a_mode_a_step_expects() {
        for (id, _, steps) in all_steps() {
            let expected: Vec<&str> = steps
                .iter()
                .filter_map(|s| s.expect.and_then(|e| e.mode))
                .collect();
            for step in &steps {
                if let Some(mode) = step.starts_from.and_then(|e| e.mode) {
                    assert!(expected.contains(&mode), "{id} {}: {mode}", step.id);
                }
            }
        }
    }

    /// A step waits for a reading whose mode equals its label exactly, so a
    /// label the device's parser never builds (a typo, "u" for "µ", a
    /// sibling's wording) would wait for ever on the meter. The family
    /// sweeps hold each device's listed modes to what its parser builds.
    #[test]
    fn every_mode_a_step_waits_for_is_one_its_device_shows() {
        use crate::text::TextKind;
        for (id, _, steps) in all_steps() {
            let modes: std::collections::BTreeSet<String> = crate::text::listed()
                .of_device(id, &[TextKind::Mode])
                .into_iter()
                .map(|(_, mode)| mode)
                .collect();
            for step in &steps {
                for (what, expect) in [("expects", step.expect), ("starts from", step.starts_from)]
                {
                    if let Some(mode) = expect.and_then(|e| e.mode) {
                        assert!(
                            modes.contains(mode),
                            "{id} step {} {what} {mode:?}, which its parser never builds",
                            step.id
                        );
                    }
                }
            }
        }
    }

    /// A brief press is said in whole words, and a hold anywhere in the
    /// clause or a time after the key is refused.
    #[test]
    fn a_brief_press_is_told_from_a_hold() {
        use super::test_support::assert_pressed_briefly;
        let refused = |text: &'static str| {
            std::panic::catch_unwind(|| {
                assert_pressed_briefly("t", &[CaptureStep::basic("s", text)], "BLE", &[]);
            })
            .is_err()
        };
        for held in [
            "Press BLE with the leads shorted",
            "press BLE briefly or for 2s to pair",
            "press BLE briefly for a 2-second hold",
            "tap BLE briefly and hold it",
            "keep BLE held briefly",
            "press BLE briefly for two seconds",
        ] {
            assert!(refused(held), "{held:?}");
        }
        for brief in [
            "press BLE briefly",
            "short-press BLE",
            "give BLE a short press",
        ] {
            assert!(!refused(brief), "{brief:?}");
        }
    }

    /// The modes device `id`'s parser can build that no capture step waits
    /// for, and why. Several families list modes decoder-wide, not per
    /// model, so most of these are modes the model lacks.
    fn modes_without_a_step(id: &str) -> Vec<&'static str> {
        // A unit lit with neither AC nor DC: no documented ZOTEK state
        // lights one (zotek/layout.rs `Lit::coupling`).
        const ZOTEK_UNCOUPLED: [&str; 5] = ["V", "mV", "A", "mA", "µA"];
        // The ZT-5BQ and ZT-5B name mV, mA and µA as ranges of V and A.
        const ZOTEK_PREFIXED: [&str; 6] = ["AC mA", "AC mV", "AC µA", "DC mA", "DC mV", "DC µA"];
        // Every 15-byte OWON lists the whole function table (spec §9.4),
        // power under each context; `has` is what the model's dial reaches.
        const OWON15: [&str; 40] = [
            "AC power A",
            "AC power Ah",
            "AC power V",
            "AC power VA",
            "AC power W",
            "AC power Wh",
            "DC power A",
            "DC power Ah",
            "DC power V",
            "DC power VA",
            "DC power W",
            "DC power Wh",
            "USB power A",
            "USB power Ah",
            "USB power V",
            "USB power VA",
            "USB power W",
            "USB power Wh",
            "Power A",
            "Power Ah",
            "Power V",
            "Power VA",
            "Power W",
            "Power Wh",
            "AC+DC V",
            "Angle",
            "Compass",
            "HV AC V",
            "HV DC V",
            "Inrush",
            "Motor",
            "Motor 1-2-3",
            "Motor 3-2-1",
            "Power factor",
            "Scope",
            "Solar",
            "Time",
            "hFE",
            "°C",
            "°F",
        ];
        let owon15 = |has: &[&str]| -> Vec<&'static str> {
            OWON15.into_iter().filter(|m| !has.contains(m)).collect()
        };
        // The OW67B's and VC871's power displays: W, VA and V on AC, W and
        // V on DC and USB; USB W's frames are open, so its steps expect no
        // mode, and which F4 press shows USB Ah and Wh is unknown.
        const OW67_POWER: [&str; 6] = [
            "AC power V",
            "AC power W",
            "DC power V",
            "DC power W",
            "USB power V",
            "Power factor",
        ];
        let mut modes = match id {
            id if d_family(id) == Some(DeviceFamily::Ut61EPlus) => {
                let mut modes = crate::protocol::ut61eplus::Ut61PlusProtocol::unreached_modes(id);
                if id == "ut202bt" {
                    // `aca` takes the clamp's AC A under either code; Hz
                    // and °F come only on the secondary display.
                    modes.extend(["AC A", "Clamp AC A", "Hz", "°F"]);
                }
                modes
            }
            // No AC mV position, and the AC+DC key works on AC only; the
            // UT804 has no W position.
            "ut804" => vec!["AC mV", "AC+DC mV", "Power"],
            // The power meter's coupling is three modes now; "Power" is what
            // a recording under the poll before the coupling query joined it
            // decodes to, and no step shows it.
            "opendm40" => vec!["Power"],
            "ut71a" | "ut71b" | "ut71cde" | "vc920" => vec!["AC mV", "AC+DC mV"],
            // The auto position's annunciators are undocumented, so
            // `auto_idle` checks the value alone; the layout has no INRUSH.
            "zt300ab" => [&ZOTEK_UNCOUPLED[..], &["Auto", "Inrush"]].concat(),
            // A and mA only, duty on the sub-display, no INRUSH, NCV,
            // temperature or Auto word.
            "zt5566se" => [
                &ZOTEK_UNCOUPLED[..],
                &[
                    "AC µA", "DC µA", "Duty %", "Inrush", "NCV", "°C", "°F", "Auto",
                ],
            ]
            .concat(),
            // The jaw reads AC only, % has no documented key, and `auto_*`
            // and the diode/continuity steps are too coarse to name a mode.
            "zt5bq" => [
                &ZOTEK_UNCOUPLED[..],
                &ZOTEK_PREFIXED[..],
                &["DC A", "Duty %", "Auto", "Continuity", "Diode"],
            ]
            .concat(),
            // No duty on SEL and no INRUSH.
            "zt5b" => [
                &ZOTEK_UNCOUPLED[..],
                &ZOTEK_PREFIXED[..],
                &["Duty %", "Inrush"],
            ]
            .concat(),
            // The low-pass filter is held REL "in AC mode" (manual p.33),
            // open beyond AC V; the °C/°F setting names the `temp` step's
            // mode.
            "121gw" => vec!["LPF A", "LPF mA", "LPF mV", "LPF µA", "°C", "°F"],
            // An app code no manual function matches (spec §6.5).
            "bm78xbt" => vec!["LoZ Ω"],
            // The reference impedance shows for a second as dBm starts; the
            // logging models have no dBm.
            "bm86x" | "bm82x" => vec!["dBm reference"],
            "bm52x" => vec!["dBm", "dBm reference"],
            // How °C or °F is chosen is not stated in either manual.
            "ow18b" | "ow18e" => vec!["°C", "°F"],
            "b33" => vec!["hFE", "°F"],
            "b41t+" => vec!["hFE"],
            "cm2100b" => vec!["hFE", "°C", "°F"],
            // The clamps list the other 15-byte meters' functions too.
            "cms101" | "cms061" => vec![
                "4-20mA",
                "AC+DC V",
                "Angle",
                "Compass",
                "HV AC V",
                "HV DC V",
                "Motor",
                "Motor 1-2-3",
                "Motor 3-2-1",
                "Power A",
                "Power Ah",
                "Power V",
                "Power Wh",
                "Power factor",
                "Solar",
                "Time",
                "hFE",
                "°C",
                "°F",
            ],
            "ow65b" => owon15(&[]),
            "ow67b" => owon15(&OW67_POWER),
            "ow69b" => owon15(&["AC+DC V"]),
            "vc871" => owon15(&[&OW67_POWER[..], &["°C", "°F"]].concat()),
            "vc891" => owon15(&["AC+DC V", "°C", "°F"]),
            // Motor's rotation needs three live phases.
            "vc915" => owon15(&["AC+DC V", "Motor", "°C", "°F"]),
            // Which of Solar, Angle and Compass the PV steps show is
            // undocumented.
            "vc925pv" => owon15(&["HV AC V", "HV DC V", "°C", "°F"]),
            _ => vec![],
        };
        modes.sort_unstable();
        modes
    }

    /// Every mode a device's parser can build has a step that waits for
    /// it, or [`modes_without_a_step`] says why not; and nothing is said
    /// of a mode that has a step or that the parser never builds. A mode
    /// another mode qualifies ("Peak V AC") goes with its base.
    #[test]
    fn every_mode_a_device_shows_has_a_step() {
        use crate::text::{TextKind, qualify};
        let all = crate::text::listed();
        for (id, _, steps) in all_steps() {
            if steps.is_empty() {
                continue;
            }
            let of = |kind| -> Vec<String> {
                all.of_device(id, &[kind])
                    .into_iter()
                    .map(|(_, text)| text)
                    .collect()
            };
            let modes = of(TextKind::Mode);
            let qualifiers = of(TextKind::Qualifier);
            let qualified = |m: &str| {
                qualifiers
                    .iter()
                    .any(|q| modes.iter().any(|base| base != m && qualify(q, base) == m))
            };
            let expected: std::collections::BTreeSet<&str> = steps
                .iter()
                .filter_map(|s| s.expect.and_then(|e| e.mode))
                .collect();
            let mut without: Vec<&str> = modes
                .iter()
                .map(String::as_str)
                .filter(|m| !qualified(m) && !expected.contains(m))
                .collect();
            without.sort_unstable();
            assert_eq!(without, modes_without_a_step(id), "{id}");
        }
    }

    #[test]
    fn a_flag_settings_state_follows_setting_numbering() {
        use crate::flags::StatusFlags;
        let shown = |setting: Setting, flags: StatusFlags| setting.state_shown(&flags);
        let off = StatusFlags::default();
        for setting in [Setting::Hold, Setting::Rel, Setting::MinMax, Setting::Peak] {
            assert_eq!(shown(setting, off), Some(0), "{setting}");
        }
        for (setting, id, flags) in [
            (Setting::Hold, 1, StatusFlags { hold: true, ..off }),
            (Setting::Rel, 1, StatusFlags { rel: true, ..off }),
            (Setting::MinMax, 1, StatusFlags { max: true, ..off }),
            (Setting::MinMax, 2, StatusFlags { min: true, ..off }),
            (Setting::MinMax, 3, StatusFlags { avg: true, ..off }),
            (
                Setting::Peak,
                1,
                StatusFlags {
                    peak_max: true,
                    ..off
                },
            ),
            (
                Setting::Peak,
                2,
                StatusFlags {
                    peak_min: true,
                    ..off
                },
            ),
        ] {
            assert_eq!(shown(setting, flags), Some(id), "{setting} {id}");
        }
        // Several badges lit read as the first: the UT181A lights MIN and MAX
        // together for its one "on".
        let both = StatusFlags {
            min: true,
            max: true,
            ..off
        };
        assert_eq!(shown(Setting::MinMax, both), Some(1));
        // The reading says these in fields of their own.
        assert_eq!(shown(Setting::Mode, both), None);
        assert_eq!(shown(Setting::Range, both), None);
    }

    /// A family declares the commands it takes in its profile and accepts
    /// them in `send_command`; the two are edited apart, and a name in the
    /// profile that the match does not answer only shows up as a refusal on
    /// real hardware.
    ///
    /// Nothing answers the transport, so a command that reaches the wire
    /// fails as a timeout — only the name lookup is under test.
    #[test]
    fn every_advertised_command_is_accepted() {
        let transport = crate::transport::mock::MockTransport::new(vec![]);
        for device in registry::DEVICES {
            let mut proto = (device.new_protocol)();
            let commands = proto.profile().supported_commands;
            for &command in commands {
                if let Err(Error::UnsupportedCommand(msg)) = proto.send_command(&transport, command)
                {
                    panic!("{} advertises {command:?} but refused it: {msg}", device.id);
                }
            }
        }
    }

    /// A name no meter knows is refused before anything is written, and a
    /// meter that offers no commands refuses the common ones the same way:
    /// a stray `dmm-cli command` must not reach the meter as some other
    /// frame. (Unlisted aliases, such as `range_auto`, are accepted on
    /// purpose, so this is not "every unlisted name".)
    #[test]
    fn unknown_commands_are_refused_unsent() {
        for device in registry::DEVICES.iter().filter(|d| d.requires_hardware) {
            let mut proto = (device.new_protocol)();
            let mut names = vec!["bogus"];
            if proto.profile().supported_commands.is_empty() {
                names.extend([command::HOLD, command::RANGE, command::REL, ""]);
            }
            for name in names {
                let transport = crate::transport::mock::MockTransport::new(vec![]);
                let sent = proto.send_command(&transport, name);
                assert!(
                    matches!(sent, Err(Error::UnsupportedCommand(_))),
                    "{} {name:?}: {sent:?}",
                    device.id
                );
                assert!(
                    transport.written.borrow().is_empty(),
                    "{} {name:?}",
                    device.id
                );
            }
        }
    }

    /// A GUI presses a listed key by its command, so every one is a command
    /// the profile advertises; otherwise the key would draw and be refused.
    #[test]
    fn every_meter_key_is_an_advertised_command() {
        for device in registry::DEVICES {
            let profile = *(device.new_protocol)().profile();
            let keys = profile.meter_keys;
            let commands = keys
                .functions
                .iter()
                .chain(keys.context)
                .map(|key| key.command)
                .chain(keys.button_labels.iter().map(|button| button.command));
            for command in commands {
                assert!(
                    profile.supported_commands.contains(&command),
                    "{} lists key {command:?} it does not advertise",
                    device.id
                );
            }
        }
    }

    /// A gate step without an expectation files samples nobody can judge.
    #[test]
    fn every_gate_step_has_an_expect() {
        for (id, _, steps) in all_steps() {
            for step in steps.iter().filter(|s| s.gate) {
                assert!(
                    step.expect.is_some(),
                    "{id} gate step {} has no expect",
                    step.id
                );
            }
        }
    }

    /// The spec table and row a reading is given are ones its entry's spec
    /// sheet lists ([`assert_spec_on_sheet`]), over every golden reading and
    /// each mock scenario's first reading, and each source whose entry has a
    /// sheet must reach a row of it. The UT61+ checks its lookups more
    /// closely in its own spec tests, the simulated ZT-5B forwards to the
    /// ZT-5B driver, which the zt5b goldens cover, and the UT803 and CMS101,
    /// with no golden directory yet, have their families' own coverage tests;
    /// the VC920's feed every reading through the same check.
    #[test]
    fn every_spec_a_reading_gets_is_on_its_sheet() {
        use crate::mock::{MockMode, MockProtocol};
        for id in golden_ids() {
            let (protocol, readings) = golden_readings(&id);
            let mut reached = false;
            for (file, m) in &readings {
                reached |= assert_spec_on_sheet(protocol.as_ref(), m, &format!("{id}/{file}"));
            }
            assert!(
                reached || protocol.spec_sheet().is_empty(),
                "{id}: no golden reading reaches a row of its spec sheet"
            );
        }
        let mut reached = false;
        for &mode in MockMode::ALL {
            let mut protocol = MockProtocol::with_mode(mode);
            let m = protocol
                .request_measurement(&crate::transport::NullTransport)
                .unwrap();
            reached |= assert_spec_on_sheet(&protocol, &m, &format!("mock {mode:?}"));
        }
        assert!(reached, "no mock reading reaches a row of its spec sheet");
    }

    /// A device short of `Verified` is one nobody has finished running, so its
    /// step list must still have something left to confirm.
    #[test]
    fn unverified_devices_leave_steps_to_verify() {
        for (id, stability, steps) in all_steps() {
            if !stability.is_verified() {
                assert!(
                    steps.iter().any(|s| !s.verified),
                    "{id} is {} but every capture step is verified",
                    stability.label()
                );
            }
        }
    }

    /// A `.verified()` step claims a hardware run, and an Experimental device
    /// has had none: a step copied from a sibling carries the sibling's mark
    /// (`docs/adding-devices.md`). A PartlyVerified device may hold the
    /// marks of the run that made it so.
    #[test]
    fn experimental_devices_claim_no_verified_step() {
        for (id, stability, steps) in all_steps() {
            if stability == Stability::Experimental {
                let verified: Vec<&str> =
                    steps.iter().filter(|s| s.verified).map(|s| s.id).collect();
                assert!(
                    verified.is_empty(),
                    "{id} is Experimental but claims {verified:?} verified"
                );
            }
        }
    }

    /// The UT61+/UT161 step list is shared, so the siblings would inherit the
    /// UT61E+'s hardware history unless `verified_if` gates it.
    #[test]
    fn ut61_siblings_declare_nothing_verified() {
        for (id, stability, steps) in all_steps() {
            if id == "ut61eplus" {
                assert!(
                    steps.iter().any(|s| s.verified),
                    "the UT61E+ is verified hardware and must say so"
                );
                continue;
            }
            let ut61_sibling = (d_family(id) == Some(DeviceFamily::Ut61EPlus))
                && stability == Stability::Experimental;
            if ut61_sibling {
                assert!(
                    steps.iter().all(|s| !s.verified),
                    "{id} has never been run, so no step may claim verification"
                );
            }
        }
    }

    /// What a step tagged with each need says one of, and what only such a
    /// step says: a tag pinned to the wrong step is caught by the first, and
    /// a step asking for equipment it never tags by the second. "battery",
    /// "temperature", "loop" and "module" also turn up untagged (the
    /// meter's own battery, "Unplug the module", the open-lead 4-20 mA
    /// steps), so they are checked one way only.
    fn need_phrases(need: Need) -> (&'static [&'static str], &'static [&'static str]) {
        const LIVE: &[&str] = &["live wire", "live mains wire", "live conductor"];
        match need {
            Need::ShortedLeads => (&["together"], &["together"]),
            Need::DcSource => (
                &["dc source", "battery"],
                &["dc source", "series with a battery"],
            ),
            Need::AcSource => (
                &["ac source", "ac current", "ac load"],
                &[
                    "a low-voltage ac",
                    "ac source above",
                    "on the ac source",
                    "wire carrying ac current",
                    "on the ac current",
                ],
            ),
            Need::Thermocouple => (
                &["temperature"],
                &["type-k thermocouple", "k-type thermocouple"],
            ),
            Need::LiveWire => (LIVE, LIVE),
            Need::PowerAdapter => (&["its adapter"], &["its adapter"]),
            Need::Transistor => (&["transistor"], &["transistor"]),
            Need::Scr => (&["thyristor"], &["thyristor"]),
            Need::LoopSource => (&["loop"], &["loop source", "loop calibrator"]),
            Need::PowerModule => (&["module"], &["power module"]),
            Need::PvAdapter => (&["lx-925"], &["lx-925"]),
        }
    }

    /// The checklist prints labels, so each must say something and say it
    /// only once.
    #[test]
    fn need_labels_are_distinct_and_non_empty() {
        for (i, need) in Need::ALL.iter().enumerate() {
            assert!(!need.label().is_empty(), "{need:?} has no label");
            for other in &Need::ALL[i + 1..] {
                assert_ne!(
                    need.label(),
                    other.label(),
                    "{need:?} and {other:?} share a label"
                );
            }
        }
    }

    /// A step asking for equipment must name it and tag it, or the user
    /// reads a checklist that does not match the instructions they are
    /// given, or is never asked for the equipment up front.
    #[test]
    fn tagged_steps_name_what_they_need() {
        for (id, _, steps) in all_steps() {
            for step in &steps {
                let text = step.instruction.to_lowercase();
                for need in Need::ALL {
                    let (phrases, only_tagged) = need_phrases(need);
                    if step.needs.contains(&need) {
                        assert!(
                            phrases.iter().any(|p| text.contains(p)),
                            "{id} step {} claims {need:?} but its instruction says none of {phrases:?}",
                            step.id
                        );
                    } else {
                        assert!(
                            !only_tagged.iter().any(|p| text.contains(p)),
                            "{id} step {} asks for {need:?} ({only_tagged:?}) without tagging it",
                            step.id
                        );
                    }
                }
            }
        }
    }

    fn d_family(id: &str) -> Option<DeviceFamily> {
        registry::find_device(id).map(|d| d.family)
    }

    /// No device's parser panics on bytes it did not frame: replay files
    /// and `dmm-cli triage` hand file bytes to `parse_payload` with no
    /// checksum in front, and a family with no golden fixtures has no other
    /// sweep. Every length up to 128 bytes, all zeros, all ones and seeded
    /// random bytes; only that each call returns is checked.
    #[test]
    fn no_parser_panics_on_short_or_random_payloads() {
        use test_support::pseudo_random;
        let mut panics = Vec::new();
        for device in registry::DEVICES {
            let protocol = (device.new_protocol)();
            // Seeded from the id, so a failure reproduces and no two
            // devices see the same bytes.
            let mut seed = device.id.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
                (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
            });
            for len in 0..=128 {
                let mut inputs = vec![vec![0x00; len], vec![0xFF; len]];
                for _ in 0..4 {
                    inputs.push((0..len).map(|_| pseudo_random(&mut seed) as u8).collect());
                }
                for input in inputs {
                    let parsed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        capture_reports(|| protocol.parse_payload(&input))
                    }));
                    if parsed.is_err() {
                        panics.push(format!("{}: {len} bytes: {input:02X?}", device.id));
                    }
                }
            }
        }
        assert!(
            panics.is_empty(),
            "parsers panicked:\n{}",
            panics.join("\n")
        );
    }
}
