//! Export: the sample buffer — the recording, or with nothing recorded the
//! samples the graph holds — as a CSV, a JSON document or a replay file. The
//! save dialog runs off the UI thread; the render runs once it returns, from
//! the samples pinned at the click; the write runs off the UI thread again,
//! and its outcome comes back as a toast.

use dmm_lib::measurement::MeasuredValue;
use dmm_lib::transport::Link;
use dmm_shared::export::{CsvLayout, Rows};
use dmm_shared::l10n::Localizer;
use dmm_shared::tr;
use eframe::egui;
use log::{error, info, warn};
use std::collections::HashSet;
use std::collections::vec_deque;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::App;
use super::task::Task;
use super::toast::Toast;
use crate::markers::Marker;
use crate::recording::{
    BufferRole, Recording, Sample, render_csv, render_json, render_replay, row_count, written,
};

/// What the CSV's `# device:` comment says when nothing identified the meter
/// the samples came from.
pub(super) const UNKNOWN_DEVICE: &str = "unknown";

/// Extension of a replay file: the dialog's filter and default name for one.
/// `--replay` reads the file's header, not its name.
const REPLAY_EXTENSION: &str = "replay";

/// Why an export saved nothing. [`ExportError::text`] is what the toast
/// shows, in the GUI's language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ExportError {
    /// The recording holds no samples yet.
    NothingRecorded,
    /// Nothing buffered, and no meter to buffer anything.
    NotConnected,
    /// A meter is connected but has sent nothing yet.
    NoReadings,
    /// The mock's samples cannot be written as a replay file. The menu
    /// entry is disabled for the mock, so this only guards the call itself.
    NoWireFormat,
    /// A marked-readings export, and no marker on what Export… saves. The
    /// menu entries are disabled then, so this only guards the call itself.
    NoMarkers,
    /// An earlier export waits on its dialog or its write. Not about the
    /// dialog alone: a write has none to point at.
    InProgress,
    /// The dialog or the write went wrong.
    Failed(Failure),
}

/// Why a started export wrote nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Failure {
    /// The file system's, the renderer's or a panic's own words.
    Said(String),
    /// The pinned samples were dropped while the dialog was open.
    SamplesChanged,
}

impl ExportError {
    /// What the toast says, in the GUI's language.
    pub(super) fn text(&self, l10n: &Localizer) -> String {
        match self {
            Self::NothingRecorded => tr!(l10n, "export-nothing-recorded"),
            Self::NotConnected => tr!(l10n, "export-nothing-connect"),
            Self::NoReadings => tr!(l10n, "export-nothing-yet"),
            Self::NoWireFormat => tr!(l10n, "export-no-wire-format"),
            Self::NoMarkers => tr!(l10n, "export-no-markers"),
            Self::InProgress => tr!(l10n, "export-in-progress"),
            Self::Failed(Failure::Said(why)) => tr!(l10n, "export-failed", reason = why),
            Self::Failed(Failure::SamplesChanged) => tr!(l10n, "export-failed-changed"),
        }
        .into_owned()
    }
}

/// Which file the export writes. Settled before the dialog opens — by the
/// Export… label (a CSV) or the menu on its arrow — because the dialog hands
/// back the path the user saved and not the file type they picked, and the
/// GTK chooser keeps the name's extension when its filter changes.
///
/// A CSV or JSON file holds every reading or only the marked ones; a replay
/// copies every frame, so it has no such choice to make.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ExportFormat {
    Csv(Rows),
    Json(Rows),
    Replay,
}

impl ExportFormat {
    /// Every file Export… can write, in the order its menu offers them.
    #[cfg(test)]
    pub(super) const ALL: [Self; 5] = [
        Self::Csv(Rows::All),
        Self::Json(Rows::All),
        Self::Replay,
        Self::Csv(Rows::Marked),
        Self::Json(Rows::Marked),
    ];

    /// The extension of the dialog's one filter, and of the default name.
    fn extension(self) -> &'static str {
        match self {
            Self::Csv(_) => "csv",
            Self::Json(_) => "json",
            Self::Replay => REPLAY_EXTENSION,
        }
    }

    /// Which readings the file holds.
    fn rows(self) -> Rows {
        match self {
            Self::Csv(rows) | Self::Json(rows) => rows,
            Self::Replay => Rows::All,
        }
    }

    /// The label of the dialog's one filter.
    fn file_type(self, l10n: &Localizer) -> String {
        match self {
            Self::Csv(_) => tr!(l10n, "export-file-type-csv"),
            Self::Json(_) => tr!(l10n, "export-file-type-json"),
            Self::Replay => tr!(l10n, "export-file-type-replay"),
        }
        .into_owned()
    }

    /// The name the dialog opens with. Shared with `dmm-cli read -o`, so an
    /// export saved here and one the CLI wrote sort together.
    fn default_name(self, model: &str, mode: Option<&str>, start: SystemTime) -> String {
        dmm_shared::export::default_name(model, mode, start, self.extension(), self.rows())
    }
}

/// The mode the whole buffer stayed in, for the file name.
///
/// `None` once a recording crossed a function switch: naming that file after
/// the mode it started in would credit every later reading to it.
///
/// A word the meter shows instead of a reading ("Auto" with the probes
/// lifted) comes under a mode of its own but is no switch, so it is left out
/// — as `dmm-cli read -o` leaves it out of the name it picks.
fn single_mode<'s>(samples: impl Iterator<Item = &'s Sample>) -> Option<&'s str> {
    let mut modes = samples
        .filter(|s| !matches!(s.measurement.value, MeasuredValue::NoReading(_)))
        .map(|s| s.measurement.mode.as_ref());
    let first = modes.next()?;
    modes.all(|mode| mode == first).then_some(first)
}

/// What a finished export of a recording marks saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SavedMark {
    /// The buffer epoch written from.
    epoch: u64,
    /// The recording's markers as rendered.
    markers: HashSet<u64>,
    /// Whether the samples went into the file too: a marked-readings export
    /// saves the markers, and the samples between them are still in no file.
    samples: bool,
}

/// Result of an export, sent from the writer thread to the UI.
pub(super) struct ExportOutcome {
    /// For the toast: the samples written and the file's name, or why
    /// nothing was.
    written: Result<(usize, String), ExportError>,
    /// On a recording's success, what was saved and the samples written.
    /// Drives the recording's "saved" mark, so a buffer that reached a file
    /// doesn't prompt before being discarded.
    exported: Option<(SavedMark, usize)>,
}

