//! The sample buffer's UI: the Record / Export / Discard row, the recording's
//! sample log or the line saying Export… saves the graph's samples, the prompt
//! shown before a new capture or a Discard would lose unexported samples, and
//! the drag-resizable split between the graph and the recording panel.

use crate::app::shortcuts::{Keymap, Shortcut};
use dmm_shared::export::Rows;
use dmm_shared::l10n::Localizer;
use dmm_shared::{tr, tr_keys};
use eframe::egui::{self, FocusDirection, Key, Modifiers, Ui};
use log::info;
use std::time::Instant;

use super::capture::CaptureLayout;
use super::controls::remote::joined;
use super::export::{ExportError, ExportFormat};
use super::layout::resized;
use super::recording_log::log_least_height;
use super::toast::{Toast, ToastSlot};
use super::{App, ConnectionState, Sizing};
use crate::divider::{Divider, Moves};
use crate::graph::{Among, Direction, Feed, MenuAction, NoFurther};
use crate::layout::{Cx, LINE_ACROSS, Node, Text, button, column, custom, said, size_of, wrap};
use crate::recording::{BufferRole, Recording};
use crate::settings::{GraphLines, MIN_RECORDING_HEIGHT};

/// The arrow segment of the Export… split button (U+23F7, in egui's icon
/// font like the `⏵` its submenus use).
const EXPORT_MENU_ARROW: &str = "\u{23F7}";

/// The Export… segments' hover text, label first, then arrow: what they save
/// for the buffer's role.
fn export_tooltips(
    keymap: &Keymap,
    l10n: &Localizer,
    ctx: &egui::Context,
    role: BufferRole,
) -> (String, String) {
    let keys = keymap.keys(Shortcut::Export(ExportFormat::Csv(Rows::All)), ctx, l10n);
    let buffer = match role {
        BufferRole::Recording => "recording",
        BufferRole::History => "graph",
    };
    (
        tr_keys!(l10n, "export-button.hover", keys = &keys, buffer = buffer).into_owned(),
        tr!(l10n, "export-menu.hover", buffer = buffer).into_owned(),
    )
}

/// What the panel says under an imported session's buttons.
fn imported_hint(l10n: &Localizer, from: &super::import::ImportedFrom) -> String {
    let file = super::import::file_name(&from.path);
    tr!(l10n, "import-hint", count = from.readings, file = file).into_owned()
}

/// The line under the Record / Export row while nothing is recorded: what
/// Export saves, and what Record is for — the graph's samples go with its
/// restarts, a recording does not.
fn history_hint(l10n: &Localizer, samples: usize) -> String {
    tr!(l10n, "recording-history-hint", count = samples).into_owned()
}

/// The prompt's heading and text before `action` loses `samples` and
/// `markers` no file holds — for Discard, only those on readings that have
/// left the graph: Export… still saves the rest, as the graph's.
fn discard_prompt(
    l10n: &Localizer,
    action: DiscardFor,
    samples: usize,
    markers: usize,
) -> (String, String) {
    let lost = match (samples, markers) {
        (0, _) => "markers",
        (_, 0) => "samples",
        _ => "both",
    };
    let text = match action {
        DiscardFor::Record => tr!(
            l10n,
            "export-unsaved-record",
            lost = lost,
            samples = samples,
            markers = markers
        ),
        DiscardFor::Import => tr!(
            l10n,
            "export-unsaved-import",
            lost = lost,
            samples = samples,
            markers = markers
        ),
        DiscardFor::Connect => tr!(
            l10n,
            "export-unsaved-connect",
            lost = lost,
            samples = samples,
            markers = markers
        ),
        DiscardFor::Discard => tr!(
            l10n,
            "export-unsaved-discard",
            lost = lost,
            samples = samples,
            markers = markers
        ),
        DiscardFor::Quit => tr!(
            l10n,
            "export-unsaved-quit",
            lost = lost,
            samples = samples,
            markers = markers
        ),
    };
    let heading = if samples == 0 {
        tr!(l10n, "export-unsaved-heading-markers")
    } else {
        tr!(l10n, "export-unsaved-heading-samples")
    };
    (heading.into_owned(), text.into_owned())
}

