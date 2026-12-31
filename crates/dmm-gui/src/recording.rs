use crate::markers::{Marker, Markers};
use crate::settings::DEFAULT_MAX_SAMPLES;
use dmm_lib::measurement::Measurement;
use dmm_shared::export::{CsvLayout, Rows, device_comment};
use std::collections::{HashSet, VecDeque};
use std::io::Write;
use std::ops::Range;
use std::time::{Instant, SystemTime};

/// Render samples as a CSV document, provenance header included.
///
/// Returns the finished bytes so the caller can hand them to a writer thread
/// without duplicating the sample buffer — a full buffer is ~170 MB of
/// `Sample`s, while the rendered CSV is a fraction of that and takes one pass
/// instead of half a million allocations.
///
/// `layout` fixes the columns for the whole file — see [`CsvLayout`] for what
/// the slot counts mean. Each row claims only as many of the reserved trailing
/// groups as its own [`Sample::extra_aux`] says it carries, because a scale
/// switched on mid-recording leaves the earlier samples without one.
///
/// `marked` are the markers on buffered samples, oldest first (see
/// [`Recording::marked`]), written when `layout` has marker columns, and
/// `rows` whether the samples without one are written too.
pub fn render_csv(
    samples: std::collections::vec_deque::Iter<'_, Sample>,
    marked: &[&Marker],
    rows: Rows,
    device_model: &str,
    layout: CsvLayout,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    // ~72 bytes covers a typical row (RFC3339 timestamp, mode, value, unit,
    // range, flags) without repeated growth on large buffers; each aux slot
    // adds roughly another 20.
    let row_bytes = 72 + layout.aux_slots() * 20;
    let mut buf: Vec<u8> = Vec::with_capacity(row_count(&samples, marked, rows) * row_bytes + 128);
    writeln!(buf, "{}", device_comment(device_model))?;
    {
        let mut wtr = csv::Writer::from_writer(&mut buf);
        wtr.write_record(layout.header().iter().map(|c| c.as_ref()))?;
        for (s, marker) in written(samples, marked, rows) {
            let ts = dmm_shared::export::timestamp(s.wall_time);
            let cells = layout.row(&s.measurement, &ts, None, s.extra_aux, marker);
            wtr.write_record(cells.iter().map(|c| c.as_ref()))?;
        }
        wtr.flush()?;
    }
    Ok(buf)
}

/// Render samples as a JSON document: the `_metadata` line naming the meter,
/// then one object per sample.
///
/// Every line comes from [`dmm_shared::export`], which is also what
/// `dmm-cli read --format json` prints, so a script reading one binary's file
/// works on the other's. `experimental` marks readings decoded by a protocol
/// no report has confirmed, as the CLI's does.
///
/// `marked` are the markers on buffered samples, oldest first, and `rows`
/// which samples are written, as for [`render_csv`]; `view` is the graph's
/// view, saved in the metadata line. Returns the file's bytes, as
/// [`render_csv`] does.
pub(crate) fn render_json(
    samples: std::collections::vec_deque::Iter<'_, Sample>,
    marked: &[&Marker],
    rows: Rows,
    device_model: &str,
    experimental: bool,
    view: Option<&str>,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let metadata = dmm_shared::export::metadata_line(device_model, view);
    // A reading with no sub-values runs to roughly 400 bytes; growing from
    // there beats growing from nothing on a half-million-sample buffer.
    let capacity = metadata.len() + 1 + row_count(&samples, marked, rows) * 400;
    let mut out: Vec<u8> = Vec::with_capacity(capacity);
    out.extend_from_slice(metadata.as_bytes());
    out.push(b'\n');
    for (s, marker) in written(samples, marked, rows) {
        let ts = dmm_shared::export::timestamp(s.wall_time);
        dmm_shared::export::write_measurement_json(
            &mut out,
            &s.measurement,
            &ts,
            experimental,
            None,
            marker,
        )?;
        out.push(b'\n');
    }
    Ok(out)
}

