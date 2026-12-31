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
mod tests;