/// An export as the click asked for it, waiting on its save dialog:
/// everything its render reads besides the samples, frozen then — which
/// meter, the columns, the markers — since all of it can change while the
/// dialog is open. The samples themselves are pinned in the
/// [`Recording`].
pub(super) struct ExportRequest {
    format: ExportFormat,
    /// The name the dialog opens on.
    default_name: String,
    /// The samples pinned for the render, every one Export… saves.
    sample_count: usize,
    /// The rows the file holds, for the toast: the marked ones alone in a
    /// marked-readings export.
    row_count: usize,
    /// What to mark saved once the file is written; `None` for the history,
    /// which nothing asks about before dropping.
    mark: Option<SavedMark>,
    device_model: std::borrow::Cow<'static, str>,
    /// The name the meter gave for itself, for a replay file's `# model:`
    /// line; `None` writes no line. Not `device_model`, the menu's name.
    reported_model: Option<String>,
    /// The CSV's columns, marker ones included when there are markers.
    csv_layout: CsvLayout,
    experimental: bool,
    /// The graph's view, saved in a JSON or replay file, as JSON text.
    view: Option<String>,
    /// A replay file's `# device:` id, link and query; `None` for any other
    /// format.
    replay: Option<(&'static str, Option<Link>, Option<String>)>,
    /// The markers on the exported samples, oldest first, as they were at
    /// the click.
    marked: Vec<Marker>,
}

impl ExportRequest {
    /// The file's bytes, from `samples`: the ones pinned at the click.
    fn render(&self, samples: vec_deque::Iter<'_, Sample>) -> Result<Vec<u8>, ExportError> {
        let marked: Vec<&Marker> = self.marked.iter().collect();
        match self.format {
            ExportFormat::Csv(rows) => {
                render_csv(samples, &marked, rows, &self.device_model, self.csv_layout).map_err(
                    |e| {
                        error!("CSV export failed: {e}");
                        ExportError::Failed(Failure::Said(e.to_string()))
                    },
                )
            }
            ExportFormat::Json(rows) => render_json(
                samples,
                &marked,
                rows,
                &self.device_model,
                self.experimental,
                self.view.as_deref(),
            )
            .map_err(|e| {
                error!("JSON export failed: {e}");
                ExportError::Failed(Failure::Said(e.to_string()))
            }),
            ExportFormat::Replay => self
                .replay
                .clone()
                .and_then(|(id, link, query)| {
                    render_replay(
                        samples,
                        &marked,
                        id,
                        self.reported_model.as_deref(),
                        link,
                        query.as_deref(),
                        self.view.as_deref(),
                    )
                })
                .map(String::into_bytes)
                .ok_or_else(|| {
                    warn!("replay export refused: the buffered samples carry no meter frames");
                    ExportError::NoWireFormat
                }),
        }
    }
}

/// An export under way: at most one at a time.
pub(super) enum PendingExport {
    /// Its save dialog is open.
    Choosing {
        /// Boxed: it holds the rendered view text and the markers, far
        /// larger than the other state's task.
        request: Box<ExportRequest>,
        /// The path picked, `None` when dismissed.
        dialog: Task<Option<PathBuf>>,
    },
    /// Rendered and being written.
    Writing(Task<ExportOutcome>),
}

/// Write one export to the path the user chose and say how it went.
///
/// Writes a sibling .tmp and renames it into place, so a crash mid-export
/// can't leave a truncated file at the user-chosen path.
///
/// `counts` are the rows the file holds, for the toast, and the samples the
/// render read, which a recording's saved mark counts.
fn write_export(
    path: &Path,
    bytes: &[u8],
    counts: (usize, usize),
    mark: Option<SavedMark>,
) -> ExportOutcome {
    export_outcome(path, dmm_shared::write_atomic(path, bytes), counts, mark)
}

/// The shared storage an export is under where no dialog asked for its
/// place, as on Android; `None` where one did.
fn unasked_root() -> Option<std::path::PathBuf> {
    cfg!(target_os = "android")
        .then(|| std::env::var_os("EXTERNAL_STORAGE"))
        .flatten()
        .map(Into::into)
}

/// How the toast names the file written to `path`. Its name, not the whole
/// path: the extension names the format written, which is the part the user
/// needs confirmed. With `root`, the storage a file manager shows, of an
/// export nobody was asked to place: the path from there, as nothing else
/// has told the user where the file went.
fn exported_as(path: &Path, root: Option<&Path>) -> String {
    root.and_then(|root| path.strip_prefix(root).ok())
        .map_or_else(
            || super::import::file_name(path),
            |below| below.display().to_string(),
        )
}

/// What the toast says, and what the recording marks saved, once the write
/// to `path` finished with `result`.
fn export_outcome(
    path: &Path,
    result: std::io::Result<()>,
    (row_count, sample_count): (usize, usize),
    mark: Option<SavedMark>,
) -> ExportOutcome {
    match result {
        Ok(()) => {
            info!("exported {row_count} samples to {}", path.display());
            ExportOutcome {
                written: Ok((row_count, exported_as(path, unasked_root().as_deref()))),
                exported: mark.map(|mark| (mark, sample_count)),
            }
        }
        Err(e) => {
            error!("export failed: {e}");
            ExportOutcome {
                written: Err(ExportError::Failed(Failure::Said(e.to_string()))),
                exported: None,
            }
        }
    }
}

impl App {
    /// Columns the buffered samples are written with.
    ///
    /// The profile's slot count fixes the layout, with the widest sample
    /// actually buffered as a floor: a recording can outlive the connection
    /// that declared the profile. The floor counts the meter's own
    /// sub-values, so the appended ones come off it first — otherwise a
    /// transform would widen the meter's group by one as well as adding its
    /// own trailing column.
    fn csv_layout(&self) -> CsvLayout {
        CsvLayout {
            family_slots: self.export_layout().aux_slots.max(
                self.capture
                    .recording
                    .max_aux_seen()
                    .saturating_sub(self.export_layout().extra_slots),
            ),
            extra_slots: self.export_layout().extra_slots,
            // Integrating is a CLI-only run mode.
            integral: false,
            // Set per export, from the markers it writes.
            markers: false,
        }
    }

    /// What an export of the buffer as `format` needs besides the samples,
    /// or the toast that says why there is nothing to save.
    ///
    /// Kept apart from the dialog so what an export writes can be checked
    /// without opening one.
    pub(super) fn prepare_export(
        &self,
        format: ExportFormat,
    ) -> Result<ExportRequest, ExportError> {
        // A fresh walk over the samples for each pass that reads them: a
        // borrowed iterator, nothing copied.
        let samples = || self.capture.recording.export_samples();
        let role = self.capture.recording.role();
        let Some(first) = samples().next() else {
            // Returning silently made the button and Ctrl+E look broken:
            // no file dialog, no message, nothing in the log. Say why.
            info!("export skipped: sample buffer is empty");
            return Err(self.nothing_to_export(role));
        };
        // The meter these samples came from, not whatever is selected now.
        // A meter that answered with no name to give is said to be unknown.
        let device_model = self
            .export_layout()
            .device
            .clone()
            .unwrap_or(UNKNOWN_DEVICE.into());
        // A replay is refused now rather than after the user picked a path:
        // the mock synthesises its readings, so a sample of it has no frame.
        let replay = match format {
            ExportFormat::Replay => {
                let id = self
                    .replay_device_id()
                    .filter(|_| samples().all(|s| !s.measurement.raw_payload.is_empty()));
                let Some(id) = id else {
                    warn!("replay export refused: the buffered samples carry no meter frames");
                    return Err(ExportError::NoWireFormat);
                };
                // What the samples came over, latched with the rest of the
                // provenance.
                Some((
                    id,
                    self.export_layout().link,
                    self.export_layout().query.clone(),
                ))
            }
            _ => None,
        };

        // The file is rendered only once the dialog returns a path, from the
        // samples pinned now: nothing is held while the dialog is open, and
        // the file still holds what the buffer held at the click, whatever
        // arrives, is dropped or discarded meanwhile.
        //
        // The name is built here, rather than in the dialog thread: the
        // first sample written is where the file starts.
        let marked = self.capture.recording.marked(self.markers.iter());
        let rows = format.rows();
        let written = || written(samples(), &marked, rows).map(|(s, _)| s);
        let Some(first_written) = written().next() else {
            info!("marked-readings export skipped: no marker on the buffered samples");
            return Err(ExportError::NoMarkers);
        };
        let default_name = format.default_name(
            &device_model,
            single_mode(written()),
            first_written.wall_time,
        );
        Ok(ExportRequest {
            format,
            default_name,
            sample_count: samples().len(),
            row_count: row_count(&samples(), &marked, rows),
            mark: (role == BufferRole::Recording).then(|| SavedMark {
                epoch: self.capture.recording.epoch(),
                markers: Recording::marker_keys(&marked),
                samples: rows == Rows::All,
            }),
            device_model,
            reported_model: self.export_layout().model.clone(),
            csv_layout: CsvLayout {
                markers: !marked.is_empty(),
                ..self.csv_layout()
            },
            experimental: self.experimental(),
            // Offsets from the file's own first reading, so the view lands
            // where it was in whatever session opens the file. None in a
            // marked-readings file: its first reading is another, and the
            // view would land elsewhere.
            view: (rows == Rows::All)
                .then(|| {
                    serde_json::to_string(&self.graph.view_state(first.measurement.timestamp)).ok()
                })
                .flatten(),
            replay,
            marked: marked.into_iter().cloned().collect(),
        })
    }

    /// What the samples Export… saves came from and are laid out as: the
    /// recording's, or with none, the history's.
    fn export_layout(&self) -> &super::capture::CaptureLayout {
        match self.capture.recording.role() {
            BufferRole::Recording => &self.capture.recording_layout,
            BufferRole::History => &self.capture.history_layout,
        }
    }

    /// Why an empty buffer has nothing to save, as what to do about it.
    fn nothing_to_export(&self, role: BufferRole) -> ExportError {
        match role {
            BufferRole::Recording => ExportError::NothingRecorded,
            BufferRole::History if !self.connection.state.is_linked() => ExportError::NotConnected,
            BufferRole::History => ExportError::NoReadings,
        }
    }