/// The samples an export of `rows` writes, oldest first, each with the number
/// and note of the marker on it. `marked` are the markers on `samples`, as
/// [`Recording::marked`] gives them.
///
/// A marker stands for a time, and two readings can share one: a replay file
/// keeps milliseconds, and Bluetooth can hand over two frames inside one. The
/// first carries the number and note, as in the log; a marked export keeps
/// them all, as nothing says which was meant.
pub(crate) fn written<'a>(
    samples: std::collections::vec_deque::Iter<'a, Sample>,
    marked: &'a [&'a Marker],
    rows: Rows,
) -> impl Iterator<Item = (&'a Sample, Option<(u32, &'a str)>)> {
    let mut marks = MarkCursor::new(marked);
    let mut marked_at = None;
    samples.filter_map(move |s| {
        let marker = marks.on(s);
        let at = Some(s.measurement.timestamp);
        if marker.is_some() {
            marked_at = at;
        }
        (rows.keeps(marker) || marked_at == at).then_some((s, marker))
    })
}

/// How many samples [`written`] gives.
pub(crate) fn row_count(
    samples: &std::collections::vec_deque::Iter<'_, Sample>,
    marked: &[&Marker],
    rows: Rows,
) -> usize {
    match rows {
        Rows::All => samples.len(),
        Rows::Marked => written(samples.clone(), marked, rows).count(),
    }
}

/// Walks the markers alongside the samples as an export writes them out, both
/// in time order, so matching them costs one pass rather than a search per
/// sample.
struct MarkCursor<'a> {
    marked: std::iter::Peekable<std::slice::Iter<'a, &'a Marker>>,
}

impl<'a> MarkCursor<'a> {
    fn new(marked: &'a [&'a Marker]) -> Self {
        Self {
            marked: marked.iter().peekable(),
        }
    }

    /// The number and note of the marker on `s`, if any.
    fn on(&mut self, s: &Sample) -> Option<(u32, &'a str)> {
        let at = s.measurement.timestamp;
        // Markers on readings before this one were on no sample of this file.
        while self.marked.next_if(|m| m.at < at).is_some() {}
        self.marked
            .next_if(|m| m.at == at)
            .map(|m| (m.number, m.note.as_str()))
    }
}

/// Render samples as a replay file `--replay` can play back, or `None` when
/// they carry no wire bytes to play, through the [`dmm_shared::replay::Writer`]
/// dmm-cli writes its replays with.
///
/// `link` is what the samples arrived over, so a session played back from the
/// file is on the link the meter was. `marked` are the markers on buffered
/// samples, oldest first, as for [`render_csv`]. `view` is the graph's view,
/// saved in a `# view:` line. `model` is the name the meter gave for itself,
/// as `dmm-cli` writes it; `None` writes no `# model:` line.
///
/// `None` when any sample has an empty payload: the mock synthesises its
/// readings, so there is no frame to hand a parser. `query` is the poll the
/// frames answer, from an imported recording's `# query:` line; `None` writes
/// what the family's poll is today.
pub(crate) fn render_replay(
    samples: std::collections::vec_deque::Iter<'_, Sample>,
    marked: &[&Marker],
    device_id: &str,
    model: Option<&str>,
    link: Option<dmm_lib::transport::Link>,
    query: Option<&str>,
    view: Option<&str>,
) -> Option<String> {
    let mut marks = MarkCursor::new(marked);
    let mut rest = samples.peekable();
    let first = *rest.peek()?;
    let mut writer = dmm_shared::replay::Writer::new(device_id, model.map(str::to_string), link);
    // The recording's own query, not the live one: its frames answer it.
    if query.is_some() {
        writer.set_query(query.map(str::to_string));
    }
    writer.set_view(view.map(str::to_string));
    // Offset digits and a newline, plus three characters per payload byte.
    // Frame length is fixed per family, so the first sample sizes the rest.
    let mut out =
        String::with_capacity(rest.len() * (10 + 3 * first.measurement.raw_payload.len()));
    for s in rest {
        writer.push(&mut out, &s.measurement, marks.on(s)).ok()?;
    }
    Some(out)
}