/// What the discard prompt is asking to go ahead with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiscardFor {
    /// Record was pressed: a new recording replaces this one.
    Record,
    /// Discard was pressed: the buffer goes back to following the graph.
    Discard,
    /// A file was picked to import: it replaces the session.
    Import,
    /// Connect was pressed in an imported session: a meter's session
    /// replaces it.
    Connect,
    /// The window was asked to close: its ×, `Ctrl+Q` or `Ctrl+W`.
    Quit,
}

/// The recording panel's own state: the discard prompt that guards an
/// unexported capture. How tall the user dragged it is kept in the settings.
#[derive(Default)]
pub(super) struct RecordingPanel {
    /// Record or Discard was pressed while the recording held unexported
    /// samples; waiting for the user to confirm losing them.
    pending_discard: Option<DiscardFor>,
    /// The file an import asked about is waiting to replace the session.
    pending_import: Option<std::path::PathBuf>,
    confirm_discard_focus_pending: bool,
    /// The user chose to quit at the prompt: the close it sends goes
    /// through on the next pass, and nothing after.
    quitting: bool,
    /// The Export… menu opened this frame; its first entry still has to be
    /// given the focus — see `show_export_menu`.
    export_menu_focus_pending: bool,
    /// How high the panel could be made beside the graph when it was last
    /// drawn, for the line between them.
    pub(super) most_height: f32,
}

/// The digits the meter showed for its reading taken at `at`, of the
/// sub-value `label` or of the main reading on `None`, as Export… writes
/// them, followed by the unit the meter showed them in; `None` once
/// `recording` no longer holds the reading. What the graph's menu offers to
/// copy: the trace may have been re-expressed in another prefix since
/// (950.0 Ω on a kΩ axis), so the digits alone would not say which.
fn reading_digits(recording: &Recording, at: Instant, label: Option<&str>) -> Option<String> {
    let m = &recording.sample_at(at)?.measurement;
    let (digits, unit) = match label {
        None => (m.value_export_str(), &*m.unit),
        Some(label) => {
            let aux = m.aux_values.iter().find(|a| a.label == label)?;
            (aux.value_export_str(), aux.unit_or(&m.unit))
        }
    };
    let digits = digits.trim();
    if digits.is_empty() {
        // Nothing to name a unit for: the caller falls back to the trace.
        return None;
    }
    Some(if unit.is_empty() {
        digits.to_string()
    } else {
        format!("{digits} {unit}")
    })
}

impl App {
    /// Whether no discard prompt is waiting on the user.
    pub(super) fn recording_panel_idle(&self) -> bool {
        self.recording_panel.pending_discard.is_none()
    }

    /// Start or stop recording.
    ///
    /// Starting replaces a kept recording, so if it holds samples that were
    /// never exported this asks first — a second Record press (or a mistyped
    /// Ctrl+R) used to destroy an unexported capture with no prompt, no
    /// toast, and nothing in the log.
    pub(super) fn toggle_recording(&mut self) {
        if !self.capture.recording.is_active() && self.discard_losses(DiscardFor::Record) != (0, 0)
        {
            self.ask_before_discarding(DiscardFor::Record);
            return;
        }
        self.apply_recording_toggle();
    }

    /// Drop a stopped recording, asking first if it holds samples that were
    /// never exported.
    fn discard_recording(&mut self) {
        if self.discard_losses(DiscardFor::Discard) != (0, 0) {
            self.ask_before_discarding(DiscardFor::Discard);
            return;
        }
        self.apply_discard();
    }

    /// Ask before an import of `path` replaces a session holding samples or
    /// markers no file does; `true` when it asked, and the import waits.
    pub(super) fn ask_before_importing(&mut self, path: std::path::PathBuf) -> bool {
        if self.discard_losses(DiscardFor::Import) == (0, 0) {
            return false;
        }
        self.recording_panel.pending_import = Some(path);
        self.ask_before_discarding(DiscardFor::Import);
        true
    }