    /// Take the click: pin the samples, and open the save dialog with
    /// `open_dialog`, handed the name it opens with. Refused while an
    /// earlier export is under way, or with nothing to save.
    ///
    /// Tests pass a dialog they answer by hand.
    fn begin_export(
        &mut self,
        format: ExportFormat,
        open_dialog: impl FnOnce(String) -> Task<Option<PathBuf>>,
    ) -> Result<(), ExportError> {
        if self.export.is_some() {
            return Err(ExportError::InProgress);
        }
        let request = self.prepare_export(format)?;
        let pinned = self.capture.recording.pin_export();
        debug_assert_eq!(pinned, request.sample_count);
        info!(
            "export of {} samples: waiting for the save dialog",
            request.sample_count
        );
        let dialog = open_dialog(request.default_name.clone());
        // Stored here, with the pin, so the two cannot come apart.
        self.export = Some(PendingExport::Choosing {
            request: Box::new(request),
            dialog,
        });
        Ok(())
    }

    pub(super) fn export_recording(&mut self, ctx: &egui::Context, format: ExportFormat) {
        let last = self.settings.last_folder.clone();
        let file_type = format.file_type(&self.l10n);
        let open_dialog = |default_name| {
            Task::spawn("export-dialog", ctx, move || {
                let mut dialog = crate::file_dialog::FileDialog::new()
                    .set_file_name(default_name)
                    .add_filter(file_type, &[format.extension()]);
                if let Some(dir) = super::import::dialog_folder(last.as_deref()) {
                    dialog = dialog.set_directory(dir);
                }
                dialog.save_file()
            })
        };
        if let Err(why) = self.begin_export(format, open_dialog) {
            self.toasts.push(Toast::error(why.text(&self.l10n)));
        }
    }

    /// Whether the exported readings came off a protocol short of verified,
    /// as latched from the meter they came from.
    pub(super) fn experimental(&self) -> bool {
        self.export_layout().experimental
    }

    /// The meter whose frames a replay file would carry, as latched from the
    /// meter the samples came from. `None` for the mock, which has no wire
    /// format, and before any sample.
    pub(super) fn replay_device_id(&self) -> Option<&'static str> {
        self.export_layout().device_id
    }

    /// Fold in whatever the pending export's dialog or writer answered.
    pub(super) fn poll_export(&mut self, ctx: &egui::Context) {
        match &self.export {
            None => {}
            Some(PendingExport::Choosing { dialog, .. }) => {
                let Some(answer) = dialog.poll() else {
                    return;
                };
                let Some(PendingExport::Choosing { request, .. }) = self.export.take() else {
                    return;
                };
                match answer {
                    Ok(Some(path)) => {
                        self.remember_folder(&path);
                        match self.render_pinned(&request) {
                            Ok(bytes) => self.spawn_write(ctx, path, bytes, *request),
                            Err(why) => self.toasts.push(Toast::error(why.text(&self.l10n))),
                        }
                    }
                    Ok(None) => {
                        self.capture.recording.unpin_export();
                        info!("export cancelled");
                    }
                    Err(why) => {
                        self.capture.recording.unpin_export();
                        error!("export failed: {why}");
                        let message = ExportError::Failed(Failure::Said(why)).text(&self.l10n);
                        self.toasts.push(Toast::error(message));
                    }
                }
            }
            Some(PendingExport::Writing(writer)) => {
                let Some(outcome) = writer.poll() else {
                    return;
                };
                let outcome = outcome.unwrap_or_else(|why| {
                    error!("export failed: {why}");
                    ExportOutcome {
                        written: Err(ExportError::Failed(Failure::Said(why))),
                        exported: None,
                    }
                });
                if let Some((mark, count)) = outcome.exported {
                    // Samples that arrived while the export ran are not in
                    // that file, so mark only what was actually written — and
                    // only if the buffer still holds the recording it was
                    // written from. A marked-readings file saves the markers
                    // alone: the samples between them are still in no file.
                    if mark.samples {
                        self.capture
                            .recording
                            .mark_exported(mark.epoch, count, mark.markers);
                    } else {
                        self.capture
                            .recording
                            .mark_markers_exported(mark.epoch, mark.markers);
                    }
                }
                self.toasts.push(match outcome.written {
                    Ok((count, file)) => {
                        let message = tr!(self.l10n, "export-done", count = count, file = file);
                        Toast::info(message.into_owned())
                    }
                    Err(why) => Toast::error(why.text(&self.l10n)),
                });
                self.export = None;
            }
        }
    }

    /// Render `request` from the samples pinned at its click, then let them
    /// go, whatever the result.
    fn render_pinned(&mut self, request: &ExportRequest) -> Result<Vec<u8>, ExportError> {
        let samples = self.capture.recording.pinned_samples();
        let result = if samples.len() == request.sample_count {
            request.render(samples)
        } else {
            // Defensive: a pinned recording keeps its samples, and a
            // discard while pinned moves them into the pin, so no test can
            // reach this.
            // Never a short file under a toast claiming the full count.
            error!(
                "export failed: {} of {} pinned samples left",
                samples.len(),
                request.sample_count
            );
            Err(ExportError::Failed(Failure::SamplesChanged))
        };
        self.capture.recording.unpin_export();
        result
    }

    /// Write `bytes` to `path` off the UI thread; [`App::poll_export`]
    /// picks up the outcome.
    fn spawn_write(
        &mut self,
        ctx: &egui::Context,
        path: PathBuf,
        bytes: Vec<u8>,
        request: ExportRequest,
    ) {
        let ExportRequest {
            sample_count,
            row_count,
            mark,
            ..
        } = request;
        self.export = Some(PendingExport::Writing(Task::spawn(
            "export-write",
            ctx,
            move || write_export(&path, &bytes, (row_count, sample_count), mark),
        )));
    }
}

#[cfg(test)]
mod tests {
    /// A desktop names the file it was told to write; a phone, which was
    /// told nothing, says where the file went.
    #[test]
    fn an_export_nobody_placed_names_its_folder() {
        let root = Path::new("/storage/emulated/0");
        let path = root.join("Documents/dmm-tools/measurements-ut61eplus-dcv.csv");
        assert_eq!(exported_as(&path, None), "measurements-ut61eplus-dcv.csv");
        assert_eq!(
            exported_as(&path, Some(root)),
            "Documents/dmm-tools/measurements-ut61eplus-dcv.csv"
        );
        // The application's own folder, where Documents is closed to it.
        let own = root.join("Android/data/app/files/a.csv");
        assert_eq!(
            exported_as(&own, Some(root)),
            "Android/data/app/files/a.csv"
        );
        assert_eq!(
            exported_as(Path::new("/elsewhere/a.csv"), Some(root)),
            "a.csv"
        );
    }

    use super::*;
    use crate::app::connection::ConnectedMeter;
    use crate::app::test_support::test_app;
    use crate::settings::Settings;
    use dmm_lib::measurement::{AuxValue, MeasuredValue, Measurement};
    use std::collections::VecDeque;
    use std::time::Instant;

    /// A 1.234 V reading carrying `aux` sub-values of its own.
    fn measurement(aux: usize) -> Measurement {
        let mut m =
            dmm_lib::protocol::make_test_measurement(0x02, 0x01, b"  1.234", (0, 0), (0, 0, 0));
        m.aux_values = (0..aux)
            .map(|i| AuxValue {
                label: format!("sub{i}").into(),
                value: MeasuredValue::Normal(i as f64),
                unit: "V".into(),
                display_raw: Some(format!("{i}")),
                elapsed_secs: None,
            })
            .collect();
        m
    }

    /// An app whose profile declared `aux_slots` sub-value slots and reserved
    /// `extra_slots` trailing ones, holding one buffered sample per entry of
    /// `aux_counts`.
    fn app_holding(aux_slots: usize, extra_slots: usize, aux_counts: &[usize]) -> App {
        let mut app = test_app();
        app.capture.recording_layout.aux_slots = aux_slots;
        app.capture.recording_layout.extra_slots = extra_slots;
        app.capture.recording.toggle(std::time::Instant::now());
        for &aux in aux_counts {
            app.capture
                .recording
                .push(&measurement(aux), extra_slots.min(aux));
        }
        app
    }

