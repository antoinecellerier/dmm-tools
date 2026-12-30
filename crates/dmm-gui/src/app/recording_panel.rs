//! The sample buffer's UI: the Record / Export / Discard row, the recording's
//! sample log or the line saying Export… saves the graph's samples, the prompt
//! shown before a new capture or a Discard would lose unexported samples, and
//! the drag-resizable split between the graph and the recording panel.

use crate::app::shortcuts::{Keymap, Shortcut};
use crate::settings::Panel;
use dmm_shared::export::Rows;
use dmm_shared::l10n::Localizer;
use dmm_shared::{tr, tr_keys};
use eframe::egui::{self, FocusDirection, Key, Modifiers, RichText, Ui};
use log::info;
use std::time::Instant;

use super::capture::CaptureLayout;
use super::export::{ExportError, ExportFormat};
use super::layout::in_panel_scope;
use super::toast::{Toast, ToastSlot};
use super::{App, ConnectionState};
use crate::a11y::ResponseA11yExt;
use crate::graph::{Among, Direction, Feed, MenuAction, NoFurther};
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

/// Smallest height the graph + recording split is squeezed into; below it the
/// column that holds the split scrolls instead of shrinking it further.
///
/// Room for the floors the split and its two halves enforce: the graph's
/// toolbar on one row, the plot and minimap's `MIN_PLOT_AND_TRACE` and what
/// the minimap keeps around its trace (`under_plot`, both in
/// `crate::graph`), the drag divider and the recording
/// panel's [`MIN_RECORDING_HEIGHT`], plus the item spacing between them. An
/// estimate rather than their sum: the toolbar's height is only known once
/// it is drawn.
const MIN_SPLIT_HEIGHT: f32 = 240.0;

/// The least height of the recording in a column without the graph: its
/// buttons, the count and a few rows of the log. Under it the column
/// scrolls.
const MIN_LOG_PART_HEIGHT: f32 = 100.0;

/// The least height the split hands the graph, however tall the recording
/// panel was dragged. The graph's own floors take more than this, and what
/// it draws past it pushes the recording panel down.
const MIN_GRAPH_HEIGHT: f32 = 80.0;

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