/// A single recorded sample.
///
/// Holds the underlying `Measurement` directly so both the recording panel
/// and the exports consume exactly the same data shape the protocol produced,
/// and static-lookup-table strings (`mode`, `unit`, `range_label`) stay as
/// `Cow::Borrowed` instead of being re-cloned onto the heap for every sample.
///
/// The meter's own frame is kept with it: it is what [`render_replay`] writes,
/// and it is the only part of a reading no decoded field can reconstruct.
#[derive(Debug, Clone)]
pub struct Sample {
    pub wall_time: SystemTime,
    pub measurement: Measurement,
    /// How many trailing sub-values of `measurement` were appended by
    /// software (a transform's `Raw`) rather than sent by the meter, as of
    /// the moment this sample was recorded.
    ///
    /// Per-sample rather than per-file because a scale can be switched on
    /// mid-recording: without it the export would read the last sub-value of
    /// an earlier row as the appended one and file a meter's Frequency under
    /// the `Raw` column.
    pub extra_aux: usize,
}

impl Sample {
    pub fn from_measurement(m: &Measurement, extra_aux: usize) -> Self {
        Self {
            wall_time: m.wall_time,
            measurement: m.clone(),
            extra_aux,
        }
    }
}

/// What Export… saves: a recording, when there is one, or else the graph's
/// history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BufferRole {
    /// Nothing recorded: Export… saves the readings the graph holds.
    /// Disposable, as the graph is.
    History,
    /// Record was pressed: Export… saves that recording, kept until the next
    /// one starts or it is discarded.
    Recording,
}

/// A recording's samples, by the sequence number each got as it was pushed.
#[derive(Debug)]
enum Span {
    /// In the store: from `start`, up to `end` once stopped (exclusive).
    InStore { start: u64, end: Option<u64> },
    /// Stopped and left behind by the history: its samples, moved out of the
    /// store so the store can let go of what came between.
    Detached(VecDeque<Sample>),
}

/// The samples an export waiting on its save dialog will write, as they were
/// at the click.
#[derive(Debug)]
enum ExportPin {
    /// The current recording's first `len` samples, wherever the span keeps
    /// them.
    Recording { len: usize },
    /// Samples in the store, by sequence number: the history at the click,
    /// or a recording dropped since while its samples were still in the
    /// store.
    Store(Range<u64>),
    /// Moved out of the store: the history passed them, or a recording left
    /// behind was dropped.
    Owned(VecDeque<Sample>),
}

/// The full readings: the graph's history, and a recording as a slice of
/// the same store.
///
/// One store, so a reading both hold is paid for once. The history is the
/// store from `history_start` on, following the graph: it restarts with the
/// graph and on Clear. A recording is the samples pushed between Record and
/// Stop, and carries on across those restarts. While it
/// runs, both end at the newest reading and the store is the longer of the
/// two. Once stopped and passed by the history — the graph restarted, or
/// dropped its oldest — it moves out into a buffer of its own, so memory is
/// at most the recording plus the history, and while a save dialog is open,
/// the samples its export pinned (see [`Recording::pin_export`]).
#[derive(Debug)]
pub struct Recording {
    /// Time-ordered, as readings arrive.
    store: VecDeque<Sample>,
    /// The sequence number of `store`'s first sample: one per push, counted
    /// from the start of the session, so a position survives the front being
    /// trimmed.
    front_seq: u64,
    /// Where the history starts; `None` for "at the next reading", after
    /// Clear or a new meter.
    history_start: Option<u64>,
    span: Option<Span>,
    /// What an export waiting on its save dialog will write; at most one.
    pin: Option<ExportPin>,
    /// Session time the current recording started at, from the caller's
    /// [`Clock`](dmm_lib::Clock). Session time rather than wall time so a
    /// mock run on a bent clock shows a duration its samples agree with.
    start_time: Option<Instant>,
    /// How many of the recording's samples are known to have reached a file,
    /// of either export format: always its first ones, as a recording's front
    /// is never trimmed.
    exported_count: usize,
    /// Which recording the samples belong to, bumped whenever one starts or
    /// is discarded. An export names the epoch it rendered, so a save dialog
    /// that outlives its recording cannot mark the next one saved.
    epoch: u64,
    /// Samples the history holds, and a recording stops at, from the Buffer
    /// size setting (which bounds the graph history by the same number).
    ///
    /// A sample carrying only the meter's main reading is roughly 340 bytes —
    /// about 240 inline, plus the `display_raw` heap string and the meter's
    /// own frame — so the default 500K is on the order of 170 MB. Each
    /// sub-value the meter sends adds another ~140 bytes, which puts a
    /// four-sub-value meter (UT181A) at ~900 bytes per sample, or ~450 MB at
    /// the same bound. A stopped recording kept beside the history can take
    /// as much again.
    max_samples: usize,
    /// The markers the last CSV or JSON export of this recording wrote, each
    /// as its [`marker_key`]: a marker, or a note, missing from it exists in
    /// no file. Bounded by the markers, one per sample at most.
    saved_markers: HashSet<u64>,
}

