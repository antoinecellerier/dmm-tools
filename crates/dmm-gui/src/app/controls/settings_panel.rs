use crate::a11y::ResponseA11yExt;
use crate::app::shortcuts::Shortcut;
use dmm_lib::mock::MockMode;
use dmm_lib::protocol::registry;
use dmm_lib::text::TextKind;
use dmm_shared::l10n::Localizer;
use dmm_shared::{tr, tr_keys};
use eframe::egui::{self, RichText, Ui};
use std::borrow::Cow;

use crate::settings::{
    Density, GraphLines, SpecFields, buffer_memory_estimate, format_sample_count,
};

use crate::app::App;

use super::device_list::device_dropdown;
use super::{Chip, chip_row};

/// A checkbox as egui lays it out: the box, the icon gap, the label.
fn checkbox_width(ui: &Ui, label: &str) -> f32 {
    let galley = egui::WidgetText::from(label).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::FontSelection::Default,
    );
    ui.spacing().icon_width + ui.spacing().icon_spacing + galley.size().x
}

/// A checkbox that moves to the next line of a wrapped row whole. Left to
/// itself, egui squeezes the label into what is left of the line and wraps
/// it there, a word to a line; sized before it is placed, the checkbox moves
/// down instead, and wraps only when a whole line is too narrow for it.
fn wrapped_checkbox(ui: &mut Ui, enabled: bool, value: &mut bool, label: &str) -> egui::Response {
    let size = egui::vec2(
        checkbox_width(ui, label).min(ui.max_rect().width()),
        ui.spacing()
            .interact_size
            .y
            .max(crate::app::Sizing::of(ui.ctx()).control),
    );
    // Justified across, so the checkbox's target is the whole row's height.
    ui.allocate_ui_with_layout(
        size,
        egui::Layout::left_to_right(egui::Align::Center).with_cross_justify(true),
        |ui| ui.add_enabled(enabled, egui::Checkbox::new(value, label)),
    )
    .inner
}

/// Show a settings checkbox with a hover tooltip; returns `true` if the value changed.
fn setting_checkbox(ui: &mut Ui, value: &mut bool, label: &str, tooltip: &str) -> bool {
    wrapped_checkbox(ui, true, value, label)
        .on_hover_text(tooltip)
        .changed()
}

/// Why the window won't float though the setting is on, and a button to the
/// system's settings; `true` when it is pressed.
fn floating_refused_note(ui: &mut Ui, l10n: &Localizer, color: egui::Color32) -> bool {
    ui.label(RichText::new(tr!(l10n, "settings-keep-on-top-refused")).color(color));
    ui.button(tr!(l10n, "settings-keep-on-top-allow")).clicked()
}

/// The fields the Specifications panel shows, after a caption naming it.
fn spec_field_checkboxes(ui: &mut Ui, l10n: &Localizer, fields: &mut SpecFields) {
    let SpecFields {
        resolution,
        accuracy,
        input_impedance,
        notes,
    } = fields;
    ui.label(tr!(l10n, "settings-specs", fields = "shown"));
    for (value, label, tooltip) in [
        (
            resolution,
            tr!(l10n, "settings-specs-resolution"),
            tr!(l10n, "settings-specs-resolution.hover"),
        ),
        (
            accuracy,
            tr!(l10n, "settings-specs-accuracy"),
            tr!(l10n, "settings-specs-accuracy.hover"),
        ),
        (
            input_impedance,
            tr!(l10n, "settings-specs-input-z"),
            tr!(l10n, "settings-specs-input-z.hover"),
        ),
        (
            notes,
            tr!(l10n, "settings-specs-notes"),
            tr!(l10n, "settings-specs-notes.hover"),
        ),
    ] {
        setting_checkbox(ui, value, &label, &tooltip);
    }
}

/// A **Sample interval** chip's label: what a 0 ms interval means, and whole
/// seconds as seconds, as the **Buffer size** row beside it keeps its
/// labels short.
fn interval_label(l10n: &Localizer, ms: u32) -> String {
    match ms {
        0 => tr!(l10n, "settings-interval-every-reading").into_owned(),
        ms if ms >= 1000 && ms % 1000 == 0 => format!("{}s", ms / 1000),
        ms => format!("{ms}ms"),
    }
}