/// A label that moves to the next line of a wrapped row whole. Left to
/// itself, egui fills what is left of the line and breaks the text there,
/// mid-sentence; sized before it is placed, the label moves down instead,
/// and wraps only where a whole line is too narrow for it.
fn whole_label(ui: &mut Ui, text: impl Into<egui::WidgetText>) {
    let text = text.into();
    let galley = text.clone().into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Body,
    );
    let size = egui::vec2(
        galley.size().x.min(ui.max_rect().width()),
        ui.spacing().interact_size.y,
    );
    ui.allocate_ui_with_layout(
        size,
        egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true),
        |ui| ui.label(text),
    );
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

    fn show_recording_section(&mut self, ui: &mut Ui) {
        let l10n = self.l10n.clone();
        let l10n = l10n.as_ref();
        let keys = self.keymap.keys(Shortcut::ToggleRecording, ui.ctx(), l10n);
        let (btn_label, btn_tooltip) = if self.capture.recording.is_active() {
            (
                tr!(l10n, "recording-stop"),
                tr_keys!(l10n, "recording-stop.hover", keys = &keys),
            )
        } else {
            (
                tr!(l10n, "recording-record"),
                tr_keys!(l10n, "recording-record.hover", keys = &keys),
            )
        };

        // An import under way counts: its recording is filling.
        let imported = self.source.is_import();
        // Wrapped: on a phone the buttons and the count run past the edge.
        ui.horizontal_wrapped(|ui| {
            // First, apart from the recording's own controls: an import
            // replaces the session, where the rest act on the recording and
            // Export… sits next to the count it saves.
            let keys = self.keymap.keys(Shortcut::ImportFile, ui.ctx(), l10n);
            if ui
                .button(tr!(l10n, "import-button"))
                .on_hover_text(tr_keys!(l10n, "import-button.hover", keys = &keys))
                .clicked()
            {
                self.begin_import(ui.ctx());
            }
            // An imported session takes no readings: nothing to record, and
            // its recording is the file, which Discard would only lose.
            if !imported && ui.button(btn_label).on_hover_text(btn_tooltip).clicked() {
                self.toggle_recording();
            }
            // The `N` key's button: a touchscreen has no other way to mark
            // the reading on screen.
            let keys = self.keymap.keys(Shortcut::AddMarker, ui.ctx(), l10n);
            // Never greyed: with no reading to mark the toast says so, as
            // for the key, where a greyed button's hover would not under a
            // finger.
            let mark = ui
                .button(tr!(l10n, "recording-mark"))
                .on_hover_text(tr_keys!(l10n, "recording-mark.hover", keys = &keys));
            if mark.clicked() {
                self.add_marker(false);
            }
            self.show_export_button(ui);
            let count = self.capture.recording.recording_samples().len();
            let recorded = self.capture.recording.role() == BufferRole::Recording;
            if recorded && !imported && !self.capture.recording.is_active() && count > 0 {
                let discard = ui
                    .button(tr!(l10n, "recording-discard"))
                    .on_hover_text(tr!(l10n, "recording-discard.hover"));
                if discard.clicked() {
                    self.discard_recording();
                }
            }
            if self.capture.recording.is_active() {
                let seconds = format!(
                    "{:.0}",
                    self.capture.recording.duration_secs(self.clock.now())
                );
                // Each cell its own message; the seconds are a number and
                // its symbol.
                let status = format!(
                    "{} | {seconds}s",
                    tr!(l10n, "recording-count", count = count)
                );
                if self.capture.recording.is_full() {
                    let warn = self
                        .settings
                        .theme_colors(ui.visuals().dark_mode)
                        .recording_full_warning();
                    let status = format!("{status} {}", tr!(l10n, "recording-buffer-full"));
                    whole_label(ui, RichText::new(status).color(warn));
                } else {
                    whole_label(ui, status);
                }
            } else if recorded && count > 0 {
                whole_label(ui, tr!(l10n, "recording-count", count = count));
            }
        });

        let history = self.capture.recording.history_samples().len();
        let caption = match &self.source.imported {
            Some(from) => Some(imported_hint(l10n, from)),
            None => (self.capture.recording.role() == BufferRole::History && history > 0)
                .then(|| history_hint(l10n, history)),
        };
        if let Some(caption) = caption {
            ui.add(
                egui::Label::new(
                    RichText::new(caption)
                        .small()
                        .color(ui.visuals().weak_text_color()),
                )
                .wrap(),
            );
        }
        self.show_log(ui);
    }

    /// The Export… split button: the label saves a CSV in one click, the
    /// arrow beside it drops a menu that also offers JSON and a replay file.
    /// The format is settled here, before the save dialog opens — see
    /// `ExportFormat` for why the dialog cannot be the one to ask.
    fn show_export_button(&mut self, ui: &mut Ui) {
        let l10n = self.l10n.clone();
        let (label_tooltip, arrow_tooltip) =
            export_tooltips(&self.keymap, &l10n, ui.ctx(), self.capture.recording.role());
        // The two halves wrap as one, measured before they are placed: in
        // the scope below, the row's wrapping can no longer move the first.
        let width = |ui: &Ui, text: &str| {
            egui::WidgetText::from(text)
                .into_galley(
                    ui,
                    Some(egui::TextWrapMode::Extend),
                    f32::INFINITY,
                    egui::TextStyle::Button,
                )
                .size()
                .x
                + 2.0 * ui.spacing().button_padding.x
        };
        let pair = width(ui, &tr!(l10n, "export-button"))
            + width(ui, EXPORT_MENU_ARROW).max(crate::app::Sizing::of(ui.ctx()).glyph().x);
        if pair > ui.available_size_before_wrap().x && pair <= ui.max_rect().width() {
            ui.end_row();
        }
        ui.scope(|ui| {
            // The two segments touch, and only the outer corners are round,
            // so they read as one button.
            ui.spacing_mut().item_spacing.x = 0.0;
            let radius = ui.visuals().widgets.inactive.corner_radius;
            let main = ui
                .add(egui::Button::new(tr!(l10n, "export-button")).corner_radius(
                    egui::CornerRadius {
                        ne: 0,
                        se: 0,
                        ..radius
                    },
                ))
                .on_hover_text(label_tooltip);
            if main.clicked() {
                self.export_recording(ui.ctx(), ExportFormat::Csv(Rows::All));
            }
            let arrow = ui
                .add(
                    egui::Button::new(EXPORT_MENU_ARROW)
                        .min_size(crate::app::Sizing::of(ui.ctx()).glyph())
                        .corner_radius(egui::CornerRadius {
                            nw: 0,
                            sw: 0,
                            ..radius
                        }),
                )
                .on_hover_text(arrow_tooltip)
                .a11y_label(&tr!(l10n, "export-menu.a11y"));
            self.show_export_menu(ui, &arrow);
        });
    }

    /// The menu under the Export… arrow. Keyboard handling follows the
    /// readout lists in `display/readout.rs` (`listbox.rs`): focus lands on
    /// the first entry as the menu opens, the arrows move it, Enter picks,
    /// and Tab or Esc leave with the focus back on the arrow.
    fn show_export_menu(&mut self, ui: &mut Ui, arrow: &egui::Response) {
        let ctx = ui.ctx().clone();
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
            .style(crate::app::Sizing::menu_style(ui.ctx()))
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

    /// The part of a column that takes the height its other panels leave:
    /// `items`, from the first of the graph and the recording shown in the
    /// column to the last, with any panel between them.
    ///
    /// Inside a scroll area `ui.available_height()` is the viewport rather
    /// than what is left of the window, so the height is allocated
    /// explicitly: the rest of the viewport, less `kept.tail` for the panels
    /// under this part, while the column fits — content then equals
    /// viewport and no scrollbar appears — and [`App::part_least_height`]
    /// once it doesn't, so the graph stays usable and the column scrolls
    /// instead. `floor()` keeps a fractional viewport from spilling the
    /// content a hair past it and raising a scrollbar on a window that fits.
    ///
    /// The least height also keeps the recording's log a few rows: the
    /// graph can be drawn taller than the part it is given, and the log
    /// takes what is left. What it lacked this frame is added the next.
    ///
    /// Returns the height of the panels between the graph and the
    /// recording, for the next frame's `kept.middle`.
    pub(super) fn show_stretch_part(
        &mut self,
        ui: &mut Ui,
        items: &[Panel],
        kept: super::layout::ColumnHeights,
    ) -> f32 {
        let has_graph = items.contains(&Panel::Graph);
        let has_recording = items.contains(&Panel::Recording);
        let mut least = self.part_least_height(ui.available_width(), has_graph) + kept.middle;
        if has_recording {
            least += self.marker_list.split_extra();
        }
        let height = (ui.available_height() - kept.tail).max(least).floor();
        let (squeezed, middle) = ui
            .allocate_ui(egui::vec2(ui.available_width(), height), |ui| {
                self.show_stretch_items(ui, items, kept.middle)
            })
            .inner;
        if has_recording && self.marker_list.settle_split_extra(squeezed) {
            ui.ctx().request_repaint();
        }
        middle
    }

    /// The least height of a part with the graph, with or without the
    /// recording under it: [`MIN_SPLIT_HEIGHT`], and the histogram's band
    /// at its least when the graph shows one, so a short window scrolls
    /// the column rather than squash the graph. The recording on its own
    /// gives way much further: its buttons and a few rows of the log.
    fn part_least_height(&self, width: f32, has_graph: bool) -> f32 {
        if has_graph {
            MIN_SPLIT_HEIGHT + self.graph.histogram_band_height(width)
        } else {
            MIN_LOG_PART_HEIGHT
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

    /// Render the graph+recording area with a resizable drag separator between them.
    /// Draw the graph, its cursor readout brought up to this frame first,
    /// and take what it asked of the app.
    fn show_graph(&mut self, ui: &mut Ui, tc: &crate::theme::ThemeColors) {
        self.update_cursor_readout();
        let feed = self.graph_feed();
        let limits = self.watched_limits();
        let recording = &self.capture.recording;
        let digits = |at, label: Option<&str>| reading_digits(recording, at, label);
        self.graph.feed = feed;
        self.graph.key_text = super::shortcuts::graph_key_text(&self.keymap, ui.ctx(), &self.l10n);
        self.graph
            .show(ui, &self.l10n, tc, &self.markers, limits, &digits);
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

    /// Draw `items` in the height `ui` has: the graph takes what the
    /// recording panel's kept height leaves, and the recording panel, alone
    /// or under the graph, the rest. A separator parts them; the one on the
    /// recording panel's side facing the graph is the handle that resizes
    /// it. `middle` is last frame's height of the panels between the two.
    ///
    /// Returns whether the recording panel had less room than its height —
    /// the graph drew taller than its share, as it does in a short part —
    /// and this frame's height of the panels between.
    fn show_stretch_items(&mut self, ui: &mut Ui, items: &[Panel], middle: f32) -> (bool, f32) {
        // Built before `self.graph` is borrowed mutably below: the palette
        // reads `self.settings`, which the borrow checker would otherwise
        // see as overlapping.
        let tc = self.settings.theme_colors(ui.visuals().dark_mode);
        self.graph.solid_lines = self.settings.graph_lines == GraphLines::Solid;
        let total = ui.available_height();
        let width = ui.available_width();
        let graph_at = items.iter().position(|p| *p == Panel::Graph);
        let recording_at = items.iter().position(|p| *p == Panel::Recording);
        let both = graph_at.is_some() && recording_at.is_some();
        let graph_first = graph_at < recording_at;
        // The panel alone: the part is all it has.
        let mut squeezed = graph_at.is_none();
        let mut between = 0.0;
        // The next separator is the recording panel's handle.
        let mut handle_next = false;
        let mut prev = None;
        for &panel in items {
            match panel {
                Panel::Graph if both && graph_first => {
                    let height =
                        (total - self.settings.recording_height() - middle).max(MIN_GRAPH_HEIGHT);
                    let graph = ui.allocate_ui(egui::vec2(width, height), |ui| {
                        in_panel_scope(ui, "graph", |ui| self.show_graph(ui, &tc));
                    });
                    squeezed = graph.response.rect.height() > height + 0.5;
                }
                Panel::Graph => {
                    if handle_next {
                        self.show_recording_divider(ui, total - middle, false);
                    } else if prev.is_some() {
                        ui.separator();
                    }
                    in_panel_scope(ui, "graph", |ui| self.show_graph(ui, &tc));
                }
                Panel::Recording if both && !graph_first => {
                    // What the graph needs of the part, at the least.
                    let graph_least = self.part_least_height(width, true) - MIN_RECORDING_HEIGHT;
                    let height = self
                        .settings
                        .recording_height()
                        .min(total - middle - graph_least)
                        .max(MIN_RECORDING_HEIGHT);
                    ui.allocate_ui(egui::vec2(width, height), |ui| {
                        in_panel_scope(ui, "recording", |ui| self.show_recording_section(ui));
                    });
                    squeezed = height + 0.5 < self.settings.recording_height();
                    handle_next = true;
                    prev = Some(panel);
                    continue;
                }
                Panel::Recording => {
                    if both {
                        self.show_recording_divider(ui, total - middle, true);
                    }
                    in_panel_scope(ui, "recording", |ui| self.show_recording_section(ui));
                }
                _ => {
                    if std::mem::take(&mut handle_next) {
                        self.show_recording_divider(ui, total - middle, false);
                        prev = None;
                    }
                    let top = ui.cursor().top();
                    self.show_natural_panel(ui, panel, prev);
                    between += ui.cursor().top() - top;
                }
            }
            handle_next = false;
            prev = Some(panel);
        }
        (squeezed, between)
    }

    /// The separator between the graph and the recording panel, dragged to
    /// resize the panel within the `total` height the two share. `above` says the handle
    /// is over the panel, so moving it up grows the panel.
    fn show_recording_divider(&mut self, ui: &mut Ui, total: f32, above: bool) {
        let grows = if above { 1.0 } else { -1.0 };
        let sep = ui.separator();
        // Neither panel's: an id of its own, whichever column holds them.
        let sep_id = egui::Id::unique("rec_resize");
        // A finger's reach goes to the panel's side of the line only: on
        // the other is the minimap, which a drag pans.
        let reach = crate::app::Sizing::of(ui.ctx()).grab(4.0);
        let (over, under) = if above { (4.0, reach) } else { (reach, 4.0) };
        let sep_response = ui
            .interact(
                egui::Rect::from_min_max(
                    sep.rect.min - egui::vec2(0.0, over),
                    sep.rect.max + egui::vec2(0.0, under),
                ),
                sep_id,
                egui::Sense::drag(),
            )
            .a11y_label(&tr!(self.l10n, "recording-resize.a11y"));
        let fit = |height: f32| {
            height.clamp(
                MIN_RECORDING_HEIGHT,
                (total - MIN_GRAPH_HEIGHT).max(MIN_RECORDING_HEIGHT),
            )
        };
        let before = self.settings.recording_height();
        if sep_response.dragged() {
            self.settings
                .set_recording_height(fit(before - grows * sep_response.drag_delta().y));
        }
        // Keyboard resize when focused: Up moves the divider up, Down
        // moves it down. Matches mouse-drag direction.
        let delta =
            crate::a11y::arrow_resize(ui.ctx(), sep_id, crate::a11y::ResizeAxis::Vertical, 20.0);
        if delta != 0.0 {
            self.settings
                .set_recording_height(fit(self.settings.recording_height() + grows * delta));
        }
        crate::a11y::paint_focus_ring(ui, &sep_response);
        // Lit while hovered or held, as the columns' edges and the
        // histogram's divider are: under a finger, with no cursor to
        // change, the line is the only sign it moves.
        if sep_response.hovered() || sep_response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
            // On whole pixels: a line centred between two rows of pixels
            // blurs over three and reads heavier than the same stroke
            // there.
            let stroke = ui.style().interact(&sep_response).fg_stroke;
            let ppp = ui.ctx().pixels_per_point();
            let half = 0.5 * stroke.width * ppp;
            let y = ((sep.rect.center().y * ppp - half).round() + half) / ppp;
            ui.painter().hline(sep.rect.x_range(), y, stroke);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::connection::DmmMessage;
    use crate::app::test_support::connected_to;
    use dmm_lib::measurement::{MeasuredValue, Measurement};

    /// The count moves under the buttons whole where it fits a line, and
    /// folds within a column too narrow for it rather than running past
    /// its edge.
    #[test]
    fn the_count_stays_whole_or_inside_its_column() {
        let ctx = crate::app::styled_context();
        let text = "500000 samples | 86400s (buffer full)";
        for (width, lines) in [(400.0, 1), (140.0, 2)] {
            let mut drawn = egui::Rect::NOTHING;
            let mut row = 0.0;
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 300.0));
            crate::app::test_support::headless_frame(&ctx, Some(screen), None, vec![], |ui| {
                ui.horizontal_wrapped(|ui| {
                    row = ui.spacing().interact_size.y;
                    let _ = ui.button("Export\u{2026}");
                    whole_label(ui, text);
                    drawn = ui.min_rect();
                });
            });
            assert!(
                drawn.right() <= width,
                "at {width}: past the edge, {drawn:?}"
            );
            let rows = (drawn.height() / row).round() as i32;
            assert!(rows >= lines, "at {width}: {rows} rows");
        }
    }
    use crate::app::test_support::{
        a11y, click_frames, finger_down, finger_up, focused_rect, headless_frame, key_tap,
        key_tap_with, node_rect, primary_button, test_app, to_rect,
    };
    use eframe::egui::{Pos2, Rect, vec2};
    use std::time::Instant;

    /// What the empty graph is told of its readings: a meter to connect,
    /// readings due, or neither while paused, at a recording's end and in
    /// a recording's session with nothing playing.
    #[test]
    fn the_graph_is_told_whether_readings_are_due() {
        use crate::app::ConnectionState::{Connected, Connecting, Disconnected, Reconnecting};
        let mut app = test_app();
        assert_eq!(app.connection.state, Disconnected);
        assert_eq!(app.graph_feed(), Feed::NoMeter);
        for state in [Connecting, Connected, Reconnecting] {
            app.connection.state = state;
            assert_eq!(app.graph_feed(), Feed::Expected);
        }
        app.connection.paused = true;
        assert_eq!(app.graph_feed(), Feed::Held);
        app.connection.paused = false;
        app.connection.ended = true;
        assert_eq!(app.graph_feed(), Feed::Held);

        let mut replay = test_app();
        replay.source.replay = Some(crate::ReplaySource::fixture());
        assert_eq!(replay.graph_feed(), Feed::Held);
        replay.connection.state = Connected;
        assert_eq!(replay.graph_feed(), Feed::Expected);

        // A file on its way in is readings due, with no meter connected.
        let mut importing = test_app();
        let ctx = crate::app::styled_context();
        importing.import_file(&ctx, std::path::PathBuf::from("no-such-file.csv"));
        assert_eq!(importing.connection.state, Disconnected);
        assert!(importing.source.import_job.is_some());
        assert_eq!(importing.graph_feed(), Feed::Expected);
    }

    /// A histogram band under the minimap raises the split's floor by its
    /// least height, so a short column scrolls rather than squash it, but not
    /// by a height dragged larger; a strip beside the plot, or no histogram,
    /// leaves the floor alone.
    #[test]
    fn a_histogram_band_raises_the_split_floor() {
        let mut app = test_app();
        assert_eq!(app.part_least_height(400.0, true), MIN_SPLIT_HEIGHT);
        app.graph.show_histogram = true;
        app.graph.histogram_sizes.1 = 400.0;
        let least = crate::graph::histogram::MIN_BAND_HEIGHT;
        let floor = app.part_least_height(400.0, true);
        assert!(floor > MIN_SPLIT_HEIGHT + least, "{floor}");
        assert!(
            floor < MIN_SPLIT_HEIGHT + least * 2.0,
            "not the height dragged: {floor}"
        );
        assert_eq!(
            app.part_least_height(2000.0, true),
            MIN_SPLIT_HEIGHT,
            "beside the plot"
        );
    }

    /// The digits the graph's menu offers to copy are the meter's, for the
    /// series plotted, as Export… writes them.
    #[test]
    fn the_menu_copies_the_meters_digits() {
        use dmm_lib::flags::StatusFlags;
        use dmm_lib::measurement::{AuxValue, MeasuredValue, Measurement};
        let mut app = test_app();
        let at = Instant::now();
        let mut m =
            Measurement::test_fixture(MeasuredValue::Normal(1.234), "V", StatusFlags::default());
        m.timestamp = at;
        m.aux_values = vec![AuxValue {
            label: "Max".into(),
            value: MeasuredValue::Normal(9.876),
            unit: "".into(),
            display_raw: Some(" 9.876".to_string()),
            elapsed_secs: None,
        }];
        app.deliver(super::super::connection::DmmMessage::Measurement(m));
        let recording = &app.capture.recording;
        assert_eq!(
            reading_digits(recording, at, None).as_deref(),
            Some("5.678 V"),
            "the fixture's digits, in the reading's unit"
        );
        assert_eq!(
            reading_digits(recording, at, Some("Max")).as_deref(),
            Some("9.876 V"),
            "a sub-value without a unit of its own is in the reading's"
        );
        assert_eq!(reading_digits(recording, at, Some("Min")), None);
        let mut absent =
            Measurement::test_fixture(MeasuredValue::Normal(2.5), "V", StatusFlags::default());
        absent.timestamp = at + std::time::Duration::from_millis(500);
        absent.aux_values = vec![AuxValue {
            label: "Max".into(),
            value: MeasuredValue::Absent,
            unit: "".into(),
            display_raw: None,
            elapsed_secs: None,
        }];
        let absent_at = absent.timestamp;
        app.deliver(super::super::connection::DmmMessage::Measurement(absent));
        let recording = &app.capture.recording;
        assert_eq!(
            reading_digits(recording, absent_at, Some("Max")),
            None,
            "no digits, so not a bare unit either"
        );
        let later = at + std::time::Duration::from_secs(1);
        assert_eq!(reading_digits(recording, later, None), None);

        app.graph.request(MenuAction::Copy("5.678".to_string()));
        let ctx = crate::app::styled_context();
        let out = headless_frame(&ctx, None, None, vec![], |ui| {
            app.take_graph_actions(ui.ctx());
        });
        let copied = out.platform_output.commands.iter().find_map(|c| match c {
            egui::OutputCommand::CopyText(text) => Some(text.as_str()),
            _ => None,
        });
        assert_eq!(copied, Some("5.678"));
        assert_eq!(
            app.toasts.latest().map(|t| t.message.as_str()),
            Some("Copied 5.678")
        );
    }

    /// An app reading a `meter`, or a file that names none, on `settings`.
    fn reading_app(meter: Option<&'static str>, settings: crate::settings::Settings) -> App {
        let mut app = connected_to("ut181a");
        app.settings = settings;
        app.capture.meter_id = meter;
        app
    }

    /// Two readings in `mode` with the sub-values `labels`; what the graph
    /// draws beside the main one.
    fn read(app: &mut App, mode: &'static str, labels: &[&'static str]) -> Vec<String> {
        for _ in 0..2 {
            let mut m = Measurement::test_fixture(
                MeasuredValue::Normal(1.0),
                "V",
                dmm_lib::flags::StatusFlags::default(),
            );
            m.mode = mode.into();
            m.aux_values = labels
                .iter()
                .map(|&label| dmm_lib::measurement::AuxValue {
                    label: label.into(),
                    value: MeasuredValue::Normal(2.0),
                    unit: "V".into(),
                    display_raw: None,
                    elapsed_secs: None,
                })
                .collect();
            app.deliver(DmmMessage::Measurement(m));
        }
        app.graph.drawn_lines()
    }

    fn click_line(app: &mut App, label: &str) {
        app.graph.click_overlay_chip(label.to_owned());
        app.take_graph_actions(&crate::app::styled_context());
    }

    /// The settings as the next start reads them.
    fn restarted(app: &App) -> crate::settings::Settings {
        let saved = serde_json::to_string(&app.settings).expect("settings are JSON");
        serde_json::from_str(&saved).expect("and read back")
    }

    /// The lines chosen are kept for the meter and mode they were chosen in,
    /// through a restart, and nowhere else. A mode name two sets of values
    /// share keeps a choice for each.
    #[test]
    fn the_lines_chosen_are_kept_per_meter_and_mode() {
        const PAIR: [&str; 2] = ["Frequency", "Period"];
        const EXTREMES: [&str; 3] = ["Max", "Average", "Min"];
        let mut app = reading_app(Some("ut181a"), Default::default());
        assert_eq!(read(&mut app, "V AC", &PAIR), PAIR);
        let kept = |app: &App| app.settings.meters.traces("ut181a", "V AC").clone();
        assert!(kept(&app).is_empty(), "automatic");
        click_line(&mut app, "Period");
        assert!(!kept(&app)["Period"]);
        assert!(kept(&app)["Frequency"]);
        assert_eq!(read(&mut app, "V AC", &PAIR), ["Frequency"]);
        assert_eq!(read(&mut app, "V DC", &PAIR), PAIR, "another mode");

        let mut app = reading_app(Some("ut181a"), restarted(&app));
        assert_eq!(read(&mut app, "V AC", &EXTREMES), EXTREMES);
        click_line(&mut app, "Average");
        let mut app = reading_app(Some("ut181a"), restarted(&app));
        assert_eq!(read(&mut app, "V AC", &EXTREMES), ["Max", "Min"]);
        let mut app = reading_app(Some("ut181a"), restarted(&app));
        assert_eq!(read(&mut app, "V AC", &PAIR), ["Frequency"]);

        let settings = restarted(&app);
        let mut app = reading_app(Some("ut61eplus"), settings);
        assert_eq!(read(&mut app, "V AC", &PAIR), PAIR, "another meter");
    }

    /// Readings of no known meter keep a choice while the app runs.
    #[test]
    fn the_lines_of_an_unknown_meter_are_not_saved() {
        let mut app = reading_app(None, Default::default());
        read(&mut app, "V DC", &["AC", "Hz"]);
        click_line(&mut app, "AC");
        assert_eq!(read(&mut app, "V AC", &["AC", "Hz"]), ["AC", "Hz"]);
        assert_eq!(read(&mut app, "V DC", &["AC", "Hz"]), ["Hz"]);
        let mut app = reading_app(None, restarted(&app));
        assert_eq!(read(&mut app, "V DC", &["AC", "Hz"]), ["AC", "Hz"]);
    }

    /// A trace an earlier version hid starts hidden in every mode, until one
    /// is chosen there: the old list itself is neither added to nor cut.
    #[test]
    fn a_trace_hidden_by_an_earlier_version_starts_hidden() {
        let old = r#"{"hidden_series":["Period"]}"#;
        let settings: crate::settings::Settings = serde_json::from_str(old).expect("reads");
        let mut app = reading_app(Some("ut181a"), settings);
        let labels = ["Frequency", "Period"];
        assert_eq!(read(&mut app, "V AC", &labels), ["Frequency"]);
        click_line(&mut app, "Period");
        assert_eq!(read(&mut app, "V AC", &labels), labels);
        assert_eq!(read(&mut app, "mV AC", &labels), ["Frequency"]);
        click_line(&mut app, "Frequency");
        let mut app = reading_app(Some("ut181a"), restarted(&app));
        assert!(app.settings.hidden_series.iter().eq(["Period"]));
        assert_eq!(read(&mut app, "V AC", &labels), labels);
        assert!(read(&mut app, "mV AC", &labels).is_empty());
    }

    /// The recording row in a headless window, driven a frame at a time.
    struct MenuRun {
        app: App,
        ctx: egui::Context,
        seconds: f64,
        /// The AccessKit tree the last frame produced, and the node it named
        /// as focused. Rects are read from here rather than from
        /// `Context::read_response`: that one answers from the pass state
        /// egui swaps out at the end of a frame, so between frames it hands
        /// back the rect from two frames ago, and it surrenders the focus of
        /// the widget it is asked about when a click landed elsewhere the
        /// same frame (`Context::get_response`).
        tree: Vec<(egui::accesskit::NodeId, egui::accesskit::Node)>,
        focus: Option<egui::accesskit::NodeId>,
        /// The window's width.
        width: f32,
    }

    impl MenuRun {
        fn new() -> Self {
            let mut app = test_app();
            // A meter's readings, so the Replay… entry is enabled.
            app.capture.history_layout.device_id = Some("ut61eplus");
            let ctx = crate::app::styled_context();
            ctx.enable_accesskit();
            Self {
                app,
                ctx,
                seconds: 0.0,
                tree: Vec::new(),
                focus: None,
                width: 800.0,
            }
        }

        /// One frame; keeps the AccessKit tree it produced.
        fn frame(&mut self, secs: f64, events: Vec<egui::Event>) {
            self.seconds += secs;
            let app = &mut self.app;
            let screen = Rect::from_min_size(Pos2::ZERO, vec2(self.width, 400.0));
            let out = headless_frame(&self.ctx, Some(screen), Some(self.seconds), events, |ui| {
                let ctx = ui.ctx().clone();
                app.handle_keyboard_shortcuts(&ctx);
                // The row is drawn inside the page scroller, which reads
                // the focused widget back to bring it into view — and that
                // read is what takes the focus off a menu entry the
                // opening click landed outside of.
                egui::ScrollArea::vertical().show(ui, |ui| {
                    app.show_recording_section(ui);
                    crate::a11y::scroll_to_focus(ui);
                });
                let ctx = ui.ctx().clone();
                app.show_discard_confirmation(&ctx);
            });
            if out.platform_output.accesskit_update.is_some() {
                (self.tree, self.focus) = a11y(&out);
            }
        }

        /// Move, press and release on successive frames, as a mouse does.
        fn click(&mut self, pos: Pos2) {
            let [moved, pressed, released] = click_frames(pos, egui::PointerButton::Primary);
            self.frame(1.0, moved);
            self.frame(1.0, pressed);
            self.frame(0.1, released);
            self.frame(1.0, vec![]);
        }

        /// A key pressed and released within one frame, then a settling frame.
        fn key(&mut self, key: Key) {
            self.frame(1.0, key_tap(key));
            self.frame(1.0, vec![]);
        }

        /// Where the widget AccessKit labels `label` was drawn last frame.
        fn node_rect(&self, label: &str) -> Rect {
            node_rect(&self.tree, |n| n.label() == Some(label))
                .unwrap_or_else(|| panic!("no {label:?} widget in the row"))
        }

        /// Whether a widget AccessKit labels `label` was drawn last frame.
        fn shows_widget(&self, label: &str) -> bool {
            self.tree.iter().any(|(_, n)| n.label() == Some(label))
        }

        /// Whether a label reading `text` was drawn last frame.
        fn shows_text(&self, text: &str) -> bool {
            self.tree.iter().any(|(_, n)| n.value() == Some(text))
        }

        /// Where the widget holding the keyboard focus was drawn last frame.
        ///
        /// The tree's root carries no bounds, and that is what an unfocused
        /// frame names, so nothing focused reads as `None`.
        fn focused_rect(&self) -> Option<Rect> {
            focused_rect(&self.tree, self.focus)
        }
    }

    /// The menu's keyboard contract — the readout lists' — end to end:
    /// focus lands on CSV… as the arrow opens it, Down walks it through
    /// JSON… to Replay…, and Esc closes the menu with the focus back on the
    /// arrow.
    #[test]
    fn the_export_menu_is_keyboard_reachable() {
        let mut run = MenuRun::new();
        run.frame(1.0, vec![]);
        run.frame(1.0, vec![]);
        let arrow = run.node_rect("Export file type");

        run.click(arrow.center());
        let csv = run.focused_rect().expect("the first entry takes the focus");
        assert!(csv.top() >= arrow.bottom(), "focus is in the menu: {csv:?}");

        let mut above = csv;
        for entry in ["JSON\u{2026}", "Replay\u{2026}"] {
            run.key(Key::ArrowDown);
            let focused = run
                .focused_rect()
                .expect("Down keeps the focus in the menu");
            assert!(focused.top() >= above.bottom(), "Down moved to {entry}");
            above = focused;
        }
        // And back up the way it came.
        run.key(Key::ArrowUp);
        let back_up = run.focused_rect().expect("Up keeps the focus in the menu");
        assert!(back_up.bottom() <= above.top(), "Up moved to JSON\u{2026}");

        run.key(Key::Escape);
        let back = run.focused_rect().expect("Esc leaves the focus somewhere");
        assert!(
            (back.center() - arrow.center()).length() < 1.0,
            "Esc returned the focus to the arrow, not {back:?}"
        );
        assert!(!egui::Popup::is_any_open(&run.ctx), "Esc closed the menu");
    }

    /// Enter on the arrow opens the menu and lands on the first entry without
    /// picking it: egui reads a pressed Enter on a focused button as a click,
    /// and the entry takes the focus in that same frame.
    #[test]
    fn enter_opens_the_menu_without_picking_an_entry() {
        let mut run = MenuRun::new();
        run.frame(1.0, vec![]);
        run.frame(1.0, vec![]);
        let arrow = run.node_rect("Export file type");

        // Import…, Record, Mark, Export… and then the arrow.
        for _ in 0..5 {
            run.key(Key::Tab);
        }
        let focused = run.focused_rect().expect("Tab reached the arrow");
        assert!(
            (focused.center() - arrow.center()).length() < 1.0,
            "Tab stopped on the arrow, not {focused:?}"
        );

        run.key(Key::Enter);
        let csv = run.focused_rect().expect("the first entry takes the focus");
        assert!(csv.top() >= arrow.bottom(), "focus is in the menu: {csv:?}");
        // Picking CSV… on an empty buffer reports it; nothing was picked.
        assert!(
            run.app.toasts.is_empty(),
            "Enter did not pick the first entry"
        );
    }

    /// With no wire format to write, Replay… is disabled and Down stops at
    /// JSON… rather than stranding the focus on an entry that cannot take it.
    #[test]
    fn down_skips_a_disabled_entry() {
        let mut run = MenuRun::new();
        // The mock's readings: there are samples, and none has a frame.
        run.app.capture.history_layout.device_id = None;
        run.app.capture.recording.push(
            &dmm_lib::measurement::Measurement::test_fixture(
                dmm_lib::measurement::MeasuredValue::Normal(1.0),
                "V",
                dmm_lib::flags::StatusFlags::default(),
            ),
            0,
        );
        run.frame(1.0, vec![]);
        run.frame(1.0, vec![]);
        let arrow = run.node_rect("Export file type");

        run.click(arrow.center());
        run.key(Key::ArrowDown);
        let json = run
            .focused_rect()
            .expect("Down keeps the focus in the menu");
        run.key(Key::ArrowDown);
        let after = run
            .focused_rect()
            .expect("Down keeps the focus in the menu");
        assert_eq!(after, json, "Down stayed on JSON…");
    }

    /// The marked-readings entries sit under Replay…, greyed out until a
    /// marker is on what Export… saves; Down then reaches them.
    #[test]
    fn the_marked_readings_entries_need_a_marker() {
        let mut run = MenuRun::new();
        let reading = dmm_lib::measurement::Measurement::test_fixture(
            dmm_lib::measurement::MeasuredValue::Normal(1.0),
            "V",
            dmm_lib::flags::StatusFlags::default(),
        );
        let mut reading = reading;
        reading.raw_payload = vec![0x02];
        run.app.capture.recording.push(&reading, 0);
        run.frame(1.0, vec![]);
        run.frame(1.0, vec![]);
        let arrow = run.node_rect("Export file type");

        run.click(arrow.center());
        assert!(run.shows_widget("Marked readings, CSV\u{2026}"));
        assert!(run.shows_widget("Marked readings, JSON\u{2026}"));
        run.key(Key::ArrowDown);
        run.key(Key::ArrowDown);
        let replay = run.focused_rect().expect("Down reached Replay…");
        run.key(Key::ArrowDown);
        assert_eq!(
            run.focused_rect(),
            Some(replay),
            "greyed out, the marked entries are no stop"
        );
        run.key(Key::Escape);

        run.app
            .markers
            .add(
                reading.timestamp,
                std::time::SystemTime::now(),
                "1.0 V".into(),
            )
            .expect("a new marker");
        run.frame(1.0, vec![]);
        run.click(arrow.center());
        for _ in 0..3 {
            run.key(Key::ArrowDown);
        }
        let marked_csv = run
            .focused_rect()
            .expect("Down reached the marked CSV entry");
        assert!(
            marked_csv.top() >= replay.bottom(),
            "below Replay…: {marked_csv:?}"
        );
    }

    /// An empty buffer names no meter yet, which is no reason to call its
    /// frames missing: Replay… stays enabled, and its click says there is
    /// nothing to save.
    #[test]
    fn an_empty_buffer_leaves_replay_enabled() {
        let mut run = MenuRun::new();
        run.app.capture.history_layout.device_id = None;
        run.frame(1.0, vec![]);
        run.frame(1.0, vec![]);
        let arrow = run.node_rect("Export file type");

        run.click(arrow.center());
        run.key(Key::ArrowDown);
        let json = run
            .focused_rect()
            .expect("Down keeps the focus in the menu");
        run.key(Key::ArrowDown);
        let after = run
            .focused_rect()
            .expect("Down keeps the focus in the menu");
        assert_ne!(after, json, "Down moved on to Replay…");
        assert!(matches!(
            run.app.prepare_export(ExportFormat::Replay),
            Err(ExportError::NoReadings | ExportError::NotConnected)
        ));
    }

    /// The arrow draws from the bundled fonts, not as a box.
    #[test]
    fn the_menu_arrow_has_a_glyph() {
        crate::app::test_support::assert_glyphs_drawn(
            egui::FontId::proportional(14.0),
            &[EXPORT_MENU_ARROW],
        );
    }

    /// A 1.234 V reading, as the drain hands the buffer one.
    fn reading() -> dmm_lib::measurement::Measurement {
        dmm_lib::measurement::Measurement::test_fixture(
            dmm_lib::measurement::MeasuredValue::Normal(1.234),
            "V",
            dmm_lib::flags::StatusFlags::default(),
        )
    }

    /// The line naming what Export… saves shows only while the graph's
    /// samples are what it would save; a recording shows its count and log.
    #[test]
    fn the_hint_shows_only_while_export_saves_the_graph() {
        let mut run = MenuRun::new();
        run.frame(1.0, vec![]);
        assert!(
            !run.tree
                .iter()
                .any(|(_, n)| n.value().is_some_and(|v| v.starts_with("No recording"))),
            "nothing to save, nothing to say"
        );

        for _ in 0..3 {
            run.app.capture.recording.push(&reading(), 0);
        }
        run.frame(1.0, vec![]);
        let l10n = crate::l10n::english();
        assert!(
            run.shows_text(&history_hint(&l10n, 3)),
            "{:?}",
            history_hint(&l10n, 3)
        );
        assert!(
            !run.shows_text("3 samples"),
            "the history has no counter of its own"
        );

        run.app.toggle_recording();
        run.app.capture.recording.push(&reading(), 0);
        run.app.toggle_recording();
        run.frame(1.0, vec![]);
        assert!(!run.shows_text(&history_hint(&l10n, 1)));
        assert!(run.shows_text("1 sample"));
    }

    /// The Mark button is the `N` key for a finger: it marks the reading on
    /// screen, and with no reading yet a click marks nothing and says so.
    #[test]
    fn the_mark_button_marks_the_reading_on_screen() {
        let mut run = MenuRun::new();
        run.frame(1.0, vec![]);
        let mark = run.node_rect("Mark").center();
        run.click(mark);
        assert!(run.app.markers.is_empty(), "no reading, nothing to mark");
        assert_eq!(
            run.app.toasts.latest().map(|t| t.message.as_str()),
            Some("No reading to mark yet")
        );

        run.app
            .deliver(crate::app::connection::DmmMessage::Measurement(reading()));
        run.frame(1.0, vec![]);
        let mark = run.node_rect("Mark").center();
        run.click(mark);
        assert_eq!(run.app.markers.iter().count(), 1);
    }

    #[test]
    fn the_hint_counts_one_sample_as_one() {
        let l10n = crate::l10n::english();
        assert_eq!(
            history_hint(&l10n, 1),
            "No recording. \"Export\u{2026}\" saves 1 sample from the graph. \
             \"Record\" captures across mode changes."
        );
        assert!(
            history_hint(&l10n, 1234)
                .starts_with("No recording. \"Export\u{2026}\" saves 1234 samples from"),
            "{}",
            history_hint(&l10n, 1234)
        );
    }

    /// The hover text names what the buttons save.
    #[test]
    fn the_export_tooltips_follow_the_buffer() {
        let ctx = crate::app::styled_context();
        let l10n = crate::l10n::english();
        let (label, arrow) =
            export_tooltips(&Keymap::defaults(false), &l10n, &ctx, BufferRole::History);
        assert!(label.contains("from the graph") && arrow.contains("from the graph"));
        let (label, arrow) =
            export_tooltips(&Keymap::defaults(false), &l10n, &ctx, BufferRole::Recording);
        assert!(label.contains("the recording") && arrow.contains("the recording"));
    }

    /// A stopped recording of `samples` readings, drawn once.
    fn run_with_stopped_recording(samples: usize) -> MenuRun {
        let mut run = MenuRun::new();
        run.app.toggle_recording();
        for _ in 0..samples {
            run.app.capture.recording.push(&reading(), 0);
        }
        run.app.toggle_recording();
        run.frame(1.0, vec![]);
        run.frame(1.0, vec![]);
        run
    }

    /// A pass in which the window is asked to close, as eframe runs one for
    /// a minimized or covered window: `App::logic` alone. What it asked of
    /// the window.
    fn close_frame(run: &mut MenuRun) -> Vec<egui::ViewportCommand> {
        let mut raw = egui::RawInput::default();
        raw.viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .events
            .push(egui::ViewportEvent::Close);
        let app = &mut run.app;
        let mut frame = eframe::Frame::_new_kittest();
        let out = run
            .ctx
            .run_logic(&raw, |ctx| eframe::App::logic(app, ctx, &mut frame));
        out.viewport_commands
            .get(&egui::ViewportId::ROOT)
            .cloned()
            .unwrap_or_default()
    }

    /// Closing the window with an unexported recording is held, the window
    /// brought forward and the prompt shown; a close asked again is held too.
    /// Cancel keeps the window; Discard and quit lets the next close through,
    /// once.
    #[test]
    fn closing_with_an_unexported_recording_asks_first() {
        let mut run = run_with_stopped_recording(3);
        let held = close_frame(&mut run);
        assert!(
            held.contains(&egui::ViewportCommand::CancelClose),
            "{held:?}"
        );
        assert!(
            held.contains(&egui::ViewportCommand::Minimized(false)),
            "{held:?}"
        );
        // The modal is laid out on its first frame and shown on the next.
        run.frame(0.1, vec![]);
        run.frame(0.1, vec![]);
        assert!(run.shows_widget("Discard and quit"));
        assert!(close_frame(&mut run).contains(&egui::ViewportCommand::CancelClose));

        run.frame(0.1, vec![]);
        run.click(run.node_rect("Cancel").center());
        assert_eq!(run.app.recording_panel.pending_discard, None);

        assert!(close_frame(&mut run).contains(&egui::ViewportCommand::CancelClose));
        run.frame(0.1, vec![]);
        run.frame(0.1, vec![]);
        run.click(run.node_rect("Discard and quit").center());
        assert!(run.app.recording_panel.quitting);
        assert!(
            !close_frame(&mut run).contains(&egui::ViewportCommand::CancelClose),
            "the close it asked for goes through"
        );
        assert!(!run.app.recording_panel.quitting, "once");
    }

    /// A close while another prompt is up is held and leaves that prompt to
    /// be answered: a picked file still waits to be imported.
    #[test]
    fn a_close_over_another_prompt_keeps_it() {
        let mut run = run_with_stopped_recording(3);
        run.app.toggle_recording();
        assert_eq!(
            run.app.recording_panel.pending_discard,
            Some(DiscardFor::Record)
        );
        assert!(close_frame(&mut run).contains(&egui::ViewportCommand::CancelClose));
        assert_eq!(
            run.app.recording_panel.pending_discard,
            Some(DiscardFor::Record)
        );
    }

    /// The go-ahead lasts one pass: a close the system never delivered
    /// leaves the next one asked about.
    #[test]
    fn a_quit_whose_close_never_came_asks_again() {
        let mut run = run_with_stopped_recording(3);
        close_frame(&mut run);
        run.frame(0.1, vec![]);
        run.frame(0.1, vec![]);
        run.click(run.node_rect("Discard and quit").center());
        let app = &mut run.app;
        let mut frame = eframe::Frame::_new_kittest();
        let _ = run.ctx.run_logic(&egui::RawInput::default(), |ctx| {
            eframe::App::logic(app, ctx, &mut frame)
        });
        run.app.capture.recording.push(&reading(), 0);
        assert!(close_frame(&mut run).contains(&egui::ViewportCommand::CancelClose));
    }

    /// An export landing while the quit prompt is up leaves nothing to lose:
    /// the prompt goes, and the window stays until closed again.
    #[test]
    fn an_export_under_the_quit_prompt_does_not_quit() {
        let mut run = run_with_stopped_recording(3);
        close_frame(&mut run);
        let recording = &mut run.app.capture.recording;
        recording.mark_exported(recording.epoch(), 3, Default::default());
        run.frame(0.1, vec![]);
        assert_eq!(run.app.recording_panel.pending_discard, None);
        assert!(!run.app.recording_panel.quitting);
    }

    /// With nothing a file doesn't hold, the window closes unasked.
    #[test]
    fn closing_with_everything_exported_asks_nothing() {
        let mut run = MenuRun::new();
        run.app.capture.recording.push(&reading(), 0);
        run.frame(1.0, vec![]);
        assert!(
            close_frame(&mut run).is_empty(),
            "the graph's history is not asked about"
        );
        assert_eq!(run.app.recording_panel.pending_discard, None);
    }

    /// Discard is offered only for a recording that has stopped and holds
    /// something: the history is the graph's, and a running recording is
    /// stopped first.
    #[test]
    fn discard_shows_only_for_a_stopped_recording() {
        let mut run = MenuRun::new();
        run.app.capture.recording.push(&reading(), 0);
        run.frame(1.0, vec![]);
        assert!(!run.shows_widget("Discard"), "not for the history");

        run.app.toggle_recording();
        run.app.capture.recording.push(&reading(), 0);
        run.frame(1.0, vec![]);
        assert!(!run.shows_widget("Discard"), "not while recording");

        run.app.toggle_recording();
        run.frame(1.0, vec![]);
        assert!(run.shows_widget("Discard"));
    }

    /// Discarding samples that reached no file and have left the graph asks
    /// first, as Record does; Cancel keeps them.
    #[test]
    fn discarding_an_unexported_recording_asks_first() {
        let mut run = run_with_stopped_recording(2);
        // Cleared since, so the graph no longer holds them.
        run.app.clear_session();
        run.click(run.node_rect("Discard").center());
        assert!(
            run.shows_text(
                "Discarding the recording will lose 2 samples that have left the graph."
            ),
            "the prompt says what is lost"
        );
        run.click(run.node_rect("Cancel").center());
        assert!(!run.shows_widget("Discard recording"), "the prompt closed");
        assert_eq!(
            run.app.capture.recording.recording_samples().len(),
            2,
            "Cancel keeps them"
        );

        run.click(run.node_rect("Discard").center());
        run.click(run.node_rect("Discard recording").center());
        assert_eq!(run.app.capture.recording.role(), BufferRole::History);
        assert_eq!(run.app.capture.recording.export_samples().len(), 0);
        assert_eq!(
            run.app.toasts.latest().map(|t| t.message.as_str()),
            Some("Recording discarded")
        );
        assert!(!run.shows_widget("Discard"), "nothing left to discard");
    }

    /// A recording the graph still holds goes without a prompt: Export…
    /// saves its samples as the graph's, and the toast says so.
    #[test]
    fn discarding_a_recording_the_graph_holds_does_not_ask() {
        let mut run = run_with_stopped_recording(2);
        run.click(run.node_rect("Discard").center());
        assert!(!run.shows_widget("Discard recording"), "no prompt");
        assert_eq!(run.app.capture.recording.role(), BufferRole::History);
        assert_eq!(run.app.capture.recording.export_samples().len(), 2);
        assert_eq!(
            run.app.toasts.latest().map(|t| t.message.as_str()),
            Some("Recording discarded. \"Export\u{2026}\" saves the graph's 2 samples.")
        );
    }

    /// A file of the marked readings landing while the prompt is up answers
    /// it when only markers were at risk; with samples no file holds, the
    /// prompt stays and asks about those alone.
    #[test]
    fn a_marked_export_answers_the_prompt_for_the_markers() {
        for samples_saved in [true, false] {
            let mut run = run_with_stopped_recording(2);
            let epoch = run.app.capture.recording.epoch();
            if samples_saved {
                let recording = &mut run.app.capture.recording;
                recording.mark_exported(epoch, 2, Default::default());
            }
            mark_newest(&mut run);
            run.app.clear_session();
            run.click(run.node_rect("Discard").center());
            assert!(run.shows_widget("Discard recording"), "no prompt");

            let marked = run.app.capture.recording.marked(run.app.markers.iter());
            let keys = Recording::marker_keys(&marked);
            let recording = &mut run.app.capture.recording;
            recording.mark_markers_exported(epoch, keys);
            run.frame(0.1, vec![]);
            if samples_saved {
                assert_eq!(run.app.recording_panel.pending_discard, None);
            } else {
                assert!(run.shows_text(
                    "Discarding the recording will lose 2 samples that have left the graph."
                ));
            }
        }
    }

    /// An entry of the menu names the key its export was given, after what
    /// it saves, and an entry with none names none.
    #[test]
    fn the_export_menu_names_the_keys() {
        let mut run = MenuRun::new();
        run.app.settings.keybindings =
            [("export_json".to_owned(), vec!["Ctrl+J".to_owned()])].into();
        run.frame(1.0, vec![]);
        run.frame(1.0, vec![]);
        run.click(run.node_rect("Export file type").center());
        let hover = |label: &str| {
            run.tree
                .iter()
                .find(|(_, n)| n.label() == Some(label))
                .and_then(|(_, n)| n.description())
                .unwrap_or_else(|| panic!("{label} has no hover"))
        };
        assert_eq!(hover("CSV\u{2026}"), "One row per reading (Ctrl+E)");
        assert!(hover("JSON\u{2026}").ends_with("prints (Ctrl+J)"));
        assert_eq!(
            hover("Replay\u{2026}"),
            "A file dmm-gui --replay plays back as the meter"
        );
    }

    /// A recording already saved goes without a prompt, whatever the graph
    /// holds.
    #[test]
    fn discarding_an_exported_recording_does_not_ask() {
        let mut run = run_with_stopped_recording(2);
        run.app.clear_session();
        let epoch = run.app.capture.recording.epoch();
        run.app
            .capture
            .recording
            .mark_exported(epoch, 2, Default::default());
        run.click(run.node_rect("Discard").center());
        assert!(!run.shows_widget("Discard recording"), "no prompt");
        assert_eq!(run.app.capture.recording.role(), BufferRole::History);
    }

    /// Mark the newest buffered sample, as `N` does with it on screen.
    fn mark_newest(run: &mut MenuRun) {
        run.app.last_measurement = run
            .app
            .capture
            .recording
            .export_samples()
            .last()
            .map(|s| s.measurement.clone());
        run.app.add_marker(false);
        run.frame(1.0, vec![]);
    }

    /// A saved recording whose markers changed since, on readings that have
    /// left the graph, still asks, and says the markers are what it would
    /// lose.
    #[test]
    fn discarding_unsaved_markers_asks_first() {
        let mut run = run_with_stopped_recording(2);
        let epoch = run.app.capture.recording.epoch();
        run.app
            .capture
            .recording
            .mark_exported(epoch, 2, Default::default());
        mark_newest(&mut run);
        run.app.clear_session();
        run.click(run.node_rect("Discard").center());
        assert!(run.shows_text("Discard unexported markers?"));
        assert!(run.shows_text(
            "Discarding the recording will lose unsaved changes to 1 marker on readings that \
             have left the graph."
        ));
        run.click(run.node_rect("Discard recording").center());
        assert_eq!(run.app.capture.recording.role(), BufferRole::History);
    }

    /// The × at the end of a marker's row deletes that marker.
    #[test]
    fn the_cross_deletes_a_marker() {
        let mut run = run_with_stopped_recording(1);
        mark_newest(&mut run);
        assert!(run.shows_widget("Note for marker 1"));
        run.click(run.node_rect("Delete marker 1").center());
        assert!(run.app.markers.is_empty());
        assert!(!run.shows_widget("Note for marker 1"));
    }

    #[test]
    fn the_prompt_names_samples_and_markers_together() {
        let l10n = crate::l10n::english();
        assert_eq!(
            discard_prompt(&l10n, DiscardFor::Record, 94, 2),
            (
                "Discard unexported samples?".to_string(),
                "Starting a new recording will discard 94 unexported samples and unsaved \
                 changes to 2 markers. Markers stay on the graph while it holds their readings."
                    .to_string()
            )
        );
        assert_eq!(
            discard_prompt(&l10n, DiscardFor::Discard, 94, 2).1,
            "Discarding the recording will lose 94 samples that have left the graph, and \
             unsaved changes to 2 markers on them."
        );
    }

    /// The prompt's text as it was worded before it moved to Fluent: what the
    /// English messages are checked against.
    fn discard_prompt_before(
        action: DiscardFor,
        samples: usize,
        markers: usize,
    ) -> (&'static str, String) {
        let changes = format!(
            "unsaved changes to {markers} {}",
            if markers == 1 { "marker" } else { "markers" }
        );
        let samples_noun = noun(samples);
        let text = match action {
            DiscardFor::Record => {
                let lost = match (samples, markers) {
                    (0, _) => changes,
                    (n, 0) => format!("{n} unexported {samples_noun}"),
                    (n, _) => format!("{n} unexported {samples_noun} and {changes}"),
                };
                // Only the recording goes: its markers stay while the graph
                // holds their readings, and Export… saves them once it is
                // discarded.
                let stay = if markers > 0 {
                    " Markers stay on the graph while it holds their readings."
                } else {
                    ""
                };
                format!("Starting a new recording will discard {lost}.{stay}")
            }
            DiscardFor::Import => {
                let lost = match (samples, markers) {
                    (0, _) => changes,
                    (n, 0) => format!("{n} unexported {samples_noun}"),
                    (n, _) => format!("{n} unexported {samples_noun} and {changes}"),
                };
                format!("Importing replaces this session and will discard {lost}.")
            }
            DiscardFor::Connect => {
                let lost = match (samples, markers) {
                    (0, _) => changes,
                    (n, 0) => format!("{n} unexported {samples_noun}"),
                    (n, _) => format!("{n} unexported {samples_noun} and {changes}"),
                };
                format!("Connecting ends the imported session and will discard {lost}.")
            }
            DiscardFor::Quit => {
                let lost = match (samples, markers) {
                    (0, _) => changes,
                    (n, 0) => format!("{n} unexported {samples_noun}"),
                    (n, _) => format!("{n} unexported {samples_noun} and {changes}"),
                };
                format!("Quitting will discard {lost}.")
            }
            DiscardFor::Discard => {
                let lost = match (samples, markers) {
                    (0, _) => format!("{changes} on readings that have left the graph"),
                    (n, 0) => format!("{n} {samples_noun} that have left the graph"),
                    (n, _) => {
                        format!(
                            "{n} {samples_noun} that have left the graph, and {changes} on them"
                        )
                    }
                };
                format!("Discarding the recording will lose {lost}.")
            }
        };
        let heading = if samples == 0 {
            "Discard unexported markers?"
        } else {
            "Discard unexported samples?"
        };
        (heading, text)
    }

    fn noun(n: usize) -> &'static str {
        if n == 1 { "sample" } else { "samples" }
    }

    /// Every variant of the prompt reads in English as it did when the code
    /// glued it together, but for one sample in the Discard prompt, which
    /// now "has" left the graph, with markers "on it".
    #[test]
    fn every_prompt_reads_as_before() {
        let l10n = crate::l10n::english();
        for action in [
            DiscardFor::Record,
            DiscardFor::Discard,
            DiscardFor::Import,
            DiscardFor::Connect,
            DiscardFor::Quit,
        ] {
            for samples in [0, 1, 2, 94] {
                for markers in [0, 1, 2, 7] {
                    if (samples, markers) == (0, 0) {
                        continue;
                    }
                    let (heading, text) = discard_prompt_before(action, samples, markers);
                    let text = if samples == 1 {
                        text.replace("1 sample that have", "1 sample that has")
                            .replace(" on them.", " on it.")
                    } else {
                        text
                    };
                    assert_eq!(
                        discard_prompt(&l10n, action, samples, markers),
                        (heading.to_string(), text),
                        "{action:?}, {samples} samples, {markers} markers"
                    );
                }
            }
        }
    }

    /// Three minutes of readings a second apart, on the graph and in the
    /// buffer — a recording with `record` — and a marker on the one at
    /// `marked` seconds, out of the default one-minute window.
    fn run_with_a_marker_at(marked: u64, record: bool) -> MenuRun {
        run_with_markers(181, &[marked], record)
    }

    /// `count` readings a second apart, on the graph and in the buffer — a
    /// recording with `record` — with a marker on those at `marked` seconds.
    fn run_with_markers(count: u64, marked: &[u64], record: bool) -> MenuRun {
        let mut run = MenuRun::new();
        if record {
            run.app.toggle_recording();
        }
        let t0 = Instant::now();
        for i in 0..count {
            push_reading(&mut run, t0 + std::time::Duration::from_secs(i));
            if marked.contains(&i) {
                run.app.add_marker(false);
            }
        }
        run.frame(1.0, vec![]);
        run.frame(1.0, vec![]);
        run
    }

    /// A reading taken at `at`, on the graph, in the buffer and on screen.
    fn push_reading(run: &mut MenuRun, at: Instant) {
        let mut m = reading();
        m.timestamp = at;
        m.wall_time = run.app.clock.wall_time_for(at);
        run.app.graph.push(1.234, m.timestamp, "DC V", "V", None);
        run.app.capture.recording.push(&m, 0);
        run.app.last_measurement = Some(m);
    }

    /// Whether the log drew the row of the sample taken at `at`.
    fn shows_sample(run: &MenuRun, at: Instant) -> bool {
        let sample = run
            .app
            .capture
            .recording
            .sample_at(at)
            .expect("a buffered sample");
        let time = dmm_shared::wall_time::local(sample.wall_time)
            .strftime("%H:%M:%S%.3f")
            .to_string();
        run.tree
            .iter()
            .any(|(_, n)| n.value().is_some_and(|v| v.starts_with(&time)))
    }

    /// The label of the widget holding the keyboard focus.
    fn focused_label(run: &MenuRun) -> Option<String> {
        let focus = run.focus?;
        run.tree
            .iter()
            .find(|(id, _)| *id == focus)
            .and_then(|(_, n)| n.label().map(str::to_string))
    }

    /// The log holds the whole recording, not only its last rows: Tab
    /// reaches a marker far above the ones in view and brings it, with the
    /// samples around it, into view.
    #[test]
    fn tab_reaches_a_marker_at_the_start_of_a_long_recording() {
        let mut run = run_with_markers(2_000, &[10], true);
        let t0 = run
            .app
            .capture
            .recording
            .recording_samples()
            .next()
            .expect("samples")
            .measurement
            .timestamp;
        let at = |i: u64| t0 + std::time::Duration::from_secs(i);
        assert!(shows_sample(&run, at(1_999)), "following the newest row");
        assert!(!shows_sample(&run, at(9)), "the start is out of view");
        for _ in 0..10 {
            if focused_label(&run).as_deref() == Some("Show marker 1 on the graph") {
                break;
            }
            run.key(Key::Tab);
        }
        assert_eq!(
            focused_label(&run).as_deref(),
            Some("Show marker 1 on the graph")
        );
        run.frame(1.0, vec![]);
        run.frame(1.0, vec![]);
        assert!(shows_sample(&run, at(9)), "the rows around it are drawn");
        let tag = run.node_rect("Show marker 1 on the graph");
        assert!(
            tag.top() >= 0.0 && tag.bottom() <= 400.0,
            "in view: {tag:?}"
        );
    }

    /// Readings that arrive together are all drawn in the frame they arrive
    /// in, while the log follows its newest row — and so are the rows on
    /// screen, which that frame still shows before it moves down to them.
    #[test]
    fn the_newest_rows_are_drawn_as_they_arrive() {
        let mut run = run_with_markers(300, &[], true);
        let times: Vec<Instant> = run
            .app
            .capture
            .recording
            .recording_samples()
            .map(|s| s.measurement.timestamp)
            .collect();
        let on_screen: Vec<Instant> = times
            .iter()
            .copied()
            .filter(|&at| shows_sample(&run, at))
            .collect();
        let last = *times.last().expect("samples");
        let new: Vec<Instant> = (1..=3)
            .map(|i| last + std::time::Duration::from_secs(i))
            .collect();
        for &at in &new {
            push_reading(&mut run, at);
        }
        run.frame(1.0, vec![]);
        for at in new {
            assert!(shows_sample(&run, at));
        }
        // The first is the row of margin above the view.
        for &at in &on_screen[1..] {
            assert!(shows_sample(&run, at), "a row on screen went blank");
        }
    }

    /// Readings that came in while the log wasn't drawn — big meter mode, or
    /// the panel off — cost the frame it comes back in a screenful of rows,
    /// not one row each.
    #[test]
    fn readings_that_arrive_unseen_cost_a_screenful() {
        let mut run = run_with_markers(300, &[], true);
        let last = run
            .app
            .capture
            .recording
            .recording_samples()
            .last()
            .expect("samples");
        let last = last.measurement.timestamp;
        for i in 1..=2_000 {
            push_reading(&mut run, last + std::time::Duration::from_secs(i));
        }
        run.frame(1.0, vec![]);
        let rows = run
            .tree
            .iter()
            .filter(|(_, n)| n.value().is_some_and(|v| v.contains(" V")))
            .count();
        assert!(rows < 100, "{rows} rows drawn");
        let newest = run
            .app
            .capture
            .recording
            .recording_samples()
            .last()
            .expect("samples");
        assert!(shows_sample(&run, newest.measurement.timestamp));
    }

    /// A marker's × keeps the focus while the log scrolls under it: its row
    /// keeps its id whichever rows are drawn before it.
    #[test]
    fn a_focused_cross_keeps_the_focus_as_the_log_scrolls() {
        let mut run = run_with_markers(300, &[290], true);
        for _ in 0..12 {
            if focused_label(&run).as_deref() == Some("Delete marker 1") {
                break;
            }
            run.key(Key::Tab);
        }
        assert_eq!(focused_label(&run).as_deref(), Some("Delete marker 1"));
        let over_log = run.node_rect("Note for marker 1").center();
        for delta in [-4.0, 4.0] {
            for _ in 0..30 {
                let wheel = egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, delta),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Wheel,
                    modifiers: Modifiers::NONE,
                };
                run.frame(0.1, vec![egui::Event::PointerMoved(over_log), wheel]);
            }
            assert_eq!(focused_label(&run).as_deref(), Some("Delete marker 1"));
        }
    }

    /// A marked row is as tall as any other: its number, note and × are sized
    /// to the log's line, so the rows keep one pitch.
    #[test]
    fn a_marked_row_keeps_the_log_line_pitch() {
        let run = run_with_a_marker_at(178, true);
        let mut tops: Vec<f32> = run
            .tree
            .iter()
            .filter(|(_, n)| n.value().is_some_and(|v| v.contains(" V")))
            .filter_map(|(_, n)| n.bounds())
            .map(|b| to_rect(b).top())
            .collect();
        tops.sort_by(f32::total_cmp);
        tops.dedup();
        assert!(tops.len() > 5, "the log shows rows: {tops:?}");
        let pitch = tops[1] - tops[0];
        for pair in tops.windows(2) {
            assert!(
                (pair[1] - pair[0] - pitch).abs() < 0.5,
                "rows {pitch} apart, not {}: {tops:?}",
                pair[1] - pair[0]
            );
        }
    }

    /// In a log too narrow for a reading's line, the line is cut short
    /// rather than wrapped into the row below.
    #[test]
    fn a_narrow_log_keeps_one_line_per_row() {
        let mut run = MenuRun::new();
        run.app.toggle_recording();
        let t0 = Instant::now();
        for i in 0..50 {
            let mut m = reading();
            m.timestamp = t0 + std::time::Duration::from_secs(i);
            m.wall_time = run.app.clock.wall_time_for(m.timestamp);
            // Sub-values long enough to need three lines at this width.
            m.aux_values = ["Max", "Min", "Average", "Peak Max", "Peak Min"]
                .into_iter()
                .map(|label| dmm_lib::measurement::AuxValue {
                    label: label.into(),
                    value: dmm_lib::measurement::MeasuredValue::Normal(1.234),
                    unit: "".into(),
                    display_raw: Some("1.234".into()),
                    elapsed_secs: None,
                })
                .collect();
            run.app.capture.recording.push(&m, 0);
        }
        run.width = 300.0;
        run.frame(1.0, vec![]);
        run.frame(1.0, vec![]);
        let mut rows: Vec<Rect> = run
            .tree
            .iter()
            .filter(|(_, n)| n.value().is_some_and(|v| v.contains(':')))
            .filter_map(|(_, n)| n.bounds())
            .map(to_rect)
            .collect();
        rows.sort_by(|a, b| a.top().total_cmp(&b.top()));
        // A label and its text run share a rect.
        rows.dedup();
        assert!(rows.len() > 3, "{rows:?}");
        for pair in rows.windows(2) {
            assert!(pair[0].bottom() <= pair[1].top(), "rows overlap: {pair:?}");
        }
    }

    /// The marker column lines up on every row: a marker placed before
    /// Record, whose row says so, and one on a recorded sample.
    #[test]
    fn the_marker_column_lines_up() {
        let mut run = MenuRun::new();
        let t0 = Instant::now();
        let mark = |run: &mut MenuRun, i: u64| {
            let mut m = reading();
            m.timestamp = t0 + std::time::Duration::from_secs(i);
            m.wall_time = run.app.clock.wall_time_for(m.timestamp);
            run.app.graph.push(1.234, m.timestamp, "DC V", "V", None);
            run.app.capture.recording.push(&m, 0);
            if i % 4 == 2 {
                run.app.last_measurement = Some(m);
                run.app.add_marker(false);
            }
        };
        for i in 0..4 {
            mark(&mut run, i);
        }
        run.app.toggle_recording();
        for i in 4..8 {
            mark(&mut run, i);
        }
        run.frame(1.0, vec![]);
        run.frame(1.0, vec![]);
        for what in ["Note for marker {}", "Delete marker {}"] {
            let [before, recorded] =
                [1, 2].map(|n| run.node_rect(&what.replace("{}", &n.to_string())));
            assert!(
                (before.left() - recorded.left()).abs() < 0.5,
                "{what}: {before:?} and {recorded:?}"
            );
        }
        assert!(run.shows_text("not in the recording"), "marker 1 says so");
        // And the × stays clear of the floating scroll bar at the right.
        let bar = egui::Style::default().spacing.scroll.bar_width;
        let cross = run.node_rect("Delete marker 1");
        assert!(cross.right() + bar <= 800.0, "{cross:?}");
    }

    /// In a narrow log a marker's row is two lines, whatever it says of its
    /// reading: the reading with its tag beside it, then the controls, none
    /// of them reaching into the row below.
    #[test]
    fn a_narrow_marker_row_keeps_its_tag_on_the_reading_line() {
        let mut run = MenuRun::new();
        let t0 = Instant::now();
        // Two markers before Record, whose rows say so.
        for i in 0..4 {
            let mut m = reading();
            m.timestamp = t0 + std::time::Duration::from_secs(i);
            m.wall_time = run.app.clock.wall_time_for(m.timestamp);
            run.app.graph.push(1.234, m.timestamp, "DC V", "V", None);
            run.app.last_measurement = Some(m);
            if i % 2 == 1 {
                run.app.add_marker(false);
            }
        }
        run.app.toggle_recording();
        run.width = 400.0;
        run.frame(1.0, vec![]);
        run.frame(1.0, vec![]);

        let rects = |pred: &dyn Fn(&egui::accesskit::Node) -> bool| -> Vec<Rect> {
            let mut rects: Vec<Rect> = run
                .tree
                .iter()
                .filter(|(_, n)| pred(n))
                .filter_map(|(_, n)| n.bounds())
                .map(to_rect)
                .collect();
            rects.sort_by(|a, b| a.top().total_cmp(&b.top()));
            // A label and its text run share a line.
            rects.dedup_by(|a, b| a.top() == b.top());
            rects
        };
        let readings = rects(&|n| n.value().is_some_and(|v| v.contains(':')));
        let tags = rects(&|n| n.value() == Some("not in the recording"));
        let notes = [1, 2].map(|n| run.node_rect(&format!("Note for marker {n}")));
        assert_eq!(
            (readings.len(), tags.len()),
            (2, 2),
            "{readings:?} {tags:?}"
        );
        for i in 0..2 {
            assert!(
                readings[i].y_range().contains(tags[i].center().y),
                "the tag beside its reading: {:?} and {:?}",
                readings[i],
                tags[i]
            );
            assert!(
                readings[i].bottom() <= notes[i].top(),
                "the controls under the reading: {:?} and {:?}",
                readings[i],
                notes[i]
            );
        }
        assert!(
            notes[0].bottom() <= readings[1].top(),
            "the first row clear of the second: {:?} and {:?}",
            notes[0],
            readings[1]
        );
    }

    /// Where the log drew the row of the sample taken at `at`.
    fn sample_rect(run: &MenuRun, at: Instant) -> Rect {
        let sample = run
            .app
            .capture
            .recording
            .sample_at(at)
            .expect("a buffered sample");
        let time = dmm_shared::wall_time::local(sample.wall_time)
            .strftime("%H:%M:%S%.3f")
            .to_string();
        node_rect(&run.tree, |n| {
            n.value().is_some_and(|v| v.starts_with(&time))
        })
        .expect("the row is drawn")
    }

    /// Hovering a sample's row offers a marker; clicking it marks that
    /// sample and puts the cursor in its note.
    #[test]
    fn a_hovered_row_offers_a_marker() {
        let mut run = run_with_markers(300, &[], true);
        let sample = run
            .app
            .capture
            .recording
            .recording_samples()
            .nth(295)
            .expect("samples");
        let at = sample.measurement.timestamp;
        let time = dmm_shared::wall_time::local(sample.wall_time)
            .strftime("%H:%M:%S%.3f")
            .to_string();
        let add = format!("Add a marker at {time}");
        assert!(!run.shows_widget(&add), "only on a hovered row");
        let row = sample_rect(&run, at);
        run.frame(1.0, vec![egui::Event::PointerMoved(row.center())]);
        run.frame(1.0, vec![egui::Event::PointerMoved(row.center())]);
        let plus = run.node_rect(&add);
        run.click(plus.center());
        let marker = run.app.markers.iter().next().expect("a marker");
        assert_eq!(marker.at, at, "on the row clicked");
        assert_eq!(focused_label(&run).as_deref(), Some("Note for marker 1"));
    }

    /// A marked row has its marker's tag, and offers no other.
    #[test]
    fn a_marked_row_offers_no_marker() {
        let mut run = run_with_markers(300, &[295], true);
        let sample = run
            .app
            .capture
            .recording
            .recording_samples()
            .nth(295)
            .expect("samples");
        let (at, time) = (
            sample.measurement.timestamp,
            dmm_shared::wall_time::local(sample.wall_time)
                .strftime("%H:%M:%S%.3f")
                .to_string(),
        );
        let row = sample_rect(&run, at);
        run.frame(1.0, vec![egui::Event::PointerMoved(row.center())]);
        run.frame(1.0, vec![egui::Event::PointerMoved(row.center())]);
        assert!(!run.shows_widget(&format!("Add a marker at {time}")));
    }

    /// Sample `n` of `run`'s recording: when it was taken, and the name of
    /// the tag that marks it.
    fn row_at(run: &MenuRun, n: usize) -> (Instant, String) {
        let sample = run
            .app
            .capture
            .recording
            .recording_samples()
            .nth(n)
            .expect("samples");
        let time = dmm_shared::wall_time::local(sample.wall_time)
            .strftime("%H:%M:%S%.3f")
            .to_string();
        (
            sample.measurement.timestamp,
            format!("Add a marker at {time}"),
        )
    }

    /// A finger put down at `pos` and lifted, then a frame to settle.
    fn tap(run: &mut MenuRun, pos: Pos2) {
        run.frame(0.05, finger_down(pos));
        run.frame(0.05, finger_up(pos));
        run.frame(0.05, vec![]);
    }

    /// A finger has no hover to bring a row's tag up: its tap selects the
    /// row, which keeps the tag, and a second tap marks it and puts the
    /// cursor in its note.
    #[test]
    fn a_tapped_row_keeps_its_tag_and_a_second_tap_marks_it() {
        let mut run = run_with_markers(300, &[], true);
        let (at, add) = row_at(&run, 295);
        let row = sample_rect(&run, at);
        tap(&mut run, row.center());
        assert!(
            run.shows_widget(&add),
            "the tag stays once the finger lifts"
        );
        assert!(run.app.markers.is_empty(), "the first tap only selects");
        let row = sample_rect(&run, at);
        tap(&mut run, row.center());
        let marker = run.app.markers.iter().next().expect("a marker");
        assert_eq!(marker.at, at, "on the row tapped");
        assert_eq!(focused_label(&run).as_deref(), Some("Note for marker 1"));
    }

    /// A mouse's click on a row's line is the text's: it selects nothing,
    /// and the tag shows only under the pointer, as before.
    #[test]
    fn a_clicked_row_is_not_selected() {
        let mut run = run_with_markers(300, &[], true);
        let (at, add) = row_at(&run, 295);
        run.click(sample_rect(&run, at).center());
        assert!(run.shows_widget(&add), "under the pointer");
        run.frame(1.0, vec![egui::Event::PointerGone]);
        run.frame(1.0, vec![]);
        assert!(!run.shows_widget(&add), "gone with the pointer");
        assert!(run.app.markers.is_empty());
    }

    /// A long press on a row opens a menu above the finger whose entry marks
    /// the row; a right-click opens it too, and Escape closes it, leaving
    /// nothing selected.
    #[test]
    fn a_long_press_or_a_right_click_opens_a_row_menu() {
        let mut run = run_with_markers(300, &[], true);
        let (at, _) = row_at(&run, 295);
        let row = sample_rect(&run, at).center();
        run.frame(0.05, finger_down(row));
        for _ in 0..10 {
            run.frame(0.1, vec![]);
        }
        run.frame(0.05, finger_up(row));
        run.frame(0.05, vec![]);
        let time = row_at(&run, 295).1.replace("Add a marker at ", "");
        let mark = format!("Mark the reading at {time}");
        let entry = run.node_rect(&mark);
        assert!(entry.bottom() <= row.y, "above the finger");
        assert_eq!(focused_label(&run).as_deref(), Some(mark.as_str()));
        assert!(
            run.app.markers.is_empty(),
            "a long press only opens the menu"
        );
        tap(&mut run, entry.center());
        let marker = run.app.markers.iter().next().expect("a marker");
        assert_eq!(marker.at, at, "on the row pressed");

        let mut run = run_with_markers(300, &[], true);
        let (at, add) = row_at(&run, 295);
        let time = add.replace("Add a marker at ", "");
        let row = sample_rect(&run, at).center();
        let [moved, pressed, released] = click_frames(row, egui::PointerButton::Secondary);
        run.frame(1.0, moved);
        run.frame(1.0, pressed);
        run.frame(0.1, released);
        run.frame(1.0, vec![]);
        let mark = format!("Mark the reading at {time}");
        assert!(run.shows_widget(&mark), "open from a right-click");
        assert_eq!(focused_label(&run).as_deref(), Some(mark.as_str()));
        run.key(Key::Escape);
        assert!(!run.shows_widget(&mark), "closed by Escape");
        assert_eq!(run.app.marker_list.selected(), None);
        assert!(run.app.markers.is_empty());
    }

    /// A long press held on a row for its menu.
    fn long_press(run: &mut MenuRun, pos: Pos2) {
        run.frame(0.05, finger_down(pos));
        for _ in 0..10 {
            run.frame(0.1, vec![]);
        }
        run.frame(0.05, finger_up(pos));
        run.frame(0.05, vec![]);
    }

    /// A tap on the row whose menu is open closes the menu, marking nothing.
    #[test]
    fn a_tap_on_a_menus_row_only_closes_it() {
        let mut run = run_with_markers(300, &[], true);
        let (at, add) = row_at(&run, 295);
        let mark = format!(
            "Mark the reading at {}",
            add.replace("Add a marker at ", "")
        );
        let row = sample_rect(&run, at).center();
        long_press(&mut run, row);
        assert!(run.shows_widget(&mark), "open");
        tap(&mut run, row);
        assert!(!run.shows_widget(&mark), "closed");
        assert!(run.app.markers.is_empty(), "nothing marked");
        assert_eq!(run.app.marker_list.selected(), None);
    }

    /// A second row's menu, opened while the first one's is, selects the
    /// second row.
    #[test]
    fn a_second_rows_menu_selects_its_row() {
        let mut run = run_with_markers(300, &[], true);
        let (first, _) = row_at(&run, 290);
        let (second, _) = row_at(&run, 295);
        let right_click = |run: &mut MenuRun, pos| {
            let [moved, pressed, released] = click_frames(pos, egui::PointerButton::Secondary);
            run.frame(1.0, moved);
            run.frame(1.0, pressed);
            run.frame(0.1, released);
            run.frame(1.0, vec![]);
        };
        let pos = sample_rect(&run, first).center();
        right_click(&mut run, pos);
        assert_eq!(run.app.marker_list.selected(), Some(first));
        let pos = sample_rect(&run, second).center();
        right_click(&mut run, pos);
        assert_eq!(run.app.marker_list.selected(), Some(second));
    }

    /// A finger's drag of the log while it is on its way back to its newest
    /// row, after a note, leaves it where the finger left it.
    #[test]
    fn a_drag_after_a_note_stays_where_it_was_dragged() {
        let mut run = run_with_markers(300, &[], true);
        let (at, _) = row_at(&run, 295);
        let row = sample_rect(&run, at);
        tap(&mut run, row.center());
        tap(&mut run, row.center());
        assert_eq!(focused_label(&run).as_deref(), Some("Note for marker 1"));
        let t0 = run
            .app
            .last_measurement
            .as_ref()
            .expect("a reading")
            .timestamp;
        for i in 1..=10 {
            push_reading(&mut run, t0 + std::time::Duration::from_secs(i));
            run.frame(0.1, vec![]);
        }
        // A reading every frame from here, as a phone draws one a reading:
        // the log stays short of its end, on its way back, as a finger
        // drags it down to earlier rows.
        let mut next = 11;
        let mut frame = |run: &mut MenuRun, events| {
            push_reading(run, t0 + std::time::Duration::from_secs(next));
            next += 1;
            run.frame(0.05, events);
        };
        frame(&mut run, key_tap(Key::Enter));
        let start = row.center();
        frame(&mut run, finger_down(start));
        for step in 1..=10 {
            let pos = start + vec2(0.0, 12.0 * step as f32);
            frame(
                &mut run,
                vec![
                    egui::Event::Touch {
                        device_id: egui::TouchDeviceId(0),
                        id: egui::TouchId(0),
                        phase: egui::TouchPhase::Move,
                        pos,
                        force: None,
                    },
                    egui::Event::PointerMoved(pos),
                ],
            );
        }
        run.frame(0.05, finger_up(start + vec2(0.0, 120.0)));
        for _ in 0..20 {
            run.frame(0.05, vec![]);
        }
        assert!(!run.app.marker_list.following(), "where the finger left it");
    }

    /// A row tapped while a note is being written stays under the finger:
    /// the log's return to its newest row, owed as the note ends, waits for
    /// the selection's end.
    #[test]
    fn a_row_tapped_from_a_note_stays_put() {
        let mut run = run_with_markers(300, &[], true);
        let (at, _) = row_at(&run, 295);
        let row = sample_rect(&run, at);
        tap(&mut run, row.center());
        tap(&mut run, row.center());
        assert_eq!(focused_label(&run).as_deref(), Some("Note for marker 1"));
        let t0 = run
            .app
            .last_measurement
            .as_ref()
            .expect("a reading")
            .timestamp;
        let mut next = 0;
        let mut readings = |run: &mut MenuRun, count| {
            for _ in 0..count {
                next += 1;
                push_reading(run, t0 + std::time::Duration::from_secs(next));
                run.frame(0.1, vec![]);
            }
        };
        readings(&mut run, 5);
        let (other, _) = row_at(&run, 290);
        let pos = sample_rect(&run, other).center();
        tap(&mut run, pos);
        assert_eq!(run.app.marker_list.selected(), Some(other));
        readings(&mut run, 10);
        assert!(shows_sample(&run, other), "the selected row still in view");
        assert!(!run.app.marker_list.following(), "held");
        let elsewhere = Pos2::new(run.width - 4.0, 4.0);
        tap(&mut run, elsewhere);
        assert_eq!(run.app.marker_list.selected(), None, "ended by the tap");
        readings(&mut run, 3);
        assert!(run.app.marker_list.following(), "following again");
    }

    /// The log holds still under a selected row while readings arrive, and
    /// follows the newest ones again once a tap elsewhere ends the selection.
    #[test]
    fn the_log_holds_still_under_a_selected_row() {
        let mut run = run_with_markers(300, &[], true);
        let (at, _) = row_at(&run, 295);
        assert!(run.app.marker_list.following(), "following before");
        let row = sample_rect(&run, at);
        tap(&mut run, row.center());
        let t0 = run
            .app
            .last_measurement
            .as_ref()
            .expect("a reading")
            .timestamp;
        for i in 1..=20 {
            push_reading(&mut run, t0 + std::time::Duration::from_secs(i));
            run.frame(0.1, vec![]);
        }
        assert!(!run.app.marker_list.following(), "held");
        assert!(
            run.shows_widget(&row_at(&run, 295).1),
            "the row still in view"
        );
        let elsewhere = Pos2::new(run.width - 4.0, 4.0);
        tap(&mut run, elsewhere);
        assert_eq!(run.app.marker_list.selected(), None, "ended by the tap");
        run.frame(0.1, vec![]);
        run.frame(0.1, vec![]);
        assert!(run.app.marker_list.following(), "following again");
    }

    /// A finger's press holds the log still: readings arriving while it is
    /// down slide no other row under it, so the row selected is the one it
    /// pressed, where it pressed it.
    #[test]
    fn a_pressed_row_stays_under_the_finger() {
        let mut run = run_with_markers(300, &[], true);
        let (at, _) = row_at(&run, 295);
        let row = sample_rect(&run, at);
        let t0 = run
            .app
            .last_measurement
            .as_ref()
            .expect("a reading")
            .timestamp;
        run.frame(0.05, finger_down(row.center()));
        for i in 1..=3 {
            push_reading(&mut run, t0 + std::time::Duration::from_secs(i));
            run.frame(0.05, vec![]);
        }
        run.frame(0.05, finger_up(row.center()));
        run.frame(0.05, vec![]);
        assert_eq!(run.app.marker_list.selected(), Some(at));
        assert_eq!(sample_rect(&run, at), row, "still under the finger");
    }

    /// A quick tap, down and up within one frame as a phone can report it,
    /// holds the log where it was on screen: the row tapped stays under the
    /// finger for the second tap, though the frame on screen had taken a
    /// reading the log had yet to move on to.
    #[test]
    fn a_quick_tap_leaves_its_row_under_the_finger() {
        let mut run = run_with_markers(300, &[], true);
        let (at, _) = row_at(&run, 295);
        let t0 = run
            .app
            .last_measurement
            .as_ref()
            .expect("a reading")
            .timestamp;
        // The frame on screen as the finger lands took a reading: it was
        // drawn before the log moved on to its newest row.
        push_reading(&mut run, t0 + std::time::Duration::from_secs(1));
        run.frame(0.05, vec![]);
        let row = sample_rect(&run, at);
        let mut both = finger_down(row.center());
        both.extend(finger_up(row.center()));
        run.frame(0.05, both);
        run.frame(0.05, vec![]);
        assert_eq!(run.app.marker_list.selected(), Some(at));
        assert_eq!(sample_rect(&run, at), row, "still under the finger");
    }

    /// A selected row marked by a second tap hands its hold to the note's
    /// edit: the log stays still while the note is written, and follows the
    /// newest readings again once it is done.
    #[test]
    fn the_log_follows_again_after_a_tapped_rows_note() {
        let mut run = run_with_markers(300, &[], true);
        let (at, _) = row_at(&run, 295);
        let row = sample_rect(&run, at);
        let t0 = run
            .app
            .last_measurement
            .as_ref()
            .expect("a reading")
            .timestamp;
        // A finger seen before, as on a phone: the line's text then gives a
        // finger's drag to the log, to scroll it.
        let elsewhere = Pos2::new(run.width - 4.0, 4.0);
        tap(&mut run, elsewhere);
        // A reading arrives while the finger is down: the press starts a
        // drag of the log, which stops it following before the tap is one.
        run.frame(0.05, finger_down(row.center()));
        push_reading(&mut run, t0 + std::time::Duration::from_millis(500));
        run.frame(0.05, vec![]);
        run.frame(0.05, finger_up(row.center()));
        run.frame(0.05, vec![]);
        let mut next = 1;
        let mut readings = |run: &mut MenuRun, n: u64| {
            for _ in 0..n {
                push_reading(run, t0 + std::time::Duration::from_secs(next));
                next += 1;
                run.frame(0.1, vec![]);
            }
        };
        readings(&mut run, 10);
        let row = sample_rect(&run, at);
        tap(&mut run, row.center());
        assert_eq!(focused_label(&run).as_deref(), Some("Note for marker 1"));
        readings(&mut run, 10);
        assert!(
            !run.app.marker_list.following(),
            "held while the note is written"
        );
        run.key(Key::Enter);
        readings(&mut run, 3);
        assert!(run.app.marker_list.following(), "following again");
    }

    /// N places no marker under the discard prompt: the prompt would be
    /// asking about something that changed behind it.
    #[test]
    fn n_waits_for_the_discard_prompt() {
        let mut run = run_with_stopped_recording(2);
        // Cleared since, so Discard has samples to ask about.
        run.app.clear_session();
        run.app.last_measurement = run
            .app
            .capture
            .recording
            .export_samples()
            .last()
            .map(|s| s.measurement.clone());
        run.click(run.node_rect("Discard").center());
        assert!(run.shows_widget("Discard recording"), "the prompt is up");
        run.key(Key::N);
        assert!(run.app.markers.is_empty());
    }

    /// The keys that act on the session wait for the discard prompt too:
    /// Ctrl+R would swap its question for Record's, Ctrl+L clear behind it.
    #[test]
    fn session_keys_wait_for_the_discard_prompt() {
        let mut run = run_with_stopped_recording(2);
        // Cleared since, so Discard has samples to ask about.
        run.app.clear_session();
        run.app.connection.state = crate::app::ConnectionState::Connected;
        run.click(run.node_rect("Discard").center());
        assert_eq!(
            run.app.recording_panel.pending_discard,
            Some(DiscardFor::Discard)
        );
        for key in [Key::R, Key::L, Key::O] {
            run.frame(1.0, key_tap_with(key, egui::Modifiers::COMMAND));
            run.frame(1.0, vec![]);
            assert_eq!(
                run.app.recording_panel.pending_discard,
                Some(DiscardFor::Discard),
                "{key:?}"
            );
            assert_eq!(
                run.app.connection.state,
                crate::app::ConnectionState::Connected,
                "{key:?}"
            );
        }
        assert!(!run.app.capture.recording.is_active());
        assert_eq!(run.app.capture.recording.recording_samples().len(), 2);
    }

    /// The marker's number is a button: pressing it brings the marker into
    /// view.
    #[test]
    fn the_number_shows_its_marker_on_the_graph() {
        let mut run = run_with_a_marker_at(20, false);
        assert!(!run.app.graph.is_view_zoomed(), "live");
        run.click(run.node_rect("Show marker 1 on the graph").center());
        assert!(run.app.graph.is_view_zoomed(), "scrolled back to it");
    }

    /// Tab walks through a row, the number and the note included, without
    /// moving the graph.
    #[test]
    fn tabbing_through_a_row_leaves_the_graph_alone() {
        let mut run = run_with_a_marker_at(20, false);
        let number = run.node_rect("Show marker 1 on the graph");
        let note = run.node_rect("Note for marker 1");
        let mut stops = Vec::new();
        for _ in 0..7 {
            run.key(Key::Tab);
            if let Some(r) = run.focused_rect() {
                stops.push(r.center());
            }
        }
        assert!(stops.iter().any(|p| (*p - number.center()).length() < 1.0));
        assert!(stops.iter().any(|p| (*p - note.center()).length() < 1.0));
        assert!(!run.app.graph.is_view_zoomed(), "tabbing moves nothing");
    }

    /// Clicking into a note brings its marker into view; the keystrokes
    /// after leave the view to the user.
    #[test]
    fn clicking_a_note_shows_its_marker_once() {
        let mut run = run_with_a_marker_at(20, false);
        run.click(run.node_rect("Note for marker 1").center());
        assert!(run.app.graph.is_view_zoomed());
        run.app.graph.reset_view();
        run.frame(1.0, vec![egui::Event::Text("fan".into())]);
        assert!(
            !run.app.graph.is_view_zoomed(),
            "back in live, and left there"
        );
    }

    /// Ctrl+R and N in one frame: the prompt Ctrl+R asks for is not on
    /// screen yet, and N still waits for it.
    #[test]
    fn n_waits_for_a_prompt_asked_for_in_the_same_frame() {
        let mut run = run_with_stopped_recording(2);
        // Ctrl+R only answers while connected.
        run.app.connection.state = crate::app::ConnectionState::Connected;
        run.app.last_measurement = run
            .app
            .capture
            .recording
            .export_samples()
            .last()
            .map(|s| s.measurement.clone());
        let press = |key, modifiers| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        run.frame(
            1.0,
            vec![
                press(Key::R, Modifiers::COMMAND),
                press(Key::N, Modifiers::NONE),
            ],
        );
        assert!(run.app.recording_panel.pending_discard.is_some());
        assert!(run.app.markers.is_empty());
    }

    /// A recording keeps a marker the graph has dropped: its row says so, and
    /// its number, with nothing to show, is greyed.
    #[test]
    fn a_marker_off_the_graph_says_so() {
        let mut run = run_with_a_marker_at(20, true);
        assert!(!run.shows_text("not on the graph"));
        run.app.graph.clear();
        run.frame(1.0, vec![]);
        run.frame(1.0, vec![]);
        assert!(run.shows_text("not on the graph"));
        let show = run
            .tree
            .iter()
            .find(|(_, n)| n.label() == Some("Show marker 1 on the graph"))
            .map(|(_, n)| n.is_disabled());
        assert_eq!(show, Some(true), "nowhere left to show it");
    }

    /// Record over an unexported recording still asks in its own words.
    #[test]
    fn recording_over_an_unexported_recording_still_asks() {
        let mut run = run_with_stopped_recording(1);
        run.click(run.node_rect("\u{25CF} Record").center());
        assert!(run.shows_text("Starting a new recording will discard 1 unexported sample."));
        run.click(run.node_rect("Discard and record").center());
        assert!(run.app.capture.recording.is_active());
        assert_eq!(run.app.capture.recording.recording_samples().len(), 0);
    }

    /// A frame of a live log, a 60th of a second long, with a reading every
    /// sixth: a meter sending ten a second, at a display's frame rate.
    fn live_frame(run: &mut MenuRun, frame: &mut u64, t0: Instant, events: Vec<egui::Event>) {
        *frame += 1;
        if frame.is_multiple_of(6) {
            push_reading(run, t0 + std::time::Duration::from_millis(*frame * 100));
        }
        run.frame(1.0 / 60.0, events);
    }

    /// A live log, following, a second after its newest reading.
    fn live_log() -> (MenuRun, Instant) {
        let run = run_with_markers(300, &[], true);
        let t0 = run
            .app
            .last_measurement
            .as_ref()
            .expect("a reading")
            .timestamp
            + std::time::Duration::from_secs(1);
        (run, t0)
    }

    /// Wheeled back down to its end, a live log follows its newest rows
    /// again: the end of each wheel step, which egui spreads over the next
    /// frames, leaves it there as readings arrive.
    #[test]
    fn a_log_wheeled_back_to_its_end_follows_again() {
        for source in [
            egui::MouseWheelSource::Wheel,
            egui::MouseWheelSource::Trackpad,
        ] {
            let (mut run, t0) = live_log();
            let mut n = 0;
            let (at, _) = row_at(&run, 295);
            let over = sample_rect(&run, at).center();
            let hover = || vec![egui::Event::PointerMoved(over)];
            let wheel = |dy| {
                vec![
                    egui::Event::PointerMoved(over),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Line,
                        delta: vec2(0.0, dy),
                        phase: egui::TouchPhase::Move,
                        source,
                        modifiers: Modifiers::NONE,
                    },
                ]
            };
            let steps = |run: &mut MenuRun, n: &mut u64, count, dy| {
                for _ in 0..count {
                    live_frame(run, n, t0, wheel(dy));
                    for _ in 0..5 {
                        live_frame(run, n, t0, hover());
                    }
                }
                for _ in 0..60 {
                    live_frame(run, n, t0, hover());
                }
            };
            steps(&mut run, &mut n, 5, 3.0);
            assert!(!run.app.marker_list.following(), "{source:?}: scrolled up");
            steps(&mut run, &mut n, 15, -3.0);
            for i in 0..60 {
                live_frame(&mut run, &mut n, t0, hover());
                assert!(
                    run.app.marker_list.following(),
                    "{source:?}: following again, frame {i}"
                );
            }
        }
    }

    /// Flung back down to its end, a live log follows its newest rows
    /// again, rather than springing back off an end that moved on.
    #[test]
    fn a_log_flung_back_to_its_end_follows_again() {
        let (mut run, t0) = live_log();
        let mut n = 0;
        let (at, _) = row_at(&run, 295);
        let start = sample_rect(&run, at).center();
        let fling = |run: &mut MenuRun, n: &mut u64, from: Pos2, dy: f32| {
            live_frame(run, n, t0, finger_down(from));
            for step in 1..=8 {
                let pos = from + vec2(0.0, dy * step as f32 / 8.0);
                let moved = egui::Event::Touch {
                    device_id: egui::TouchDeviceId(0),
                    id: egui::TouchId(0),
                    phase: egui::TouchPhase::Move,
                    pos,
                    force: None,
                };
                live_frame(run, n, t0, vec![moved, egui::Event::PointerMoved(pos)]);
            }
            live_frame(run, n, t0, finger_up(from + vec2(0.0, dy)));
            for _ in 0..60 {
                live_frame(run, n, t0, vec![]);
            }
        };
        // A tap first: until egui has seen a touch screen, a finger's drag
        // on a row's text selects it rather than scrolling the log.
        let corner = Pos2::new(run.width - 4.0, 4.0);
        live_frame(&mut run, &mut n, t0, finger_down(corner));
        live_frame(&mut run, &mut n, t0, finger_up(corner));
        fling(&mut run, &mut n, start - vec2(0.0, 100.0), 100.0);
        assert!(!run.app.marker_list.following(), "scrolled up");
        for _ in 0..4 {
            fling(&mut run, &mut n, start, -150.0);
        }
        for i in 0..60 {
            live_frame(&mut run, &mut n, t0, vec![]);
            assert!(
                run.app.marker_list.following(),
                "following again, frame {i}"
            );
        }
    }

    /// A mouse click on a row's tag marks that row in a live log, however a
    /// reading's arrival falls between the button going down and up: the
    /// press holds the log still.
    #[test]
    fn a_tag_clicked_in_a_live_log_marks_its_row() {
        for phase in 0..6 {
            let (mut run, t0) = live_log();
            let mut n = phase;
            let (at, _) = row_at(&run, 290);
            let over = sample_rect(&run, at).center();
            for _ in 0..12 {
                live_frame(&mut run, &mut n, t0, vec![egui::Event::PointerMoved(over)]);
            }
            // The tag of whichever row is under the pointer by now.
            let (add, tag) = run
                .tree
                .iter()
                .find_map(|(_, node)| {
                    let label = node.label().filter(|l| l.starts_with("Add a marker at"))?;
                    Some((label.to_string(), to_rect(node.bounds()?).center()))
                })
                .expect("a hovered row's tag");
            let [moved, pressed, released] = click_frames(tag, egui::PointerButton::Primary);
            live_frame(&mut run, &mut n, t0, moved);
            live_frame(&mut run, &mut n, t0, pressed);
            for _ in 0..6 {
                live_frame(&mut run, &mut n, t0, vec![]);
            }
            live_frame(&mut run, &mut n, t0, released);
            live_frame(&mut run, &mut n, t0, vec![]);
            let marker = run.app.markers.iter().next();
            let time = add.replace("Add a marker at ", "");
            assert!(marker.is_some(), "phase {phase}: {time} marked");
        }
    }

    /// A mouse button held on a live log, too long for a click, or dragged
    /// across a row's text, lets the log follow its newest rows again as it
    /// comes up.
    #[test]
    fn a_long_mouse_press_on_a_live_log_follows_again_as_it_lifts() {
        for drag in [0.0, 60.0] {
            let (mut run, t0) = live_log();
            let mut n = 0;
            let (at, _) = row_at(&run, 295);
            let row = sample_rect(&run, at).left_center() + vec2(20.0, 0.0);
            live_frame(&mut run, &mut n, t0, vec![egui::Event::PointerMoved(row)]);
            live_frame(&mut run, &mut n, t0, vec![primary_button(row, true)]);
            for step in 1..=90 {
                let pos = row + vec2(drag * step as f32 / 90.0, 0.0);
                live_frame(&mut run, &mut n, t0, vec![egui::Event::PointerMoved(pos)]);
            }
            assert!(!run.app.marker_list.following(), "held under the press");
            live_frame(
                &mut run,
                &mut n,
                t0,
                vec![primary_button(row + vec2(drag, 0.0), false)],
            );
            for _ in 0..30 {
                live_frame(&mut run, &mut n, t0, vec![]);
            }
            assert!(
                run.app.marker_list.following(),
                "following again after a {drag} pt drag"
            );
        }
    }
}