/// One marker — its reading, number and note — as a value an export can
/// keep: a note edited back to what the file has gives the same one.
fn marker_key(m: &Marker) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (m.at, m.number, &m.note).hash(&mut h);
    h.finish()
}

/// The sample of `samples` taken at `at`.
fn find_sample(samples: &VecDeque<Sample>, at: Instant) -> Option<&Sample> {
    position(samples, at).map(|i| &samples[i])
}

/// Where in `samples` the reading taken at `at` is. Samples are in time
/// order, so this is a binary search.
fn position(samples: &VecDeque<Sample>, at: Instant) -> Option<usize> {
    let i = samples.partition_point(|s| s.measurement.timestamp < at);
    samples
        .get(i)
        .is_some_and(|s| s.measurement.timestamp == at)
        .then_some(i)
}

/// Whether `range` of `samples` holds the reading taken at `at`.
fn slice_holds(samples: &VecDeque<Sample>, range: Range<usize>, at: Instant) -> bool {
    position(samples, at).is_some_and(|i| range.contains(&i))
}

impl Recording {
    pub fn new() -> Self {
        Self {
            store: VecDeque::new(),
            front_seq: 0,
            history_start: None,
            span: None,
            pin: None,
            start_time: None,
            exported_count: 0,
            epoch: 0,
            max_samples: DEFAULT_MAX_SAMPLES,
            saved_markers: HashSet::new(),
        }
    }

    pub fn role(&self) -> BufferRole {
        if self.span.is_some() {
            BufferRole::Recording
        } else {
            BufferRole::History
        }
    }

    /// The sequence number the next pushed sample gets.
    fn next_seq(&self) -> u64 {
        self.front_seq + self.store.len() as u64
    }

    /// Where `seq` sits in the store, clamped to it.
    fn index(&self, seq: u64) -> usize {
        (seq.saturating_sub(self.front_seq) as usize).min(self.store.len())
    }

    /// The recording's samples: a buffer, and the range of it that is the
    /// recording. Empty with no recording.
    pub(crate) fn recording_slice(&self) -> (&VecDeque<Sample>, Range<usize>) {
        match &self.span {
            None => (&self.store, 0..0),
            Some(Span::Detached(samples)) => (samples, 0..samples.len()),
            Some(Span::InStore { start, end }) => (
                &self.store,
                self.index(*start)..end.map_or(self.store.len(), |end| self.index(end)),
            ),
        }
    }

    /// The history's samples, as [`Recording::recording_slice`].
    pub(crate) fn history_slice(&self) -> (&VecDeque<Sample>, Range<usize>) {
        let start = self
            .history_start
            .map_or(self.store.len(), |seq| self.index(seq));
        (&self.store, start..self.store.len())
    }