/// What a **Sample interval** chip keeps, for its tooltip.
fn interval_tooltip(l10n: &Localizer, ms: u32) -> String {
    let (unit, n) = match ms {
        0 => return tr!(l10n, "settings-interval-every-reading.hover").into_owned(),
        1000 => ("second", 1),
        ms if ms % 1000 == 0 => ("seconds", ms / 1000),
        ms => ("ms", ms),
    };
    tr!(l10n, "settings-interval-chip.hover", unit = unit, n = n).into_owned()
}

/// What a bound of `n` samples costs, as the **Buffer size** row states it:
/// the memory the graph and the sample buffer take, and how long the bound
/// lasts at the current sample interval.
fn buffer_cost(n: usize, overlays: usize, aux: usize, interval_ms: u32) -> (String, String) {
    // A 0 ms interval reads as fast as the meter answers: about 100 ms of
    // wire time a reading.
    let interval_secs = (interval_ms as f64 / 1000.0).max(0.1);
    let hours = n as f64 * interval_secs / 3600.0;
    let span = if hours < 10.0 {
        format!("{hours:.1} h")
    } else {
        format!("{hours:.0} h")
    };
    (buffer_memory_estimate(n, overlays, aux), span)
}

/// What the settings panel leaves below itself for the rest of the window.
/// Raising it keeps more of the reading and the graph visible on a short
/// window, and starts scrolling the settings sooner.
const SETTINGS_RESERVE: f32 = 160.0;

/// The shortest the settings rows are ever squashed to, even when that eats
/// into [`SETTINGS_RESERVE`]: below a few lines the panel is a scrollbar
/// beside a sliver of content, and nothing can be found in it.
const SETTINGS_MIN_HEIGHT: f32 = 96.0;

/// The height the rule above **Close settings** takes.
const CLOSE_RULE: f32 = 6.0;

/// The least height the rows keep for **Close settings** to have a line of
/// its own below them. On a shorter window, which has no line to spare, it is
/// the last of the rows.
const CLOSE_PINNED_MIN_ROWS: f32 = 200.0;

/// How many frames the Zoom or Density row is followed after it changes the
/// sizes: the new ones apply from the next frame, and the panel takes its
/// size from the frame before that.
const ZOOM_FOLLOW_FRAMES: u8 = 3;

/// The zoom last seen by the settings panel, and the frames left to follow
/// the Zoom row for.
fn zoom_follow_id() -> egui::Id {
    egui::Id::unique("settings_zoom_follow")
}

/// The same for the density and the Density row.
fn density_follow_id() -> egui::Id {
    egui::Id::unique("settings_density_follow")
}

/// Follow `row` into view for [`ZOOM_FOLLOW_FRAMES`] once `value` differs
/// from the one last seen under `id`.
fn keep_row_in_view(ui: &Ui, row: &egui::Response, id: egui::Id, value: u32) {
    let (seen, frames) = ui
        .data(|d| d.get_temp::<(u32, u8)>(id))
        .unwrap_or((value, 0));
    let frames = if seen != value {
        ZOOM_FOLLOW_FRAMES
    } else {
        frames
    };
    if frames > 0 {
        row.scroll_to_me(None);
        ui.ctx().request_repaint();
    }
    ui.data_mut(|d| d.insert_temp(id, (value, frames.saturating_sub(1))));
}

/// How tall the scrolling settings rows may be, given the window height and
/// where the rows start. Floored to whole points so that a fractional
/// overflow can't raise a scrollbar beside rows that fit.
fn settings_scroll_cap(window_h: f32, top: f32) -> f32 {
    (window_h - top - SETTINGS_RESERVE)
        .max(SETTINGS_MIN_HEIGHT)
        .floor()
}