    /// Readings `i` seconds after `t0`, pushed as a frame drains them.
    fn push_at(app: &mut App, t0: Instant, seconds: std::ops::Range<u64>) -> Vec<Instant> {
        seconds
            .map(|i| {
                let mut m = measurement(0);
                m.timestamp = t0 + std::time::Duration::from_secs(i);
                app.capture.recording.push(&m, 0);
                m.timestamp
            })
            .collect()
    }

    /// Discard leaves the recording's readings to the history, and Export…
    /// saves them with the ones before, markers included.
    #[test]
    fn export_after_discard_saves_the_graphs_readings_and_markers() {
        let mut app = test_app();
        let t0 = Instant::now();
        let before = push_at(&mut app, t0, 0..2);
        app.markers
            .add(before[1], SystemTime::now(), "1.234 V".into())
            .expect("a new marker");
        app.capture.recording.toggle(t0);
        push_at(&mut app, t0, 2..4);
        app.capture.recording.toggle(t0);
        app.capture.recording.discard();

        let prepared = app
            .prepare_export(ExportFormat::Csv(Rows::All))
            .expect("samples");
        assert_eq!(prepared.sample_count, 4);
        assert!(prepared.mark.is_none(), "the history marks nothing saved");
        let bytes = prepared
            .render(app.capture.recording.export_samples())
            .expect("rendering the history");
        let text = String::from_utf8(bytes).expect("CSV is UTF-8");
        let mut lines = text.lines().skip(1);
        assert!(lines.next().expect("a header").ends_with(",marker,note"));
        assert_eq!(lines.filter(|l| l.ends_with(",1,")).count(), 1, "{text}");
    }

    /// A recording of four readings, `marks` of them marked, the first with
    /// a note; the readings' times.
    fn recording_marked(marks: &[usize]) -> (App, Vec<Instant>) {
        let mut app = test_app();
        let t0 = Instant::now();
        app.capture.recording.toggle(t0);
        let at = push_at(&mut app, t0, 0..4);
        for (n, &i) in marks.iter().enumerate() {
            let note = if n == 0 { "load on" } else { "" };
            app.markers
                .add_noted(at[i], SystemTime::now(), "1.234 V".into(), note);
        }
        (app, at)
    }

    /// The data rows of a rendered CSV.
    fn csv_rows(app: &App, prepared: &ExportRequest) -> Vec<String> {
        let bytes = prepared
            .render(app.capture.recording.export_samples())
            .expect("rendering the recording");
        let text = String::from_utf8(bytes).expect("CSV is UTF-8");
        text.lines().skip(2).map(str::to_string).collect()
    }

    /// A marked-readings file holds the readings a marker is on, one row
    /// each, with the columns of a full one; its name ends in `-marked`, and
    /// the toast counts its rows, not the samples read.
    #[test]
    fn a_marked_readings_csv_holds_the_marked_readings_alone() {
        let (app, _) = recording_marked(&[1, 3]);
        let prepared = app
            .prepare_export(ExportFormat::Csv(Rows::Marked))
            .expect("marked readings to write");
        assert_eq!(prepared.sample_count, 4, "every sample is pinned");
        assert_eq!(prepared.row_count, 2);
        assert!(
            prepared.default_name.ends_with("-marked.csv"),
            "{}",
            prepared.default_name
        );
        let rows = csv_rows(&app, &prepared);
        assert_eq!(rows.len(), 2, "{rows:?}");
        assert!(rows[0].ends_with(",1,load on"), "{}", rows[0]);
        assert!(rows[1].ends_with(",2,"), "{}", rows[1]);

        let full = app
            .prepare_export(ExportFormat::Csv(Rows::All))
            .expect("samples to write");
        assert_eq!(full.row_count, 4);
        assert_eq!(csv_rows(&app, &full).len(), 4);
    }

    /// Two readings can share a time: a replay file keeps milliseconds, and
    /// Bluetooth can hand over two frames inside one. The marker stands for
    /// that time, so both are rows and the toast counts both; the first
    /// carries the number and note, as in a full export.
    #[test]
    fn a_marked_readings_csv_keeps_every_reading_at_the_marked_time() {
        let (mut app, at) = recording_marked(&[3]);
        let mut twin = measurement(0);
        twin.timestamp = at[3];
        app.capture.recording.push(&twin, 0);
        let prepared = app
            .prepare_export(ExportFormat::Csv(Rows::Marked))
            .expect("a marked reading to write");
        let rows = csv_rows(&app, &prepared);
        assert_eq!(rows.len(), 2, "{rows:?}");
        assert_eq!(prepared.row_count, 2);
        assert!(rows[0].ends_with(",1,load on"), "{}", rows[0]);
        assert!(rows[1].ends_with(",,"), "{}", rows[1]);

        let full = app
            .prepare_export(ExportFormat::Csv(Rows::All))
            .expect("samples to write");
        assert!(csv_rows(&app, &full).ends_with(&rows), "the same two rows");
    }