    /// What Export… saves: the recording, or with none, the history.
    pub(crate) fn export_slice(&self) -> (&VecDeque<Sample>, Range<usize>) {
        match self.role() {
            BufferRole::Recording => self.recording_slice(),
            BufferRole::History => self.history_slice(),
        }
    }

    /// The recording's samples, oldest first.
    pub(crate) fn recording_samples(&self) -> std::collections::vec_deque::Iter<'_, Sample> {
        let (samples, range) = self.recording_slice();
        samples.range(range)
    }

    /// The history's samples, oldest first.
    pub(crate) fn history_samples(&self) -> std::collections::vec_deque::Iter<'_, Sample> {
        let (samples, range) = self.history_slice();
        samples.range(range)
    }

    /// The samples Export… saves, oldest first.
    pub(crate) fn export_samples(&self) -> std::collections::vec_deque::Iter<'_, Sample> {
        let (samples, range) = self.export_slice();
        samples.range(range)
    }

    fn recording_len(&self) -> usize {
        self.recording_slice().1.len()
    }

    /// Keep the samples Export… saves as they are now, for an export whose
    /// save dialog is opening: whatever happens to the recording or the
    /// history meanwhile, [`Recording::pinned_samples`] hands them back until
    /// [`Recording::unpin_export`]. Returns how many there are.
    ///
    /// Nothing is copied: a pinned recording keeps its samples anyway, and a
    /// pinned history keeps them in the store until the history drops them,
    /// when they move out.
    pub(crate) fn pin_export(&mut self) -> usize {
        debug_assert!(self.pin.is_none(), "one export at a time");
        let pin = match self.role() {
            BufferRole::Recording => ExportPin::Recording {
                len: self.recording_len(),
            },
            BufferRole::History => {
                let range = self.history_slice().1;
                let first = self.front_seq + range.start as u64;
                ExportPin::Store(first..first + range.len() as u64)
            }
        };
        self.pin = Some(pin);
        self.pinned_samples().len()
    }

    /// The samples [`Recording::pin_export`] kept, oldest first; none
    /// without a pin.
    pub(crate) fn pinned_samples(&self) -> std::collections::vec_deque::Iter<'_, Sample> {
        let (samples, range) = self.pinned();
        samples.range(range)
    }

    /// Where the pinned samples are, as [`Recording::recording_slice`].
    fn pinned(&self) -> (&VecDeque<Sample>, Range<usize>) {
        match &self.pin {
            None => (&self.store, 0..0),
            Some(ExportPin::Recording { len }) => {
                let (samples, range) = self.recording_slice();
                (samples, range.start..range.start + (*len).min(range.len()))
            }
            Some(ExportPin::Store(seqs)) => {
                // `index` clamps, which would hide a lost sample.
                debug_assert!(seqs.start >= self.front_seq, "pinned samples were dropped");
                (&self.store, self.index(seqs.start)..self.index(seqs.end))
            }
            Some(ExportPin::Owned(samples)) => (samples, 0..samples.len()),
        }
    }

    /// Let the pinned samples go: the export has what it needs, or was
    /// cancelled. What nothing else holds is dropped and its memory given
    /// back.
    pub(crate) fn unpin_export(&mut self) {
        self.pin = None;
        let held = self.store.len();
        self.settle();
        if self.store.len() < held {
            self.store.shrink_to_fit();
        }
    }

    #[cfg(test)]
    pub(crate) fn is_pinned(&self) -> bool {
        self.pin.is_some()
    }

    /// Change the sample bound. Returns `true` if an active recording was
    /// stopped because it already held at least `n` samples.
    ///
    /// A recording never throws away what it has captured, so lowering the
    /// bound past a running capture ends it rather than truncating it, and a
    /// stopped one is kept whole. The history drops its oldest samples at
    /// once and gives the memory back, as the graph does.
    pub fn set_max_samples(&mut self, n: usize) -> bool {
        self.max_samples = n;
        let stopped = self.is_active() && self.recording_len() >= n;
        if stopped {
            self.stop();
        }
        let held = self.store.len();
        self.settle();
        // Only when samples went: after a raise, giving back the spare
        // capacity would copy the store now and again as it regrows.
        if self.store.len() < held {
            self.store.shrink_to_fit();
        }
        stopped
    }

    /// Start or stop recording, `now` being the session time it happens at.
    ///
    /// Starting drops the previous recording but leaves the history alone.
    /// A recording stopped before it captured anything leaves nothing to
    /// keep, so Export… goes back to the history.
    pub fn toggle(&mut self, now: Instant) {
        if self.is_active() {
            self.stop();
            if self.recording_len() == 0 {
                // An export never pins an empty slice.
                debug_assert!(!matches!(self.pin, Some(ExportPin::Recording { .. })));
                self.span = None;
            }
        } else {
            self.start_new(Some(Span::InStore {
                start: self.next_seq(),
                end: None,
            }));
            self.start_time = Some(now);
        }
        self.settle();
    }

    /// End a running recording at the samples it has.
    fn stop(&mut self) {
        let next = self.next_seq();
        if let Some(Span::InStore {
            end: end @ None, ..
        }) = &mut self.span
        {
            *end = Some(next);
        }
    }

    /// Put `span` in place of the recording, with nothing of it exported.
    ///
    /// An export pinned on the recording being replaced takes its samples
    /// over, as far as the click saw them.
    fn start_new(&mut self, span: Option<Span>) {
        let old = std::mem::replace(&mut self.span, span);
        if let Some(ExportPin::Recording { len }) = self.pin {
            self.pin = Some(match old {
                Some(Span::InStore { start, .. }) => ExportPin::Store(start..start + len as u64),
                Some(Span::Detached(mut samples)) => {
                    samples.truncate(len);
                    ExportPin::Owned(samples)
                }
                None => {
                    debug_assert!(false, "a recording pin with no recording");
                    ExportPin::Owned(VecDeque::new())
                }
            });
        }
        self.exported_count = 0;
        self.epoch += 1;
        self.saved_markers.clear();
    }

    /// Drop the recording. The history is left as it is: Export… saves the
    /// readings the graph holds, the recording's among them.
    pub fn discard(&mut self) {
        self.start_new(None);
        self.settle();
    }

    /// Restart the history at the next reading, as the graph's Clear drops
    /// its points. A recording is left alone: Clear has never discarded a
    /// capture.
    pub fn clear_history(&mut self) {
        self.history_start = None;
        self.settle();
    }

    /// Start the history no earlier than `start`, the graph's oldest point,
    /// so the history holds what the graph does. Only ever forward: a
    /// history cleared takes none of its readings back. A recording spans
    /// the graph's resets and is left alone.
    ///
    /// `start` itself is kept: it is the reading the graph restarted on.
    pub fn trim_before(&mut self, start: Instant) {
        let Some(current) = self.history_start else {
            return;
        };
        let at = self
            .store
            .partition_point(|s| s.measurement.timestamp < start);
        self.history_start = Some(current.max(self.front_seq + at as u64));
        self.settle();
    }

    /// Whether the history holds nothing yet: it restarts with the next
    /// reading, which is when the caller latches what it will export under.
    pub(crate) fn history_is_empty(&self) -> bool {
        self.history_slice().1.is_empty()
    }

    /// Hold the history to its bound, drop what neither the history, the
    /// recording nor a pinned export holds, and move a stopped recording or
    /// pinned samples the history has left behind out of the store.
    fn settle(&mut self) {
        let next = self.next_seq();
        if let Some(start) = &mut self.history_start {
            *start = (*start).max(next.saturating_sub(self.max_samples as u64));
        }
        let history_from = self.history_start.unwrap_or(next);
        // Before the recording: its move-out drains everything up to its
        // end, and pinned samples in the store always come before it — a
        // history pin predates any recording in the store, and a recording
        // handed to its export was replaced by one starting later.
        if let Some(ExportPin::Store(pinned)) = &self.pin
            && pinned.end <= history_from
        {
            let (start, end) = (pinned.start, pinned.end);
            let pinned = self.move_out(start, end);
            self.pin = Some(ExportPin::Owned(pinned));
        }
        if let Some(Span::InStore {
            start,
            end: Some(end),
        }) = self.span
            && end <= history_from
        {
            let recorded = self.move_out(start, end);
            self.span = Some(Span::Detached(recorded));
        }
        let mut keep_from = match self.span {
            Some(Span::InStore { start, .. }) => start.min(history_from),
            _ => history_from,
        };
        if let Some(ExportPin::Store(pinned)) = &self.pin {
            keep_from = keep_from.min(pinned.start);
        }
        let drop = self.index(keep_from);
        self.store.drain(..drop);
        self.front_seq += drop as u64;
    }

    /// The samples `from..to` as a buffer of their own, with everything in
    /// the store before them dropped: nothing else holds them.
    fn move_out(&mut self, from: u64, to: u64) -> VecDeque<Sample> {
        debug_assert!(from >= self.front_seq, "samples to move out were dropped");
        let from = self.index(from);
        let to = self.index(to);
        let moved: VecDeque<Sample> = self.store.drain(..to).skip(from).collect();
        self.front_seq += to as u64;
        // The store grew to hold both; it holds the rest alone now.
        self.store.shrink_to_fit();
        moved
    }

    /// Whether the history or the recording holds the reading taken at `at`.
    pub(crate) fn holds(&self, at: Instant) -> bool {
        self.sample_at(at).is_some()
    }

    /// The reading taken at `at`, if the history or the recording holds it.
    pub(crate) fn sample_at(&self, at: Instant) -> Option<&Sample> {
        find_sample(&self.store, at).or_else(|| match &self.span {
            Some(Span::Detached(samples)) => find_sample(samples, at),
            _ => None,
        })
    }

    /// Whether the recording holds the reading taken at `at`.
    pub(crate) fn in_recording(&self, at: Instant) -> bool {
        let (samples, range) = self.recording_slice();
        slice_holds(samples, range, at)
    }

    /// The markers of `markers` that sit on samples Export… saves, oldest
    /// first: what an export writes.
    pub(crate) fn marked<'a>(&self, markers: impl Iterator<Item = &'a Marker>) -> Vec<&'a Marker> {
        let (samples, range) = self.export_slice();
        markers
            .filter(|m| slice_holds(samples, range.clone(), m.at))
            .collect()
    }

    /// `marked` — the markers on buffered samples, from
    /// [`Recording::marked`] — as an export records them: see
    /// [`Recording::mark_exported`].
    pub(crate) fn marker_keys(marked: &[&Marker]) -> HashSet<u64> {
        marked.iter().map(|m| marker_key(m)).collect()
    }

    /// The recording's markers that its last CSV or JSON export doesn't hold
    /// — a marker deleted since loses nothing.
    fn unsaved_markers<'a>(&'a self, markers: &'a Markers) -> impl Iterator<Item = &'a Marker> {
        let (samples, range) = self.recording_slice();
        markers.iter().filter(move |m| {
            slice_holds(samples, range.clone(), m.at)
                && !self.saved_markers.contains(&marker_key(m))
        })
    }

    /// How many of the recording's markers, or their notes, its last CSV or
    /// JSON export doesn't hold. None with no recording.
    ///
    /// With [`Recording::unexported_count`], what starting a new recording
    /// would lose: Export… saves the recording while there is one, so all of
    /// it counts, even what the graph still holds.
    pub(crate) fn unsaved_marker_count(&self, markers: &Markers) -> usize {
        self.unsaved_markers(markers).count()
    }

    /// What Discard would lose that no file holds: the recording's unexported
    /// samples the history no longer holds, and the unsaved markers on them.
    /// The rest stays for Export… to save as the graph's readings.
    pub(crate) fn lost_on_discard(&self, markers: &Markers) -> (usize, usize) {
        let history_from = self.history_start.unwrap_or(self.next_seq());
        let left_behind = match &self.span {
            None => 0..0,
            Some(Span::Detached(samples)) => self.exported_count..samples.len(),
            Some(Span::InStore { start, end }) => {
                let end = end.unwrap_or(self.next_seq()).min(history_from);
                let first = (start + self.exported_count as u64).min(end);
                self.index(first)..self.index(end)
            }
        };
        let samples = left_behind.len();
        let markers = match &self.span {
            Some(Span::Detached(_)) => self.unsaved_markers(markers).count(),
            _ => {
                let history = self.history_slice().1.start;
                self.unsaved_markers(markers)
                    .filter(|m| position(&self.store, m.at).is_some_and(|i| i < history))
                    .count()
            }
        };
        (samples, markers)
    }

    /// The recording's current run — see `epoch`.
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// Most sub-values any sample Export… saves carries. The export sizes its
    /// aux columns from the device profile, but a profile is only known while
    /// connected — this is the floor that keeps a capture exportable in full
    /// after the meter is unplugged.
    pub fn max_aux_seen(&self) -> usize {
        self.export_samples()
            .map(|s| s.measurement.aux_values.len())
            .max()
            .unwrap_or(0)
    }

    /// Samples captured since the last successful export.
    ///
    /// Non-zero means starting a new recording would destroy data that
    /// exists nowhere else, which is what the Record confirmation prompt
    /// checks. Always zero with no recording: the history goes with the
    /// graph's resets unasked.
    pub fn unexported_count(&self) -> usize {
        self.recording_len().saturating_sub(self.exported_count)
    }

    /// Record that the first `count` samples of the recording of `epoch`
    /// reached a file.
    ///
    /// Takes the count that was actually written rather than the current
    /// length: samples arriving while the export ran are not in that file and
    /// must still count as unexported. An export of an earlier epoch marks
    /// nothing — the samples it wrote are gone, and the ones in their place
    /// are in no file.
    ///
    /// `markers` is [`Recording::marker_keys`] of what the export wrote.
    pub fn mark_exported(&mut self, epoch: u64, count: usize, markers: HashSet<u64>) {
        if epoch == self.epoch {
            self.exported_count = count.min(self.recording_len());
            self.saved_markers = markers;
        }
    }

    /// Record that the markers of the recording of `epoch` reached a file
    /// of the marked readings alone: its samples between them did not, and
    /// stay as unexported as they were. An earlier epoch marks nothing, as
    /// for [`Recording::mark_exported`].
    pub fn mark_markers_exported(&mut self, epoch: u64, markers: HashSet<u64>) {
        if epoch == self.epoch {
            self.saved_markers = markers;
        }
    }

    /// Push a sample. Returns `true` if the recording just became full, which
    /// stops it.
    ///
    /// Every reading joins the history; a running recording takes it too,
    /// up to the bound.
    ///
    /// `extra_aux` is the caller's current [`Sample::extra_aux`]: how many of
    /// this reading's trailing sub-values software appended.
    pub fn push(&mut self, m: &Measurement, extra_aux: usize) -> bool {
        let seq = self.next_seq();
        self.history_start.get_or_insert(seq);
        self.store.push_back(Sample::from_measurement(m, extra_aux));
        let full = self.is_active() && self.recording_len() >= self.max_samples;
        if full {
            self.stop();
        }
        self.settle();
        full
    }

    /// Whether a recording is running: started and not yet stopped.
    pub fn is_active(&self) -> bool {
        matches!(self.span, Some(Span::InStore { end: None, .. }))
    }

    /// Whether the recording holds as many samples as it can.
    pub fn is_full(&self) -> bool {
        self.recording_len() >= self.max_samples
    }

    /// How long the current recording has been running, in session seconds.
    ///
    /// `checked_duration_since` rather than subtraction: a `now` from before
    /// the start reads as zero instead of panicking.
    pub fn duration_secs(&self, now: Instant) -> f64 {
        self.start_time
            .and_then(|start| now.checked_duration_since(start))
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0)
    }
}

impl Default for Recording {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests;