    /// Connect, or `Ctrl+O`: an imported session gives way to a meter, so
    /// markers or notes added to it since the import are asked about first,
    /// as Record and Import ask.
    pub(super) fn request_connect(&mut self, ctx: &egui::Context) {
        if self.source.is_import() && self.discard_losses(DiscardFor::Connect) != (0, 0) {
            self.ask_before_discarding(DiscardFor::Connect);
            return;
        }
        self.connect(ctx);
    }

    /// The samples and markers no file holds that `action` would lose.
    fn discard_losses(&self, action: DiscardFor) -> (usize, usize) {
        match action {
            DiscardFor::Record | DiscardFor::Import | DiscardFor::Connect | DiscardFor::Quit => (
                self.capture.recording.unexported_count(),
                self.capture.recording.unsaved_marker_count(&self.markers),
            ),
            DiscardFor::Discard => self.capture.recording.lost_on_discard(&self.markers),
        }
    }

    fn ask_before_discarding(&mut self, action: DiscardFor) {
        self.recording_panel.pending_discard = Some(action);
        self.recording_panel.confirm_discard_focus_pending = true;
    }

    /// Go ahead with what the prompt was asked about.
    fn apply_pending_discard(&mut self, action: DiscardFor, ctx: &egui::Context) {
        self.recording_panel.pending_discard = None;
        match action {
            DiscardFor::Connect => self.connect(ctx),
            DiscardFor::Record => self.apply_recording_toggle(),
            DiscardFor::Discard => self.apply_discard(),
            DiscardFor::Import => {
                if let Some(path) = self.recording_panel.pending_import.take() {
                    self.import_file(ctx, path);
                }
            }
            DiscardFor::Quit => {
                self.recording_panel.quitting = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    /// Hold a window close, from its × or a shortcut, while a recording
    /// holds samples or markers no file does, and ask first. Called from
    /// `App::logic`, which also runs while the window is minimized or
    /// covered, so a close from the taskbar is held too; the window comes
    /// forward to show the prompt. A close asked again while a prompt is up
    /// is held and leaves that prompt as it is: a second click on the × must
    /// not lose anything, and a system logging out says itself that the app
    /// is in the way. macOS's Cmd+Q never asks: it quits outside the app.
    pub(super) fn hold_close(&mut self, ctx: &egui::Context) {
        // The close "Discard and quit" sends arrives on the next pass; one
        // that never does arms nothing for a later close.
        let quitting = std::mem::take(&mut self.recording_panel.quitting);
        if !ctx.input(|i| i.viewport().close_requested())
            || quitting
            || self.discard_losses(DiscardFor::Quit) == (0, 0)
        {
            return;
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        if self.recording_panel.pending_discard.is_none() {
            self.ask_before_discarding(DiscardFor::Quit);
        }
    }

    fn apply_discard(&mut self) {
        let count = self.capture.recording.recording_samples().len();
        self.capture.recording.discard();
        info!("discarded a recording of {count} samples");
        let left = self.capture.recording.history_samples().len();
        let message = if left == 0 {
            tr!(self.l10n, "recording-discarded")
        } else {
            tr!(self.l10n, "recording-discarded-graph-keeps", count = left)
        };
        self.toasts.push(Toast::info(message.into_owned()));
    }

    /// Flip the recording state. A new recording names no meter until its
    /// first sample, which latches the one it came from
    /// ([`CaptureLayout`]): Record works before any meter answers, and the
    /// file has to name the meter its samples are of, not whatever is picked
    /// at export time.
    pub(super) fn apply_recording_toggle(&mut self) {
        self.capture.recording.toggle(self.clock.now());
        if self.capture.recording.is_active() {
            self.capture.recording_layout = CaptureLayout::default();
        }
    }

    /// Confirmation shown when starting a recording, or discarding one,
    /// would lose samples that have not been exported.
    pub(super) fn show_discard_confirmation(&mut self, ctx: &egui::Context) {
        let Some(action) = self.recording_panel.pending_discard else {
            return;
        };
        let (unexported, markers) = self.discard_losses(action);
        if unexported == 0 && markers == 0 {
            // An export completed while the prompt was up — nothing left to
            // warn about. A quit goes on only at the user's word.
            if action == DiscardFor::Quit {
                self.recording_panel.pending_discard = None;
            } else {
                self.apply_pending_discard(action, ctx);
            }
            return;
        }

        let focus_pending = std::mem::take(&mut self.recording_panel.confirm_discard_focus_pending);
        let mut discard = false;
        let mut cancel = false;
        // egui::Modal rather than Window: it sets the modal layer, which traps
        // keyboard focus inside the dialog.
        let modal = egui::Modal::new(egui::Id::unique("confirm_discard_modal")).show(ctx, |ui| {
            ui.set_max_width(380.0);
            let (heading, text) = discard_prompt(&self.l10n, action, unexported, markers);
            ui.heading(heading);
            ui.add_space(4.0);
            ui.label(text);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                // Cancel takes focus: Enter and Space then default to the
                // non-destructive choice.
                let cancel_btn = ui.button(tr!(self.l10n, "export-unsaved-cancel"));
                if focus_pending {
                    cancel_btn.request_focus();
                }
                if cancel_btn.clicked() {
                    cancel = true;
                }
                let confirm = match action {
                    DiscardFor::Record => tr!(self.l10n, "export-unsaved-record-confirm"),
                    DiscardFor::Discard => tr!(self.l10n, "export-unsaved-discard-confirm"),
                    DiscardFor::Import => tr!(self.l10n, "export-unsaved-import-confirm"),
                    DiscardFor::Connect => tr!(self.l10n, "export-unsaved-connect-confirm"),
                    DiscardFor::Quit => tr!(self.l10n, "export-unsaved-quit-confirm"),
                };
                if ui.button(confirm).clicked() {
                    discard = true;
                }
            });
        });

        if discard {
            self.apply_pending_discard(action, ctx);
        } else if cancel || modal.should_close() {
            self.recording_panel.pending_discard = None;
            self.recording_panel.pending_import = None;
        }
    }

    /// The buttons, what Export… saves, and the log, which takes the rest.
    fn recording(&self, ui: &Ui) -> Node {
        let cx = &self.cx(ui);
        let log = self.has_log().then(|| {
            let log = custom("recording log", egui::Vec2::ZERO, |app, at| {
                app.show_log(at.ui);
            });
            // Never without a height: a note in a log that isn't drawn would
            // lose the focus.
            Node::from(log).grow(1.0).least(1.0)
        });
        column![
            self.recording_bar(cx),
            self.recording_hint().map(|hint| cx.note(hint).folds()),
            self.log_cut(ui).map(|cut| cx.note(cut).folds()),
            log,
        ]
        .gap(cx.line_gap())
    }

    /// What Export… saves while nothing is recorded, or where the session was
    /// imported from.
    fn recording_hint(&self) -> Option<String> {
        if let Some(from) = &self.source.imported {
            return Some(imported_hint(&self.l10n, from));
        }
        let recording = &self.capture.recording;
        let history = recording.history_samples().len();
        (recording.role() == BufferRole::History && history > 0)
            .then(|| history_hint(&self.l10n, history))
    }

    fn recording_bar(&self, cx: &Cx) -> Node {
        let keys = |shortcut| self.keymap.keys(shortcut, cx.ui.ctx(), cx.l10n);
        let recording = &self.capture.recording;
        // An import under way counts: its recording is filling.
        let imported = self.source.is_import();
        let record = || {
            let said = if recording.is_active() {
                said!(cx, "recording-stop")
            } else {
                said!(cx, "recording-record")
            };
            cx.button(said.keys(&keys(Shortcut::ToggleRecording)))
                .named("record")
                .does(Self::toggle_recording)
        };
        let kept = recording.role() == BufferRole::Recording
            && !recording.is_active()
            && recording.recording_samples().len() > 0;
        let discard = || {
            cx.button(said!(cx, "recording-discard"))
                .does(Self::discard_recording)
        };
        wrap![
            // First, apart from the recording's own controls: an import
            // replaces the session, where the rest act on the recording and
            // Export… sits next to the count it saves.
            cx.button(said!(cx, "import-button").keys(&keys(Shortcut::ImportFile)))
                .does_with(|app, r| app.begin_import(&r.ctx)),
            // An imported session takes no readings: nothing to record, and
            // its recording is the file, which Discard would only lose.
            (!imported).then(record),
            // The `N` key's button: a touchscreen has no other way to mark the
            // reading on screen. Never greyed: with no reading to mark the
            // toast says so, as for the key, where a greyed button's hover
            // would not under a finger.
            cx.button(said!(cx, "recording-mark").keys(&keys(Shortcut::AddMarker)))
                .does(|app| app.add_marker(false)),
            self.export_button(cx),
            (kept && !imported).then(discard),
            self.recording_count(cx),
        ]
        .gap(cx.gap())
        .line_gap(cx.line_gap())
    }

    /// How much is recorded, once anything is.
    fn recording_count(&self, cx: &Cx) -> Option<Text> {
        let l10n = cx.l10n;
        let recording = &self.capture.recording;
        let count = recording.recording_samples().len();
        // Under the buttons whole where it doesn't fit beside them, folded
        // only where a whole line is too narrow.
        let counted = tr!(l10n, "recording-count", count = count);
        if !recording.is_active() {
            let recorded = recording.role() == BufferRole::Recording && count > 0;
            return recorded.then(|| cx.text(counted).folds());
        }
        // Each cell its own message; the seconds are a number and its symbol.
        let seconds = recording.duration_secs(self.clock.now());
        let status = format!("{counted} | {seconds:.0}s");
        if !recording.is_full() {
            return Some(cx.text(status).folds());
        }
        let status = format!("{status} {}", tr!(l10n, "recording-buffer-full"));
        let full = cx.text(status).color(cx.tc.recording_full_warning());
        Some(full.folds())
    }

    /// The Export… split button: the label saves a CSV in one click, the
    /// arrow beside it drops a menu that also offers JSON and a replay file.
    /// The format is settled here, before the save dialog opens — see
    /// `ExportFormat` for why the dialog cannot be the one to ask.
    fn export_button(&self, cx: &Cx) -> Node {
        let role = self.capture.recording.role();
        let (hover, arrow_hover) = export_tooltips(&self.keymap, cx.l10n, cx.ui.ctx(), role);
        let face = cx.on_button(tr!(cx.l10n, "export-button")).hover(hover);
        let save = button("export", face, |app, r| {
            app.export_recording(&r.ctx, ExportFormat::Csv(Rows::All));
        });
        let menu = button("export menu", cx.on_button(EXPORT_MENU_ARROW), |_, _| {})
            .hover(arrow_hover)
            .a11y_label(tr!(cx.l10n, "export-menu.a11y"))
            .min_size(Sizing::of(cx.ui.ctx()).glyph())
            .each_frame(App::show_export_menu);
        joined(cx.ui, save, menu)
    }

    /// The menu under the Export… arrow. Keyboard handling follows the
    /// readout lists in `display/readout.rs` (`listbox.rs`): focus lands on
    /// the first entry as the menu opens, the arrows move it, Enter picks,
    /// and Tab or Esc leave with the focus back on the arrow.
    fn show_export_menu(&mut self, arrow: &egui::Response) {
        let ctx = arrow.ctx.clone();
        let popup_id = arrow.id.with("export_menu");
        // Read before `show`, which is where the arrow's click toggles it:
        // "the menu was open as this frame began".
        let was_open = egui::Popup::is_id_open(&ctx, popup_id);

        // Handled before the menu is drawn so this frame already shows it
        // closed; `move_focus(None)` cancels the jump egui queued from Tab.
        if was_open {
            let leave = ctx.input_mut(|i| {
                i.consume_key(Modifiers::NONE, Key::Tab)
                    | i.consume_key(Modifiers::SHIFT, Key::Tab)
                    | i.consume_key(Modifiers::NONE, Key::Escape)
            });
            if leave {
                egui::Popup::close_id(&ctx, popup_id);
                ctx.memory_mut(|m| m.move_focus(FocusDirection::None));
            }
        }

        // An empty buffer names no meter yet: the click says there is
        // nothing to save, rather than this entry claiming the meter has no
        // frames.
        let replay_possible =
            self.replay_device_id().is_some() || self.capture.recording.export_samples().len() == 0;
        // The click that opens the menu counts as a click outside the entry
        // that takes the focus, so egui surrenders that focus the next time
        // the entry is read back (`Context::get_response`) — which the page
        // scroller does every frame, to keep the focused widget in view. So
        // the request is repeated on the following frame, once the click is
        // gone; the opening frame is an invisible sizing pass anyway.
        let focus_again = std::mem::take(&mut self.recording_panel.export_menu_focus_pending);
        let l10n = self.l10n.clone();
        let mut picked = None;
        egui::Popup::menu(arrow)
            .style(crate::app::Sizing::menu_style(&ctx))
            .id(popup_id)
            .show(|ui| {
                // Each entry's hover names its key, once it has one.
                let keys = |format| self.keymap.keys(Shortcut::Export(format), &ctx, &l10n);
                let csv = ui.button(tr!(l10n, "export-csv")).on_hover_text(tr_keys!(
                    l10n,
                    "export-csv.hover",
                    keys = keys(ExportFormat::Csv(Rows::All))
                ));
                if !was_open || focus_again {
                    csv.request_focus();
                }
                // Picks count from the next frame on: the Enter that opened the
                // menu from the arrow is still "pressed" this frame, and egui
                // reads a pressed Enter on a focused button as a click — the
                // first entry took the focus just above.
                if was_open && csv.clicked() {
                    picked = Some(ExportFormat::Csv(Rows::All));
                }
                let json = ui.button(tr!(l10n, "export-json")).on_hover_text(tr_keys!(
                    l10n,
                    "export-json.hover",
                    keys = keys(ExportFormat::Json(Rows::All))
                ));
                if was_open && json.clicked() {
                    picked = Some(ExportFormat::Json(Rows::All));
                }
                let replay = ui
                    .add_enabled(
                        replay_possible,
                        egui::Button::new(tr!(l10n, "export-replay")),
                    )
                    .on_hover_text(tr_keys!(
                        l10n,
                        "export-replay.hover",
                        keys = keys(ExportFormat::Replay)
                    ))
                    .on_disabled_hover_text(ExportError::NoWireFormat.text(&l10n));
                if was_open && replay.clicked() {
                    picked = Some(ExportFormat::Replay);
                }
                ui.separator();
                // These need a marker on what Export… saves, looked for only
                // while the menu is open: an alarm can place hundreds.
                let marked_possible = !self
                    .capture
                    .recording
                    .marked(self.markers.iter())
                    .is_empty();
                let no_markers = ExportError::NoMarkers.text(&l10n);
                let marked_csv = ui
                    .add_enabled(
                        marked_possible,
                        egui::Button::new(tr!(l10n, "export-marked-csv")),
                    )
                    .on_hover_text(tr_keys!(
                        l10n,
                        "export-marked-csv.hover",
                        keys = keys(ExportFormat::Csv(Rows::Marked))
                    ))
                    .on_disabled_hover_text(&no_markers);
                if was_open && marked_csv.clicked() {
                    picked = Some(ExportFormat::Csv(Rows::Marked));
                }
                let marked_json = ui
                    .add_enabled(
                        marked_possible,
                        egui::Button::new(tr!(l10n, "export-marked-json")),
                    )
                    .on_hover_text(tr_keys!(
                        l10n,
                        "export-marked-json.hover",
                        keys = keys(ExportFormat::Json(Rows::Marked))
                    ))
                    .on_disabled_hover_text(&no_markers);
                if was_open && marked_json.clicked() {
                    picked = Some(ExportFormat::Json(Rows::Marked));
                }
                // Menu entries have no frame, so egui's focus styling is a fill
                // too faint to find; ring the focused one.
                crate::a11y::paint_focus_ring(ui, &csv);
                crate::a11y::paint_focus_ring(ui, &json);
                crate::a11y::paint_focus_ring(ui, &replay);
                crate::a11y::paint_focus_ring(ui, &marked_csv);
                crate::a11y::paint_focus_ring(ui, &marked_json);
                // A disabled entry cannot take the focus, so it is not a stop
                // for the arrows either: Down would strand the focus on it.
                let entries: Vec<_> = [csv, json, replay, marked_csv, marked_json]
                    .into_iter()
                    .filter(|entry| entry.enabled())
                    .collect();
                crate::listbox::navigate_choice_entries(ui.ctx(), &entries);
            });

        if let Some(format) = picked {
            // Enter and Space "click" without a pointer click, which is the
            // only thing a menu popup closes on by itself.
            egui::Popup::close_id(&ctx, popup_id);
            self.export_recording(&ctx, format);
        }
        let is_open = egui::Popup::is_id_open(&ctx, popup_id);
        // Opened this frame: ask for the focus again next frame.
        if !was_open && is_open {
            self.recording_panel.export_menu_focus_pending = true;
        }
        // A click outside that closed the menu may have landed on another
        // widget, which took the focus as it was drawn; that click is the
        // user's choice of focus. Every other way out returns to the arrow.
        let clicked_away = picked.is_none() && ctx.input(|i| i.pointer.any_click());
        if was_open && !is_open && !clicked_away {
            ctx.memory_mut(|m| m.request_focus(arrow.id));
        }
    }

    /// What the graph asked of the app this frame: its marker actions, and the
    /// past of a line picked, and the lines the user chose or a histogram size
    /// dragged, which the settings remember.
    fn take_graph_actions(&mut self, ctx: &egui::Context) {
        self.capture.draw_picked(&mut self.graph);
        self.take_clicked_marker();
        match self.graph.take_menu_action() {
            Some(MenuAction::Mark(at, value)) => self.mark_from_graph(at, value),
            Some(MenuAction::Copy(text)) => self.copy_reading(ctx, text),
            Some(MenuAction::DeleteMarker(number)) => {
                self.markers.remove(number);
            }
            Some(MenuAction::SetLimit(side, value)) => self.set_limit_from_graph(side, Some(value)),
            Some(MenuAction::ClearLimit(side)) => self.set_limit_from_graph(side, None),
            None => {}
        }
        if let Some(NoFurther(among, direction)) = self.graph.take_no_further() {
            let l10n = &self.l10n;
            let message = match (among, direction) {
                (Among::Markers, Direction::Previous) => tr!(l10n, "graph-no-marker-before"),
                (Among::Markers, Direction::Next) => tr!(l10n, "graph-no-marker-after"),
                (Among::Triggers, Direction::Previous) => tr!(l10n, "graph-no-trigger-before"),
                (Among::Triggers, Direction::Next) => tr!(l10n, "graph-no-trigger-after"),
                (Among::Breaks, Direction::Previous) => tr!(l10n, "graph-no-break-before"),
                (Among::Breaks, Direction::Next) => tr!(l10n, "graph-no-break-after"),
                (Among::Shown, Direction::Previous) => tr!(l10n, "graph-no-event-before"),
                (Among::Shown, Direction::Next) => tr!(l10n, "graph-no-event-after"),
            };
            self.toasts
                .push(Toast::caution(message.into_owned()).replacing(ToastSlot::Jump));
        }
        if let Some(sizes) = self.graph.take_histogram_resize() {
            (
                self.settings.histogram_width,
                self.settings.histogram_height,
            ) = sizes;
        }
        if let Some((mode, chosen)) = self.graph.take_trace_choice() {
            let (meters, id) = self.meter_choices_mut();
            meters.set_traces(id, &mode, chosen);
        }
    }

    /// Tell the graph which lines the user chose for the meter's readings in
    /// `mode`, one of which is about to reach it.
    pub(super) fn give_trace_choice(&mut self, mode: &str) {
        let (meters, id) = self
            .pins
            .choices(&self.settings.meters, self.capture.meter_id);
        let named = meters.traces(id, mode);
        self.graph
            .set_trace_choice(id, mode, named, &self.settings.hidden_series);
    }

    /// Put `text`, a reading's digits, on the clipboard and say so.
    fn copy_reading(&mut self, ctx: &egui::Context, text: String) {
        ctx.copy_text(text.clone());
        let message = tr!(self.l10n, "recording-copied", digits = &text);
        self.toasts.push(Toast::info(message.into_owned()));
    }

    /// Draw the graph, its cursor readout brought up to this frame first,
    /// and take what it asked of the app.
    fn show_graph(&mut self, ui: &mut Ui) {
        let tc = self.settings.theme_colors(ui.visuals().dark_mode);
        self.graph.solid_lines = self.settings.graph_lines == GraphLines::Solid;
        self.update_cursor_readout();
        let feed = self.graph_feed();
        let limits = self.watched_limits();
        let recording = &self.capture.recording;
        let digits = |at, label: Option<&str>| reading_digits(recording, at, label);
        self.graph.feed = feed;
        self.graph.key_text = super::shortcuts::graph_key_text(&self.keymap, ui.ctx(), &self.l10n);
        self.graph
            .show(ui, &self.l10n, &tc, &self.markers, limits, &digits);
        self.take_graph_actions(ui.ctx());
    }

    /// Whether readings are on their way to the graph, for what it says
    /// while it is empty. A recording being played is no meter to connect,
    /// and a paused or ended session waits for nothing, so the graph says
    /// nothing of either.
    pub(super) fn graph_feed(&self) -> Feed {
        let connection = &self.connection;
        if self.source.import_job.is_some() {
            Feed::Expected
        } else if connection.state == ConnectionState::Disconnected {
            match self.source.replay {
                Some(_) => Feed::Held,
                None => Feed::NoMeter,
            }
        } else if connection.paused || connection.ended {
            Feed::Held
        } else {
            Feed::Expected
        }
    }

    /// The graph, which takes the height the other panels leave in a column
    /// `width` wide, and the least it takes there.
    pub(super) fn graph_panel(&mut self, ui: &Ui, width: f32) -> (Node, f32) {
        let tc = self.settings.theme_colors(ui.visuals().dark_mode);
        let recording = &self.capture.recording;
        let digits = |at, label: Option<&str>| reading_digits(recording, at, label);
        let least = self.graph.least_height(ui, &self.l10n, &tc, &digits, width);
        let graph = custom("graph", egui::Vec2::ZERO, |app, at| app.show_graph(at.ui));
        (graph.into(), least)
    }

    /// The recording, and the least height it takes in `width`: its buttons
    /// and a few rows of its log.
    pub(super) fn recording_part(&self, ui: &Ui, width: f32) -> (Node, f32) {
        let node = self.recording(ui);
        let buttons = size_of(ui, &node, width).h;
        let log = if self.has_log() {
            log_least_height(ui)
        } else {
            0.0
        };
        (node, buttons + log)
    }

    /// The line between the graph and the recording, that resizes the
    /// recording. It is `above` it or, where the graph is lower, under it.
    pub(super) fn recording_divider(&self, above: bool) -> Node {
        let size = egui::vec2(0.0, LINE_ACROSS);
        custom("recording divider", size, move |app, at| {
            app.show_recording_divider(at.ui, above);
        })
        .into()
    }

    /// Draw the [`recording_divider`](Self::recording_divider) and keep the
    /// height it is moved to. Moved up, one `above` the recording grows it.
    fn show_recording_divider(&mut self, ui: &mut Ui, above: bool) {
        let line = ui.separator().rect;
        // A finger's reach goes to the panel's side of the line only: on
        // the other is the minimap, which a drag pans.
        let near = LINE_ACROSS / 2.0 + 4.0;
        let reach = LINE_ACROSS / 2.0 + crate::app::Sizing::of(ui.ctx()).grab(4.0);
        let divider = Divider {
            // Neither panel's: an id of its own, whichever column holds them.
            id: egui::Id::unique("rec_resize"),
            name: &tr!(self.l10n, "recording-resize.a11y"),
            moves: Moves::UpAndDown,
            at: line.center().y,
            span: line.x_range(),
            reach: if above { [near, reach] } else { [reach, near] },
        };
        let Some(moved) = divider.show(ui) else {
            return;
        };
        let grown = if above { -moved } else { moved };
        let kept = self.settings.recording_height();
        let most = self.recording_panel.most_height.max(MIN_RECORDING_HEIGHT);
        let heights = MIN_RECORDING_HEIGHT..=most;
        if let Some(height) = resized(kept, kept.min(most), grown, heights) {
            self.settings.set_recording_height(height);
        }
    }
}

#[cfg(test)]
mod tests;