impl App {
    /// The rows below the bar row while the settings are open. Returns the
    /// scroll area's output so a test can check that nothing is scrolled when
    /// the rows fit, and `None` when the settings are closed.
    pub(in crate::app) fn show_settings_panel(
        &mut self,
        ui: &mut Ui,
    ) -> Option<egui::scroll_area::ScrollAreaOutput<()>> {
        if !self.settings_open {
            // A zoom changed while the panel is closed is not followed into
            // view when it opens.
            ui.data_mut(|d| {
                d.remove::<(u32, u8)>(zoom_follow_id());
                d.remove::<(u32, u8)>(density_follow_id());
            });
            return None;
        }

        // Drawn before the rows, so not one of them.
        let drawn = |ui: &Ui, id| ui.ctx().viewport(|v| v.this_pass.widgets.get(id).is_some());
        let focused = ui.memory(|m| m.focused());
        let outside = focused.is_some_and(|id| drawn(ui, id));

        ui.separator();
        // A panel clips its content and never scrolls, so on a short window
        // the rows below would simply be cut off — Zoom, the way back from a
        // scale that made the window unusable, among them. Cap the rows and
        // scroll them instead. The cap is measured from the window rather
        // than from `available_height()`: inside a panel the content ui's
        // `max_rect` is last frame's panel rect, so the space a `ScrollArea`
        // would size itself from is stale, and often nothing at all. The cap
        // is handed over as a child ui rather than via `set_max_height`,
        // which unions the new bound with everything placed so far and then
        // moves the cursor back to the top of the panel — the rows would be
        // painted over the bar row.
        let window_h = ui.ctx().content_rect().height();
        let top = ui.cursor().top();
        // The button's row and the rule over it.
        let close_row = crate::app::Sizing::of(ui.ctx()).control
            + CLOSE_RULE
            + 2.0 * ui.spacing().item_spacing.y;
        let close_pinned = window_h - top - SETTINGS_RESERVE - close_row >= CLOSE_PINNED_MIN_ROWS;
        let reserved = if close_pinned { close_row } else { 0.0 };
        let cap = settings_scroll_cap(window_h, top + reserved);
        let mut close = false;
        let scrolled = ui
            .allocate_ui(egui::vec2(ui.available_width(), cap), |ui| {
                // Full width, so the bar sits at the panel's edge rather than
                // at the widest row's.
                egui::ScrollArea::vertical()
                    .id_salt("settings_scroll")
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        self.show_settings_rows(ui);
                        if !close_pinned {
                            close = self.close_settings_button(ui).clicked();
                        }
                        crate::a11y::scroll_to_focus(ui);
                    })
            })
            .inner;
        if close_pinned {
            ui.add(egui::Separator::default().spacing(CLOSE_RULE));
            let below = scrolled.content_size.y
                - scrolled.state.clamped_offset().y
                - scrolled.inner_rect.height();
            let left = ui.cursor().left();
            let button = self.close_settings_button(ui);
            close = button.clicked();
            if below > 1.0 {
                self.paint_more_below(ui, button.rect.with_min_x(left), button.rect.left());
            }
        }

        // Outside the scroller: the rule closing the panel belongs to the
        // panel, not to the last row that happens to be scrolled into view.
        ui.separator();
        let focused = ui.memory(|m| m.focused());
        self.settings_focus.in_panel = !outside && focused.is_some_and(|id| drawn(ui, id));
        if close {
            // Pressed from the keyboard or by a screen reader, not clicked.
            let clicked = ui.input(|i| i.pointer.any_click());
            self.close_settings(ui.ctx(), !clicked);
        }
        Some(scrolled)
    }

    /// Say, at the left of the **Close settings** row, that rows are hidden
    /// below the fold. The scroller fades them out there, which shows nothing
    /// where the fold falls between two rows, and with the button right under
    /// it the panel looks complete. Painted, not a label: a screen reader
    /// walks the rows themselves and would hear it where none are left.
    fn paint_more_below(&self, ui: &Ui, row: egui::Rect, button: f32) {
        let galley = egui::WidgetText::from(tr!(self.l10n, "settings-more-below")).into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            egui::TextStyle::Body,
        );
        let at = egui::Align2::LEFT_CENTER.anchor_size(row.left_center(), galley.size());
        if at.right() + ui.spacing().item_spacing.x <= button {
            ui.painter()
                .galley(at.min, galley, ui.visuals().weak_text_color());
        }
    }

    /// **Close settings**, after the last row and under the gear that opened
    /// them: the way out where the rows end, for a screen reader's user above
    /// all, who has the whole panel between them and the gear.
    fn close_settings_button(&mut self, ui: &mut Ui) -> egui::Response {
        let l10n = self.l10n.clone();
        let keys = self.keymap.keys(Shortcut::ToggleSettings, ui.ctx(), &l10n);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
            ui.button(tr!(l10n, "settings-close"))
                .on_hover_text(tr_keys!(l10n, "settings-close.hover", keys = keys))
        })
        .inner
    }

    /// Why the session's meter is not the Device row's to change, when it
    /// isn't: the note the pinned row carries, saying how to get it back.
    ///
    /// A replay's frames come from the file whatever the row names — Connect
    /// re-opens the recording — and the clock flags bend session time, which
    /// only the mock can be asked to run on (`cli.rs` refuses them beside a
    /// hardware `--device`), so picking a meter would leave the session timing
    /// its recording and dating its exports by a clock no meter ever ran on.
    fn device_row_pin<'a>(&self, l10n: &'a Localizer) -> Option<Cow<'a, str>> {
        if self.source.replay.is_some() {
            Some(tr!(l10n, "settings-device-replay"))
        } else if !self.clock.is_real() {
            Some(tr!(l10n, "settings-device-clock"))
        } else {
            None
        }
    }

    /// The settings rows, top to bottom, in groups a rule apart: the meter,
    /// what is kept of its readings, which panels show, the window, how a
    /// screen reader hears the reading, and how it all looks. Appearance
    /// comes last, being set once and holding the one section that opens,
    /// **Customize colors**, which then grows the panel near its foot rather
    /// than pushing every other row down. Drawn
    /// inside the scroll area that [`Self::show_settings_panel`] caps; the
    /// colour rows live in `colors.rs`.
    fn show_settings_rows(&mut self, ui: &mut Ui) {
        // Every row leads with a caption: level with the chips after it.
        crate::app::Sizing::rows_fit_controls(ui);
        self.show_meter_rows(ui);
        ui.separator();
        self.show_data_rows(ui);
        ui.separator();
        self.show_panel_rows(ui);
        ui.separator();
        self.show_window_rows(ui);
        ui.separator();
        self.show_announce_rows(ui);
        ui.separator();
        self.show_appearance_rows(ui);
    }

    /// **Screen reader updates**: how often a screen reader hears the
    /// reading change, and, at the row's end, whether only with its cursor
    /// on it (`a11y::AnnouncePolicy`).
    fn show_announce_rows(&mut self, ui: &mut Ui) {
        let l10n = self.l10n.clone();
        let l10n = l10n.as_ref();
        ui.horizontal_wrapped(|ui| {
            let chips = [Some(0u32), Some(2), Some(5), Some(10), Some(30), None]
                .into_iter()
                .map(|secs| Chip {
                    value: secs,
                    selected: self.settings.announce_interval_secs == secs,
                    label: match secs {
                        Some(s) => interval_label(l10n, s * 1000),
                        None => tr!(l10n, "settings-announce-never").into_owned(),
                    },
                    tooltip: match secs {
                        Some(0) => tr!(l10n, "settings-announce-every-reading.hover"),
                        Some(n) => tr!(l10n, "settings-announce-chip.hover", n = n),
                        None => tr!(l10n, "settings-announce-never.hover"),
                    }
                    .into_owned(),
                });
            let caption = tr!(l10n, "settings-announce");
            if let Some(secs) = chip_row(ui, &caption, chips) {
                self.settings.announce_interval_secs = secs;
            }
            setting_checkbox(
                ui,
                &mut self.settings.announce_only_focused,
                &tr!(l10n, "settings-announce-focused"),
                &tr!(l10n, "settings-announce-focused.hover"),
            );
        });
    }

    /// **Device**, **Mock mode** while the mock is picked, and how a
    /// connection is made.
    fn show_meter_rows(&mut self, ui: &mut Ui) {
        let l10n = self.l10n.clone();
        let l10n = l10n.as_ref();
        // A pick while the meter opens would start a second open on the same
        // meter; the rows wait for this one to finish or be cancelled.
        let connecting = self.connection.state == crate::app::ConnectionState::Connecting;
        ui.horizontal_wrapped(|ui| {
            let pinned = self.device_row_pin(l10n);
            let has_override = self.settings.overrides.has_device();
            // What the selection resolves to, not what the file spells: an
            // alias, or an id no entry answers to, would otherwise leave the
            // row with nothing marked while the session opened something.
            // A name another brand sells the meter under marks its own row.
            let selected = self.picked_listing();
            let selected_id = selected.map_or(registry::AUTO_DEVICE_ID, |l| l.id());
            let name = selected.map_or_else(
                || tr!(l10n, "settings-auto-detect"),
                |l| l10n.label(TextKind::Model, l.display_name()),
            );
            let label = if has_override {
                tr!(l10n, "settings-device-pinned", name = name).into_owned()
            } else {
                name.into_owned()
            };
            let picked = ui
                .scope(|ui| {
                    if pinned.is_some() || connecting {
                        ui.disable();
                    }
                    ui.label(tr!(l10n, "settings-device"));
                    device_dropdown(ui, l10n, selected_id, &label)
                })
                .inner;
            if let Some(note) = pinned {
                ui.label(
                    RichText::new(note)
                        .small()
                        .color(ui.visuals().weak_text_color()),
                );
            }
            if let Some(id) = picked {
                self.settings.shared.device_family = id.to_string();
                // Clear the override — user explicitly chose a device
                self.settings.overrides.device_family = None;
                // Auto-reconnect if currently connected
                if self.connection.state != crate::app::ConnectionState::Disconnected {
                    self.connection.needs_reconnect = true;
                }
            }
        });

        self.show_bluetooth_device_row(ui, connecting);

        // Mock mode selector (only shown when mock device is selected)
        if self
            .selected_device()
            .is_some_and(|d| d.id == dmm_lib::mock::MOCK.id)
        {
            ui.horizontal_wrapped(|ui| {
                if connecting {
                    ui.disable();
                }
                let has_override = self.settings.overrides.has_mock_mode();
                // "Auto" = cycle through all modes, and leads the row.
                let auto_selected = self.settings.shared.mock_mode.is_empty();
                let pinned = if auto_selected && has_override {
                    "yes"
                } else {
                    "no"
                };
                let auto = std::iter::once(Chip {
                    value: String::new(),
                    selected: auto_selected,
                    label: tr!(l10n, "settings-mock-auto", pinned = pinned).into_owned(),
                    tooltip: tr!(l10n, "settings-mock-auto.hover").into_owned(),
                });
                let modes = MockMode::ALL.iter().map(|mode| {
                    let mode_label = mode.label();
                    let selected = self.settings.shared.mock_mode == mode_label;
                    Chip {
                        value: mode_label.to_string(),
                        selected,
                        label: if selected && has_override {
                            tr!(l10n, "settings-mock-mode-pinned", mode = mode_label).into_owned()
                        } else {
                            mode_label.to_string()
                        },
                        tooltip: mode.description().to_string(),
                    }
                });
                let caption = tr!(l10n, "settings-mock-mode");
                if let Some(mock_mode) = chip_row(ui, &caption, auto.chain(modes)) {
                    self.settings.shared.mock_mode = mock_mode;
                    // Clear the override — user explicitly chose a mock mode
                    self.settings.overrides.mock_mode = None;
                    if self.connection.state != crate::app::ConnectionState::Disconnected {
                        self.connection.needs_reconnect = true;
                    }
                }
            });
        }

        ui.horizontal_wrapped(|ui| {
            setting_checkbox(
                ui,
                &mut self.settings.auto_connect,
                &tr!(l10n, "settings-auto-connect"),
                &tr!(l10n, "settings-auto-connect.hover"),
            );
            setting_checkbox(
                ui,
                &mut self.settings.query_device_name,
                &tr!(l10n, "settings-device-name"),
                &tr!(l10n, "settings-device-name.hover"),
            );
            let setting = l10n.help().bluetooth_setting();
            let label = if self.settings.overrides.has_bluetooth() {
                tr!(l10n, "settings-bluetooth-pinned", setting = setting)
            } else {
                setting
            };
            // No reconnect: a session already running over an adapter would
            // be dropped by one, and the setting only decides what the next
            // connect looks at.
            if setting_checkbox(
                ui,
                &mut self.settings.shared.bluetooth,
                &label,
                &tr!(l10n, "settings-bluetooth.hover"),
            ) {
                // Cleared like every other row the user sets by hand: the
                // value they picked is theirs to keep.
                self.settings.overrides.bluetooth = None;
            }
        });
    }

    /// **Sample interval** and **Buffer size**: side by side, as the buffer's
    /// caption reckons its hours from the interval.
    fn show_data_rows(&mut self, ui: &mut Ui) {
        let l10n = self.l10n.clone();
        let l10n = l10n.as_ref();
        ui.horizontal_wrapped(|ui| {
            let chips = [0u32, 100, 200, 300, 500, 1000, 2000]
                .into_iter()
                .map(|ms| Chip {
                    value: ms,
                    selected: self.settings.sample_interval_ms == ms,
                    label: interval_label(l10n, ms),
                    tooltip: interval_tooltip(l10n, ms),
                });
            let caption = tr!(l10n, "settings-sample-interval");
            if let Some(ms) = chip_row(ui, &caption, chips) {
                self.settings.sample_interval_ms = ms;
                self.apply_sample_interval();
            }
        });

        ui.horizontal_wrapped(|ui| {
            // The cost of a bound depends on what this meter is sending right
            // now: a UT181A's four sub-values roughly triple a buffered
            // sample's size and add a trace to the graph's.
            let overlays = self.graph.overlays_len();
            let aux = self
                .last_measurement
                .as_ref()
                .map_or(0, |m| m.aux_values.len());
            let interval_ms = self.settings.sample_interval_ms;
            let chips = [100_000usize, 500_000, 1_000_000, 2_000_000, 5_000_000]
                .into_iter()
                .map(|n| {
                    let (memory, span) = buffer_cost(n, overlays, aux, interval_ms);
                    // Every reading comes at the meter's own pace, which the
                    // estimate cannot know: it says what it assumed.
                    let pace = if interval_ms == 0 {
                        "every-reading"
                    } else {
                        "interval"
                    };
                    let samples = format_sample_count(n);
                    Chip {
                        value: n,
                        selected: self.settings.max_samples == n,
                        tooltip: tr!(
                            l10n,
                            "settings-buffer-size-chip.hover",
                            pace = pace,
                            count = n,
                            samples = &samples,
                            memory = memory,
                            span = span,
                        )
                        .into_owned(),
                        label: samples,
                    }
                });
            let caption = tr!(l10n, "settings-buffer-size");
            if let Some(n) = chip_row(ui, &caption, chips) {
                self.settings.max_samples = n;
                // Live: the graph and the history behind Export… evict down
                // to the new bound on the spot, and a recording already past
                // it stops rather than losing the samples it has.
                self.graph.set_max_points(n);
                if self.capture.recording.set_max_samples(n) {
                    self.buffer_shrunk_toast();
                }
            }
            let (memory, span) = buffer_cost(self.settings.max_samples, overlays, aux, interval_ms);
            ui.label(
                RichText::new(tr!(
                    l10n,
                    "settings-buffer-cost",
                    memory = memory,
                    span = span
                ))
                .small()
                .color(ui.visuals().weak_text_color()),
            );
        });
    }

    /// Where the panels are and which show (`layout_editor.rs`), then what
    /// the Specifications panel shows.
    fn show_panel_rows(&mut self, ui: &mut Ui) {
        self.show_layout_rows(ui);
        let l10n = self.l10n.clone();
        ui.horizontal_wrapped(|ui| {
            spec_field_checkboxes(ui, l10n.as_ref(), &mut self.settings.spec_fields);
        });
    }

    /// **Language**, while there is more than one, **Zoom** and how the
    /// window sits on the desktop, then the update check.
    fn show_window_rows(&mut self, ui: &mut Ui) {
        self.show_language_rows(ui);
        let l10n = self.l10n.clone();
        let l10n = l10n.as_ref();
        let zoom_row = ui.horizontal_wrapped(|ui| {
            let step = self.keymap.keys(Shortcut::ZoomIn, ui.ctx(), l10n);
            let reset = self.keymap.keys(Shortcut::ZoomReset, ui.ctx(), l10n);
            let chips = Self::ZOOM_LEVELS.iter().map(|&level| Chip {
                value: level,
                selected: self.settings.zoom_pct == level,
                label: format!("{level}%"),
                tooltip: if level == 100 {
                    tr!(
                        l10n,
                        "settings-zoom-reset-chip.hover",
                        reset = &reset,
                        step = &step
                    )
                } else {
                    tr!(
                        l10n,
                        "settings-zoom-chip.hover",
                        level = level,
                        step = &step
                    )
                }
                .into_owned(),
            });
            let caption = tr!(l10n, "settings-zoom");
            if let Some(level) = chip_row(ui, &caption, chips) {
                self.settings.zoom_pct = level;
            }
        });
        self.keep_zoom_row_in_view(ui, &zoom_row.response);

        let density_row = ui.horizontal_wrapped(|ui| {
            let hover = tr!(l10n, "settings-density.hover");
            let density = self.settings.density();
            let chips = [
                (Density::Compact, tr!(l10n, "settings-density-compact")),
                (Density::Touch, tr!(l10n, "settings-density-touch")),
            ]
            .map(|(value, label)| Chip {
                value,
                selected: density == value,
                label: label.into_owned(),
                tooltip: hover.clone().into_owned(),
            });
            let caption = tr!(l10n, "settings-density");
            if let Some(picked) = chip_row(ui, &caption, chips) {
                self.settings.density = Some(picked);
            }
        });
        keep_row_in_view(
            ui,
            &density_row.response,
            density_follow_id(),
            self.settings.density() as u32,
        );

        // Always on top last: its Wayland caption is a sentence that wraps
        // rather than running off the edge of a narrow window, and egui
        // can't line a widget up beside a wrapped label's last line.
        // Android's own two: the app is the screen there, with no title bar
        // to hide but the system's bars, and it stays on top of another app
        // as a small window of its own (`app/floating.rs`).
        if cfg!(target_os = "android") {
            if setting_checkbox(
                ui,
                &mut self.settings.full_screen,
                &tr!(l10n, "settings-full-screen"),
                &tr!(l10n, "settings-full-screen.hover"),
            ) {
                crate::set_full_screen(self.settings.full_screen);
            }
            if crate::can_float() {
                setting_checkbox(
                    ui,
                    &mut self.settings.always_on_top,
                    &tr!(l10n, "settings-keep-on-top"),
                    &tr!(l10n, "settings-keep-on-top.hover"),
                );
                if self.settings.always_on_top && crate::floating_refused() {
                    let tc = self.settings.theme_colors(ui.visuals().dark_mode);
                    if floating_refused_note(ui, l10n, tc.status_warning()) {
                        crate::open_floating_settings();
                    }
                }
            }
        } else {
            ui.horizontal_wrapped(|ui| {
                if setting_checkbox(
                    ui,
                    &mut self.settings.hide_decorations,
                    &tr!(l10n, "settings-hide-decorations"),
                    &tr_keys!(
                        l10n,
                        "settings-hide-decorations.hover",
                        keys = self
                            .keymap
                            .keys(Shortcut::ToggleDecorations, ui.ctx(), l10n)
                    ),
                ) {
                    self.apply_decorations(ui.ctx());
                }
                // Greyed rather than hidden on Wayland, and the saved value is
                // left alone: a `true` written on an X11 session still applies
                // there.
                let response = wrapped_checkbox(
                    ui,
                    !self.on_wayland,
                    &mut self.settings.always_on_top,
                    &tr!(l10n, "settings-always-on-top"),
                )
                .on_hover_text(tr_keys!(
                    l10n,
                    "settings-always-on-top.hover",
                    keys = self
                        .keymap
                        .keys(Shortcut::ToggleAlwaysOnTop, ui.ctx(), l10n)
                ))
                .on_disabled_hover_text(tr!(l10n, "settings-always-on-top.wayland"));
                if response.changed() {
                    self.apply_always_on_top(ui.ctx());
                }
                if self.on_wayland {
                    ui.label(
                        RichText::new(tr!(l10n, "settings-always-on-top-wayland"))
                            .small()
                            .color(ui.visuals().weak_text_color()),
                    );
                }
            });
        }

        self.show_shortcuts_row(ui);

        // Only downloaded builds ask, so only they have the row.
        if self.update_check.applies() {
            ui.horizontal_wrapped(|ui| {
                setting_checkbox(
                    ui,
                    &mut self.settings.check_for_updates,
                    &tr!(l10n, "settings-check-updates"),
                    &tr!(l10n, "settings-check-updates.hover"),
                );
            });
        }
    }

    /// **Shortcuts: Customize…**, which opens the shortcut editor: keys are
    /// looked for among the settings too. Not on Android, which has no
    /// editor ([`can_customize`]).
    ///
    /// [`can_customize`]: crate::app::shortcuts::help::can_customize
    fn show_shortcuts_row(&mut self, ui: &mut Ui) {
        if !crate::app::shortcuts::help::can_customize() {
            return;
        }
        let l10n = self.l10n.clone();
        let l10n = l10n.as_ref();
        let button = ui
            .horizontal_wrapped(|ui| {
                ui.label(tr!(l10n, "settings-shortcuts"));
                ui.button(tr!(l10n, "settings-shortcuts-customize"))
                    .on_hover_text(tr!(l10n, "settings-shortcuts-customize.hover"))
                    .a11y_label(&tr!(l10n, "settings-shortcuts-customize.a11y"))
            })
            .inner;
        if button.clicked() {
            self.open_shortcut_editor(button.id);
        }
    }

    /// After the zoom changes — from this row, a shortcut or anywhere else —
    /// every row reflows at the new scale under an unchanged scroll offset,
    /// and the Zoom row often lands out of view. Follow it for the frames the
    /// new scale takes to settle, so the row just used stays on screen.
    fn keep_zoom_row_in_view(&self, ui: &Ui, row: &egui::Response) {
        keep_row_in_view(ui, row, zoom_follow_id(), self.settings.zoom_pct);
    }

    /// **Theme**, **Colors**, **Customize colors** and **Graph lines**.
    fn show_appearance_rows(&mut self, ui: &mut Ui) {
        self.show_theme_row(ui);

        // Presets are palettes for Dark, Light and System; a named theme
        // carries its own, so the row only shows where it applies.
        if self.settings.active_theme().is_none() {
            self.show_color_preset_row(ui);
        }

        self.show_color_customization(ui);

        let l10n = self.l10n.clone();
        let l10n = l10n.as_ref();
        ui.horizontal_wrapped(|ui| {
            let chips = [
                (
                    GraphLines::Patterned,
                    tr!(l10n, "settings-graph-lines-patterned"),
                    tr!(l10n, "settings-graph-lines-patterned.hover"),
                ),
                (
                    GraphLines::Solid,
                    tr!(l10n, "settings-graph-lines-solid"),
                    tr!(l10n, "settings-graph-lines-solid.hover"),
                ),
            ]
            .map(|(value, label, tooltip)| Chip {
                value,
                selected: self.settings.graph_lines == value,
                label: label.into_owned(),
                tooltip: tooltip.into_owned(),
            });
            let caption = tr!(l10n, "settings-graph-lines");
            if let Some(lines) = chip_row(ui, &caption, chips) {
                self.settings.graph_lines = lines;
            }
        });
    }
}

#[cfg(test)]
mod tests;