    /// The JSON file holds the marked readings and no graph view: the view's
    /// times count from the file's first reading, which is another here.
    #[test]
    fn a_marked_readings_json_keeps_no_view() {
        let (app, _) = recording_marked(&[2]);
        let full = app
            .prepare_export(ExportFormat::Json(Rows::All))
            .expect("samples to write");
        assert!(full.view.is_some(), "a full file keeps the view");
        let prepared = app
            .prepare_export(ExportFormat::Json(Rows::Marked))
            .expect("a marked reading to write");
        assert!(prepared.view.is_none());
        let bytes = prepared
            .render(app.capture.recording.export_samples())
            .expect("rendering the recording");
        let text = String::from_utf8(bytes).expect("JSON is UTF-8");
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2, "metadata and one reading: {text}");
        assert!(!lines[0].contains("\"view\""), "{}", lines[0]);
        assert!(lines[1].contains("\"marker\":1"), "{}", lines[1]);
    }

    /// The name is the marked readings': the mode they stayed in, though the
    /// recording crossed another, as `dmm-cli read --marked-only -o` names it.
    #[test]
    fn a_marked_readings_file_is_named_after_its_own_rows() {
        let mut app = test_app();
        let t0 = Instant::now();
        app.capture.recording.toggle(t0);
        let mut at = Vec::new();
        for i in 0..4 {
            let mut m = measurement(0);
            m.timestamp = t0 + std::time::Duration::from_secs(i);
            if i >= 2 {
                m.mode = "AC V".into();
            }
            app.capture.recording.push(&m, 0);
            at.push(m.timestamp);
        }
        for &i in &[2, 3] {
            app.markers
                .add(at[i], SystemTime::now(), "1.234 V".into())
                .expect("a new marker");
        }
        let full = app
            .prepare_export(ExportFormat::Csv(Rows::All))
            .expect("samples");
        assert!(!full.default_name.contains("AC-V"), "{}", full.default_name);
        let marked = app
            .prepare_export(ExportFormat::Csv(Rows::Marked))
            .expect("marked readings");
        assert!(
            marked.default_name.contains("-AC-V-") && marked.default_name.ends_with("-marked.csv"),
            "{}",
            marked.default_name
        );
    }

    /// Nothing marked, nothing to write: refused before the dialog, with the
    /// text the greyed entries hover with.
    #[test]
    fn a_marked_readings_export_needs_a_marker() {
        let (app, _) = recording_marked(&[]);
        assert!(matches!(
            app.prepare_export(ExportFormat::Csv(Rows::Marked)),
            Err(ExportError::NoMarkers)
        ));
        assert!(matches!(
            app.prepare_export(ExportFormat::Json(Rows::Marked)),
            Err(ExportError::NoMarkers)
        ));
    }

    /// A marked-readings file saves the markers, not the samples between
    /// them: starting over still asks about those, not about the markers.
    /// After a full export, it leaves what that one saved as it was.
    #[test]
    fn a_marked_readings_export_saves_the_markers_alone() {
        let (mut app, _) = recording_marked(&[1, 3]);
        let prepared = app
            .prepare_export(ExportFormat::Csv(Rows::Marked))
            .expect("marked readings");
        let outcome = export_outcome(
            Path::new("out-marked.csv"),
            Ok(()),
            (prepared.row_count, prepared.sample_count),
            prepared.mark,
        );
        deliver_outcome(&mut app, outcome);
        assert_eq!(app.capture.recording.unexported_count(), 4);
        assert_eq!(app.capture.recording.unsaved_marker_count(&app.markers), 0);

        let (mut app, _) = recording_marked(&[1]);
        let full = app
            .prepare_export(ExportFormat::Csv(Rows::All))
            .expect("samples");
        let outcome = export_outcome(
            Path::new("out.csv"),
            Ok(()),
            (full.row_count, full.sample_count),
            full.mark,
        );
        deliver_outcome(&mut app, outcome);
        assert_eq!(app.capture.recording.unexported_count(), 0);
        let marked = app
            .prepare_export(ExportFormat::Csv(Rows::Marked))
            .expect("marked readings");
        let outcome = export_outcome(
            Path::new("out-marked.csv"),
            Ok(()),
            (marked.row_count, marked.sample_count),
            marked.mark,
        );
        deliver_outcome(&mut app, outcome);
        assert_eq!(app.capture.recording.unexported_count(), 0);
    }

    /// With nothing recorded, the graph's marked readings export too, and
    /// nothing is marked saved: the history asks nothing before it drops.
    #[test]
    fn the_graphs_marked_readings_export_without_a_recording() {
        let mut app = test_app();
        let at = push_at(&mut app, Instant::now(), 0..3);
        app.markers
            .add(at[1], SystemTime::now(), "1.234 V".into())
            .expect("a new marker");
        let prepared = app
            .prepare_export(ExportFormat::Csv(Rows::Marked))
            .expect("the graph's marked reading");
        assert!(prepared.mark.is_none());
        assert_eq!(csv_rows(&app, &prepared).len(), 1);
    }

    /// A stopped recording is what Export… saves, not the readings the
    /// history took after it.
    #[test]
    fn a_stopped_recording_exports_only_itself() {
        let mut app = test_app();
        let t0 = Instant::now();
        push_at(&mut app, t0, 0..3);
        app.capture.recording.toggle(t0);
        push_at(&mut app, t0, 3..5);
        app.capture.recording.toggle(t0);
        push_at(&mut app, t0, 5..8);
        let prepared = app
            .prepare_export(ExportFormat::Csv(Rows::All))
            .expect("samples");
        assert_eq!(prepared.sample_count, 2);
    }

    /// The header and every row, as comma-separated cells.
    fn exported(app: &App) -> Vec<Vec<String>> {
        let bytes = render_csv(
            app.capture.recording.export_samples(),
            &[],
            Rows::All,
            "mock",
            app.csv_layout(),
        )
        .expect("rendering the fixture buffer");
        String::from_utf8(bytes)
            .expect("CSV is UTF-8")
            .lines()
            .skip(1) // the provenance comment
            .map(|l| l.split(',').map(str::to_string).collect())
            .collect()
    }

    /// The column layout is fixed for the whole file: a sample with fewer
    /// sub-values than the widest one has to pad, not shorten its row, or
    /// every later column is read under the wrong heading.
    #[test]
    fn rows_line_up_with_the_header_across_0_1_and_2_sub_values() {
        let app = app_holding(0, 0, &[0, 1, 2]);
        let rows = exported(&app);
        let header = &rows[0];
        assert_eq!(
            header[6..],
            [
                "aux1_label",
                "aux1_value",
                "aux1_unit",
                "aux2_label",
                "aux2_value",
                "aux2_unit"
            ],
            "the widest buffered sample sets the slot count"
        );
        for (i, row) in rows.iter().enumerate().skip(1) {
            assert_eq!(row.len(), header.len(), "row {i} does not fill the header");
        }
        assert_eq!(rows[1][6..], ["", "", "", "", "", ""], "no sub-values");
        assert_eq!(
            rows[2][6..],
            ["sub0", "0", "V", "", "", ""],
            "one sub-value"
        );
        assert_eq!(
            rows[3][6..],
            ["sub0", "0", "V", "sub1", "1", "V"],
            "two sub-values"
        );
    }

    /// A meter that can send four sub-values keeps all four columns even
    /// while it is sending fewer, so a file doesn't change shape with the
    /// mode the meter happened to be in.
    #[test]
    fn the_profile_holds_its_columns_open_past_the_widest_sample() {
        let app = app_holding(4, 0, &[0, 1, 2]);
        let rows = exported(&app);
        assert_eq!(rows[0].len(), 6 + 4 * 3);
        assert_eq!(
            rows[3][6..],
            ["sub0", "0", "V", "sub1", "1", "V", "", "", "", "", "", ""]
        );
    }

    /// Each format opens the dialog on a name and a filter of its own, so
    /// a user who keeps the default gets the file the menu promised.
    #[test]
    fn each_format_names_its_own_file() {
        let start = jiff::civil::date(2026, 9, 15)
            .at(14, 30, 5, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::system())
            .and_then(SystemTime::try_from)
            .expect("a date in range");
        assert_eq!(
            ExportFormat::Csv(Rows::All).default_name("UT61E+", Some("DC V"), start),
            "measurements-UT61E+-DC-V-2026-09-15_14-30-05.csv"
        );
        assert_eq!(ExportFormat::Csv(Rows::All).extension(), "csv");
        assert_eq!(
            ExportFormat::Json(Rows::All).default_name("UT61E+", Some("DC V"), start),
            "measurements-UT61E+-DC-V-2026-09-15_14-30-05.json"
        );
        assert_eq!(ExportFormat::Json(Rows::All).extension(), "json");
        assert_eq!(
            ExportFormat::Replay.default_name("UT61E+", Some("DC V"), start),
            "measurements-UT61E+-DC-V-2026-09-15_14-30-05.replay"
        );
        assert_eq!(ExportFormat::Replay.extension(), "replay");
        // A recording with no one mode keeps meter and time, nothing between.
        assert_eq!(
            ExportFormat::Csv(Rows::All).default_name("UT61E+", None, start),
            "measurements-UT61E+-2026-09-15_14-30-05.csv"
        );
    }

    /// The mode names the file only while the whole recording stayed in it —
    /// a buffer that crossed a function switch is no one mode's.
    #[test]
    fn the_mode_names_the_file_only_while_the_buffer_holds_one() {
        let app = app_holding(0, 0, &[0, 0, 0]);
        let mut samples: VecDeque<Sample> =
            app.capture.recording.export_samples().cloned().collect();
        assert_eq!(single_mode(samples.iter()), Some("DC V"));
        // Only the middle one: the run went back to DC V, and still left it.
        samples[1].measurement.mode = "AC V".into();
        assert_eq!(single_mode(samples.iter()), None);
    }

    /// A no-reading word between two readings of one mode is no switch.
    #[test]
    fn a_no_reading_leaves_the_mode_in_the_name() {
        let app = app_holding(0, 0, &[0, 0, 0]);
        let mut samples: VecDeque<Sample> =
            app.capture.recording.export_samples().cloned().collect();
        let idle = &mut samples[1].measurement;
        idle.mode = "Auto".into();
        idle.value = MeasuredValue::NoReading("Auto");
        assert_eq!(single_mode(samples.iter()), Some("DC V"));
    }

    /// Record works with nothing connected, and `disconnect()` puts the
    /// stability back to Verified — so a recording started before the meter
    /// answered exported a UT181A's readings as a verified protocol. Its
    /// first sample names the meter instead.
    #[test]
    fn a_recording_started_before_the_meter_answered_is_still_experimental() {
        use crate::app::connection::DmmMessage;
        use dmm_lib::protocol::Stability;

        // A named meter, so the Connected message below cannot reach the
        // detected-device save and write the real config file.
        let mut settings = Settings::default();
        settings.shared.device_family = "ut181a".to_string();
        let mut app = App::from_settings(settings, dmm_lib::Clock::real());

        app.toggle_recording();
        assert_eq!(
            app.capture.recording_layout.device, None,
            "nothing was connected to take a meter from"
        );

        // The meter answers, on a protocol no report has confirmed.
        app.deliver(DmmMessage::Connected(ConnectedMeter {
            name: Some("UT181A".to_string()),
            stability: Stability::Experimental,
            link: Some(dmm_lib::transport::Link::UsbCable),
            ..ConnectedMeter::test_fixture(Some("ut181a"))
        }));
        assert_eq!(
            app.capture.recording_layout.device, None,
            "named at its first sample, not at the hello"
        );
        app.deliver(DmmMessage::Measurement(measurement(0)));

        let ut181a = dmm_lib::protocol::registry::find_device("ut181a").expect("registry");
        let layout = &app.capture.recording_layout;
        assert_eq!(layout.device.as_deref(), Some(ut181a.display_name()));
        assert_eq!(layout.device_id, Some("ut181a"));
        assert_eq!(layout.link, Some(dmm_lib::transport::Link::UsbCable));
        assert!(layout.experimental);
        assert!(app.experimental(), "the recording ran against that meter");
        let json = String::from_utf8(
            render_json(
                app.capture.recording.export_samples(),
                &[],
                Rows::All,
                "UNI-T UT181A",
                app.experimental(),
                None,
            )
            .unwrap(),
        )
        .unwrap();
        let readings: Vec<&str> = json.lines().skip(1).collect();
        assert!(!readings.is_empty(), "got {json}");
        assert!(
            readings.iter().all(|l| l.contains("\"experimental\":true")),
            "got {json}"
        );

        // And it survives the cable coming out, which is why it is latched.
        app.disconnect();
        assert!(app.experimental(), "the samples are still that meter's");
    }

    /// Nothing buffered: no dialog, and a toast saying what to do instead.
    #[test]
    fn an_empty_buffer_prepares_no_export() {
        let mut app = test_app();
        let message = |app: &App| match app.prepare_export(ExportFormat::Csv(Rows::All)) {
            Ok(_) => panic!("an empty buffer has nothing to write"),
            Err(why) => why.text(&crate::l10n::english()),
        };
        assert_eq!(
            message(&app),
            "Nothing to export \u{2014} connect a meter first"
        );
        app.connection.state = crate::app::ConnectionState::Connected;
        assert_eq!(message(&app), "Nothing to export \u{2014} no readings yet");
        app.capture.recording.toggle(Instant::now());
        assert_eq!(
            message(&app),
            "Nothing to export \u{2014} the recording has no samples yet"
        );
    }

    /// With nothing recorded, Export… saves the history the buffer holds —
    /// and marks nothing, so a recording started while its dialog is open
    /// still asks before it is discarded.
    #[test]
    fn a_history_export_saves_the_buffer_and_marks_nothing() {
        let mut app = test_app();
        for _ in 0..3 {
            app.capture.recording.push(&measurement(0), 0);
        }
        let prepared = app
            .prepare_export(ExportFormat::Csv(Rows::All))
            .expect("the history");
        assert_eq!(prepared.sample_count, 3);
        assert_eq!(prepared.mark, None);
        assert_eq!(
            prepared
                .render(app.capture.recording.export_samples())
                .expect("rendering the history"),
            render_csv(
                app.capture.recording.export_samples(),
                &[],
                Rows::All,
                UNKNOWN_DEVICE,
                app.csv_layout()
            )
            .expect("rendering the history")
        );

        app.capture.recording.toggle(Instant::now());
        for _ in 0..3 {
            app.capture.recording.push(&measurement(0), 0);
        }
        let outcome = export_outcome(
            Path::new("out.csv"),
            Ok(()),
            (prepared.row_count, prepared.sample_count),
            prepared.mark,
        );
        deliver_outcome(&mut app, outcome);
        assert_eq!(app.capture.recording.unexported_count(), 3);
        assert_eq!(
            app.toasts.latest().map(|t| t.message.as_str()),
            Some("Exported 3 samples to out.csv"),
            "the user still hears the file was written"
        );
    }

    /// The prepared file is the buffer as the renderer writes it, named after
    /// its first sample.
    #[test]
    fn a_prepared_export_renders_the_buffer() {
        let app = app_holding(0, 0, &[0, 0, 0]);
        let prepared = app
            .prepare_export(ExportFormat::Csv(Rows::All))
            .expect("three samples to write");
        assert_eq!(prepared.sample_count, 3);
        assert_eq!(
            prepared.mark,
            Some(SavedMark {
                epoch: app.capture.recording.epoch(),
                markers: Recording::marker_keys(&app.capture.recording.marked(app.markers.iter())),
                samples: true,
            })
        );
        // Nothing named a meter, so the file says so.
        assert!(
            prepared
                .default_name
                .starts_with("measurements-unknown-DC-V-"),
            "{}",
            prepared.default_name
        );
        assert!(prepared.default_name.ends_with(".csv"));
        let rendered = render_csv(
            app.capture.recording.export_samples(),
            &[],
            Rows::All,
            UNKNOWN_DEVICE,
            app.csv_layout(),
        )
        .expect("rendering the fixture buffer");
        assert_eq!(
            prepared.render(app.capture.recording.export_samples()),
            Ok(rendered)
        );
    }

    /// A re-export writes the query its recording was taken under, from the
    /// file's own `# query:` line; a live recording writes today's poll.
    #[test]
    fn a_replay_export_keeps_the_recording_query() {
        let header = |query: Option<&str>| {
            let mut app = app_holding(0, 0, &[0, 0]);
            app.capture.recording_layout.device_id = Some("opendm40");
            app.capture.recording_layout.query = query.map(str::to_string);
            let prepared = app.prepare_export(ExportFormat::Replay).expect("frames");
            let text = String::from_utf8(
                prepared
                    .render(app.capture.recording.export_samples())
                    .expect("a replay"),
            )
            .expect("text");
            text.lines()
                .find(|l| l.starts_with("# query:"))
                .map(str::to_string)
                .expect("a query line")
        };
        assert_eq!(header(Some("READ?;CONF?")), "# query: READ?;CONF?");
        let live = header(None);
        assert!(live.contains("POW:VOLT:RANG?"), "{live}");
    }

    /// A replay file saves the markers as CSV and JSON do, and writes them.
    #[test]
    fn a_replay_export_keeps_the_markers() {
        let mut app = app_holding(0, 0, &[0, 0]);
        app.capture.recording_layout.device_id = Some("ut61eplus");
        app.last_measurement = app
            .capture
            .recording
            .export_samples()
            .last()
            .map(|s| s.measurement.clone());
        app.add_marker(false);
        let prepared = app.prepare_export(ExportFormat::Replay).expect("frames");
        assert_eq!(
            prepared.mark.clone().map(|m| m.markers),
            Some(Recording::marker_keys(
                &app.capture.recording.marked(app.markers.iter())
            ))
        );
        let text = String::from_utf8(
            prepared
                .render(app.capture.recording.export_samples())
                .expect("a replay"),
        )
        .expect("text");
        let replay = dmm_lib::replay::Replay::parse(&text).expect("a replay file");
        assert_eq!(replay.markers.len(), 1);
        assert_eq!(replay.markers[0].number, 1);
    }

    /// Hand `outcome` to the app the way the writer thread does.
    fn deliver_outcome(app: &mut App, outcome: ExportOutcome) {
        let (tx, writer) = Task::by_hand();
        tx.send(Ok(outcome)).expect("the channel is open");
        app.export = Some(PendingExport::Writing(writer));
        app.poll_export(&crate::app::styled_context());
    }

    /// Take the click as Export… does, with a save dialog answered through
    /// the sender handed back.
    fn begin(
        app: &mut App,
        format: ExportFormat,
    ) -> Result<std::sync::mpsc::Sender<Result<Option<PathBuf>, String>>, ExportError> {
        let (tx, dialog) = Task::by_hand();
        app.begin_export(format, |_| dialog).map(|()| tx)
    }

    /// The request of the export waiting on its dialog, taken out of the
    /// app as `poll_export` does when a path comes back.
    fn take_request(app: &mut App) -> ExportRequest {
        match app.export.take() {
            Some(PendingExport::Choosing { request, .. }) => *request,
            _ => panic!("no export waiting on its dialog"),
        }
    }

    /// A global key exports with the window minimized, when `logic` runs and
    /// `ui` does not: the file is written there and then, not once the
    /// window is back. Nor is the answer left for a later pass when it comes
    /// right after the last frame drawn: there may be none.
    #[test]
    fn an_export_is_written_while_the_window_is_hidden() {
        let ctx = crate::app::styled_context();
        let mut app = app_holding(0, 0, &[0, 0]);
        let dir = tempfile::tempdir().expect("a folder");
        let path = dir.path().join("hidden.csv");
        let dialog = begin(&mut app, ExportFormat::Csv(Rows::All)).expect("two samples");
        dialog.send(Ok(Some(path.clone()))).expect("the dialog");

        app.ui_ran = true;
        app.logic_pass(&ctx);
        assert!(matches!(app.export, Some(PendingExport::Writing(_))));
        assert!(!app.capture.recording.is_pinned());
        let deadline = Instant::now() + std::time::Duration::from_secs(10);
        while app.export.is_some() && Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(1));
            app.logic_pass(&ctx);
        }
        assert!(app.export.is_none(), "the write was never picked up");
        assert!(path.exists());
    }

    /// The file holds the samples and markers of the click, whatever the
    /// buffer went through while the dialog was open.
    #[test]
    fn an_export_writes_the_samples_at_the_click() {
        let mut app = app_holding(0, 0, &[0, 0, 0]);
        let expected = render_csv(
            app.capture.recording.export_samples(),
            &[],
            Rows::All,
            UNKNOWN_DEVICE,
            app.csv_layout(),
        )
        .expect("rendering the fixture buffer");
        begin(&mut app, ExportFormat::Csv(Rows::All)).expect("three samples");
        assert!(app.capture.recording.is_pinned());

        let t0 = Instant::now();
        push_at(&mut app, t0, 10..12);
        app.last_measurement = app
            .capture
            .recording
            .export_samples()
            .last()
            .map(|s| s.measurement.clone());
        app.add_marker(false);
        app.capture.recording.toggle(Instant::now()); // stop
        app.capture.recording.discard();

        let request = take_request(&mut app);
        assert_eq!(app.render_pinned(&request), Ok(expected));
        assert!(!app.capture.recording.is_pinned());
        assert_ne!(
            request.mark.map(|m| m.epoch),
            Some(app.capture.recording.epoch()),
            "the discarded recording's export marks nothing"
        );

        // A marker placed before the click keeps the note it had then.
        let mut app = app_holding(0, 0, &[0, 0]);
        app.last_measurement = app
            .capture
            .recording
            .export_samples()
            .last()
            .map(|s| s.measurement.clone());
        app.add_marker(false);
        let marked = app.capture.recording.marked(app.markers.iter());
        let first = app
            .capture
            .recording
            .export_samples()
            .next()
            .expect("a sample");
        let view = serde_json::to_string(&app.graph.view_state(first.measurement.timestamp)).ok();
        let expected = render_json(
            app.capture.recording.export_samples(),
            &marked,
            Rows::All,
            UNKNOWN_DEVICE,
            app.experimental(),
            view.as_deref(),
        )
        .expect("rendering the fixture buffer");
        begin(&mut app, ExportFormat::Json(Rows::All)).expect("two samples");
        for m in app.markers.iter_mut() {
            m.note = "written after the click".into();
        }
        let request = take_request(&mut app);
        let bytes = app.render_pinned(&request).expect("the pinned samples");
        assert_eq!(bytes, expected);
        assert!(
            !String::from_utf8(bytes)
                .unwrap()
                .contains("after the click")
        );
    }

    /// A second Export… while one waits on its dialog is refused, and the
    /// first keeps its samples.
    #[test]
    fn a_second_export_waits_for_the_first() {
        let mut app = app_holding(0, 0, &[0, 0]);
        begin(&mut app, ExportFormat::Csv(Rows::All)).expect("two samples");
        assert_eq!(
            begin(&mut app, ExportFormat::Json(Rows::All)).map(|_| ()),
            Err(ExportError::InProgress)
        );
        assert!(matches!(app.export, Some(PendingExport::Choosing { .. })));
        assert!(app.capture.recording.is_pinned());
    }

    /// A dialog dismissed, panicked or gone lets the samples go, so the
    /// next Export… opens one.
    #[test]
    fn a_dismissed_or_failed_dialog_releases_the_pin() {
        let mut app = app_holding(0, 0, &[0, 0]);
        let ctx = crate::app::styled_context();

        let tx = begin(&mut app, ExportFormat::Csv(Rows::All)).expect("two samples");
        tx.send(Ok(None)).expect("the app listens");
        app.poll_export(&ctx);
        assert!(!app.capture.recording.is_pinned());
        assert!(app.export.is_none());
        assert!(app.toasts.is_empty(), "a cancel needs no toast");
        assert!(
            app.settings.last_folder.is_none(),
            "a cancel picks no folder"
        );

        let tx = begin(&mut app, ExportFormat::Csv(Rows::All)).expect("two samples");
        tx.send(Err("boom".into())).expect("the app listens");
        app.poll_export(&ctx);
        assert!(!app.capture.recording.is_pinned());
        assert_eq!(
            app.toasts.take_latest().map(|t| {
                let is_error = t.is_error();
                (t.message, is_error)
            }),
            Some(("Export failed: boom".to_string(), true))
        );

        let tx = begin(&mut app, ExportFormat::Csv(Rows::All)).expect("two samples");
        drop(tx);
        app.poll_export(&ctx);
        assert!(!app.capture.recording.is_pinned());
        assert!(app.export.is_none());
        assert!(app.toasts.latest().is_some_and(|t| t.is_error()));
    }

    /// A writer gone without an answer ends the export with an error, so
    /// the next Export… is not refused as one still in progress.
    #[test]
    fn a_writer_gone_without_an_answer_ends_the_export() {
        let mut app = app_holding(0, 0, &[0, 0]);
        let (tx, writer) = Task::<ExportOutcome>::by_hand();
        drop(tx);
        app.export = Some(PendingExport::Writing(writer));
        app.poll_export(&crate::app::styled_context());
        assert!(app.export.is_none());
        assert!(app.toasts.take_latest().is_some_and(|t| t.is_error()));
        assert!(begin(&mut app, ExportFormat::Csv(Rows::All)).is_ok());
    }

    /// A replay file's `# model:` is the name the meter gave, as `dmm-cli`
    /// writes it, and no line when it gave none; an imported replay keeps
    /// its line when exported again.
    #[test]
    fn a_replay_file_names_the_meter_as_it_named_itself() {
        use crate::app::connection::DmmMessage;
        let replay_of = |name: Option<&str>| {
            let mut settings = Settings::default();
            settings.shared.device_family = "ut61eplus".to_string();
            let mut app = App::from_settings(settings, dmm_lib::Clock::real());
            app.deliver(DmmMessage::Connected(ConnectedMeter {
                name: name.map(str::to_string),
                ..ConnectedMeter::test_fixture(Some("ut61eplus"))
            }));
            app.deliver(DmmMessage::Measurement(measurement(0)));
            let prepared = app.prepare_export(ExportFormat::Replay).expect("frames");
            String::from_utf8(
                prepared
                    .render(app.capture.recording.export_samples())
                    .expect("a replay"),
            )
            .expect("text")
        };
        let named = replay_of(Some("UT61E+"));
        let model = |text: &str| {
            dmm_lib::replay::Replay::parse(text)
                .expect("a replay")
                .model
        };
        assert_eq!(model(&named).as_deref(), Some("UT61E+"));
        assert_eq!(model(&replay_of(None)), None);

        let path = super::super::import::tests_support::file("model.replay", &named);
        let mut app = crate::app::test_support::test_app();
        super::super::import::tests_support::import(&mut app, path.clone());
        let again = app.prepare_export(ExportFormat::Replay).expect("frames");
        let text = String::from_utf8(
            again
                .render(app.capture.recording.export_samples())
                .expect("a replay"),
        )
        .expect("text");
        assert_eq!(model(&text).as_deref(), Some("UT61E+"));
        let _ = std::fs::remove_file(path);
    }

    /// A replay of samples with no meter frame is refused at the click, not
    /// after the user picked a path.
    #[test]
    fn a_replay_of_frameless_samples_is_refused_at_the_click() {
        let mut app = app_holding(0, 0, &[0]);
        app.capture.recording_layout.device_id = Some("ut61eplus");
        let mut frameless = measurement(0);
        frameless.raw_payload.clear();
        app.capture.recording.push(&frameless, 0);
        assert_eq!(
            app.prepare_export(ExportFormat::Replay).map(|_| ()),
            Err(ExportError::NoWireFormat)
        );
        assert!(begin(&mut app, ExportFormat::Replay).is_err());
        assert!(!app.capture.recording.is_pinned());
    }

    /// A path from the dialog is written off the window's thread: the file
    /// holds the samples, which then count as saved, and its folder is where
    /// the next dialog opens.
    #[test]
    fn a_path_from_the_dialog_is_written_and_its_samples_saved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bench.csv");
        let mut app = app_holding(0, 0, &[0, 0, 0]);
        let expected = render_csv(
            app.capture.recording.export_samples(),
            &[],
            Rows::All,
            UNKNOWN_DEVICE,
            app.csv_layout(),
        )
        .expect("rendering the fixture buffer");
        let tx = begin(&mut app, ExportFormat::Csv(Rows::All)).expect("three samples");
        tx.send(Ok(Some(path.clone()))).unwrap();
        let ctx = crate::app::styled_context();
        app.poll_export(&ctx);
        assert!(matches!(app.export, Some(PendingExport::Writing(_))));
        assert!(!app.capture.recording.is_pinned());
        for _ in 0..10_000 {
            if app.export.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
            app.poll_export(&ctx);
        }
        assert!(app.export.is_none(), "the write never ended");

        assert_eq!(std::fs::read(&path).unwrap(), expected);
        assert_eq!(app.capture.recording.unexported_count(), 0);
        assert_eq!(app.settings.last_folder.as_deref(), Some(dir.path()));
        assert_eq!(
            app.toasts
                .latest()
                .map(|t| (t.message.as_str(), t.is_error())),
            Some(("Exported 3 samples to bench.csv", false))
        );
    }

    /// Each refusal and failure says what it is about.
    #[test]
    fn every_export_error_says_what_went_wrong() {
        let l = crate::l10n::english();
        for (error, text) in [
            (
                ExportError::NothingRecorded,
                "Nothing to export — the recording has no samples yet",
            ),
            (
                ExportError::NotConnected,
                "Nothing to export — connect a meter first",
            ),
            (
                ExportError::NoReadings,
                "Nothing to export — no readings yet",
            ),
            (
                ExportError::NoWireFormat,
                "The mock has no wire format to export; connect a real meter",
            ),
            (
                ExportError::InProgress,
                "An export is already in progress — finish it first",
            ),
            (
                ExportError::Failed(Failure::Said("disk full".to_string())),
                "Export failed: disk full",
            ),
            (
                ExportError::Failed(Failure::SamplesChanged),
                "Export failed: the samples changed while the save dialog was open",
            ),
        ] {
            assert_eq!(error.text(&l), text);
        }
    }

    /// A written file marks what it holds, so Record doesn't ask about it.
    #[test]
    fn a_finished_export_marks_its_samples_saved() {
        let mut app = app_holding(0, 0, &[0, 0, 0]);
        let prepared = app
            .prepare_export(ExportFormat::Csv(Rows::All))
            .expect("samples");
        let outcome = export_outcome(
            Path::new("out.csv"),
            Ok(()),
            (prepared.row_count, prepared.sample_count),
            prepared.mark,
        );
        deliver_outcome(&mut app, outcome);
        assert_eq!(app.capture.recording.unexported_count(), 0);
        assert_eq!(
            app.toasts
                .latest()
                .map(|t| (t.message.as_str(), t.is_error())),
            Some(("Exported 3 samples to out.csv", false))
        );
    }

    /// The save dialog leaves the window live, so a new recording can start
    /// before the file is written. That file holds the old samples: the new
    /// ones must still count as unexported, or Record discards them unasked.
    #[test]
    fn a_finished_export_does_not_mark_a_recording_started_after_it() {
        let mut app = app_holding(0, 0, &[0, 0, 0]);
        let prepared = app
            .prepare_export(ExportFormat::Csv(Rows::All))
            .expect("samples");
        app.capture.recording.toggle(Instant::now()); // stop
        app.capture.recording.toggle(Instant::now()); // a new recording
        app.capture.recording.push(&measurement(0), 0);
        let outcome = export_outcome(
            Path::new("out.csv"),
            Ok(()),
            (prepared.row_count, prepared.sample_count),
            prepared.mark,
        );
        deliver_outcome(&mut app, outcome);
        assert_eq!(app.capture.recording.unexported_count(), 1);
    }

    /// A failed write marks nothing and says why.
    #[test]
    fn a_failed_export_marks_nothing() {
        let mut app = app_holding(0, 0, &[0, 0]);
        let prepared = app
            .prepare_export(ExportFormat::Csv(Rows::All))
            .expect("samples");
        let outcome = export_outcome(
            Path::new("out.csv"),
            Err(std::io::Error::other("disk full")),
            (prepared.row_count, prepared.sample_count),
            prepared.mark,
        );
        deliver_outcome(&mut app, outcome);
        assert_eq!(app.capture.recording.unexported_count(), 2);
        assert_eq!(
            app.toasts
                .latest()
                .map(|t| (t.message.as_str(), t.is_error())),
            Some(("Export failed: disk full", true))
        );
    }

    /// A transform's appended sub-value gets the trailing group, and comes
    /// off the floor the buffered samples set rather than widening the
    /// meter's own group as well.
    #[test]
    fn an_appended_sub_value_takes_the_trailing_group_not_a_second_one() {
        let app = app_holding(0, 1, &[0, 1, 2]);
        let rows = exported(&app);
        assert_eq!(
            rows[0].len(),
            6 + 2 * 3,
            "one group for the meter, one for the appended value"
        );
        // The two-sub-value sample carries one of its own plus the appended
        // one, which is pinned to the trailing group.
        assert_eq!(rows[3][6..], ["sub0", "0", "V", "sub1", "1", "V"]);
        // The one-sub-value sample's is the appended one, so the meter's
        // group stays empty rather than claiming it.
        assert_eq!(rows[2][6..], ["", "", "", "sub0", "0", "V"]);
    }

    /// An imported CSV written with a scale on part-way exports again with
    /// its columns where they were: `Raw` stays in the trailing group, on
    /// the AC row beside Frequency and Period as on the DC row alone.
    #[test]
    fn an_imported_csv_exports_with_raw_in_its_own_column() {
        const CSV: &str = "\
# device: UT181A
timestamp,mode,value,unit,range,flags,aux1_label,aux1_value,aux1_unit,aux2_label,aux2_value,aux2_unit,aux3_label,aux3_value,aux3_unit
2026-09-02T10:00:00+00:00,DC V,1.6109,V,2.2V,AUTO,,,,,,,,,
2026-09-02T10:00:00.100+00:00,AC V,0.5137,A,2.2V,AUTO,Frequency,50.01,Hz,Period,20.00,ms,Raw,51.37,mV
2026-09-02T10:00:00.200+00:00,DC V,0.1611,A,2.2V,AUTO,,,,,,,Raw,16.11,mV
";
        use crate::app::import::tests_support::{file, import};
        let path = file("export-scaled.csv", CSV);
        let mut app = test_app();
        import(&mut app, path.clone());
        let _ = std::fs::remove_file(path);
        // Every cell but the timestamp, which is written in local time.
        let past_timestamp = |row: &[String]| row[1..].to_vec();
        let original: Vec<Vec<String>> = CSV
            .lines()
            .skip(1)
            .map(|l| l.split(',').map(str::to_string).collect())
            .collect();
        let rows = exported(&app);
        assert_eq!(rows.len(), original.len());
        assert_eq!(rows[0], original[0], "the header");
        for (row, want) in rows.iter().zip(&original).skip(1) {
            assert_eq!(past_timestamp(row), past_timestamp(want));
        }
    }

    /// One sample is counted as one.
    #[test]
    fn a_one_sample_export_says_sample() {
        let mut app = app_holding(0, 0, &[0]);
        let prepared = app
            .prepare_export(ExportFormat::Csv(Rows::All))
            .expect("samples");
        let outcome = export_outcome(
            Path::new("out.csv"),
            Ok(()),
            (prepared.row_count, prepared.sample_count),
            prepared.mark,
        );
        deliver_outcome(&mut app, outcome);
        assert_eq!(
            app.toasts.latest().map(|t| t.message.as_str()),
            Some("Exported 1 sample to out.csv")
        );
    }
}
