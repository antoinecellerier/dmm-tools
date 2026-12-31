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
                let area = egui::ScrollArea::vertical()
                    .id_salt("settings_scroll")
                    .auto_shrink([false, true]);
                crate::a11y::show_scrolling(ui, area, |ui| {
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
    /// only the mock can be asked to run on (`lib.rs` refuses them beside a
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
        // Neither row on Android: the app is the screen there, with no title
        // bar to hide and nothing to stay on top of, and both are ignored.
        // What it has to hide is the system's bars.
        if cfg!(target_os = "android") {
            if setting_checkbox(
                ui,
                &mut self.settings.full_screen,
                &tr!(l10n, "settings-full-screen"),
                &tr!(l10n, "settings-full-screen.hover"),
            ) {
                crate::set_full_screen(self.settings.full_screen);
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
mod tests {
    use super::*;
    use crate::app::test_support::{
        a11y, click_frames, headless_frame, key_tap, test_app, to_rect,
    };

    use crate::app::language::LanguageChoice;
    use crate::app::update_check::{Tag, UpdateCheck};
    use eframe::egui::scroll_area::ScrollAreaOutput;
    use eframe::egui::{Pos2, Rect, vec2};

    /// The settings rows laid out under the real bar row.
    struct SettingsFrame {
        ctx: egui::Context,
        /// Where the bar row ends: the rows must start below it.
        bar_bottom: f32,
        /// The whole top panel: the bar row, the rows and the frame around them.
        panel: Rect,
        scrolled: ScrollAreaOutput<()>,
        /// The AccessKit tree, empty unless the run enabled it.
        nodes: Vec<(egui::accesskit::NodeId, egui::accesskit::Node)>,
        /// The AccessKit node with keyboard focus, when the run enabled it.
        focus: Option<egui::accesskit::NodeId>,
    }

    /// An open settings panel in a `w` x `h` window, driven a frame at a
    /// time. The bar row is the app's own, since one bug this guards against
    /// is the rows being laid over it.
    struct SettingsRun {
        app: App,
        ctx: egui::Context,
        /// The window, in OS logical points: egui's points at 100% zoom.
        screen: Rect,
        /// Jumps a second per frame, so egui's scroll animation — a few
        /// hundred milliseconds — has always finished by the next one.
        seconds: f64,
    }

    impl SettingsRun {
        fn new(w: f32, h: f32) -> Self {
            let mut app = test_app();
            app.settings_open = true;
            // As a downloaded build, which has one row more, and with its
            // notice on the bar — forced, so nothing is fetched or saved.
            app.update_check = UpdateCheck::new(Tag::parse("v9.9.9"));
            Self {
                app,
                ctx: crate::app::styled_context(),
                screen: Rect::from_min_size(Pos2::ZERO, vec2(w, h)),
                seconds: 0.0,
            }
        }

        fn frame(&mut self, events: Vec<egui::Event>) -> SettingsFrame {
            self.frame_after(1.0, events)
        }

        /// A frame `secs` after the previous one.
        fn frame_after(&mut self, secs: f64, events: Vec<egui::Event>) -> SettingsFrame {
            let mut bar_bottom = 0.0;
            let mut panel = Rect::NOTHING;
            let mut scrolled = None;
            let app = &mut self.app;
            self.seconds += secs;
            // In points, as egui-winit passes it: the window's size over the
            // scale, so a zoom shrinks it as on screen.
            let screen =
                Rect::from_min_size(Pos2::ZERO, self.screen.size() / self.ctx.pixels_per_point());
            let out = headless_frame(&self.ctx, Some(screen), Some(self.seconds), events, |ui| {
                // As the app does at the start of every frame.
                app.apply_zoom(ui.ctx());
                panel = egui::Panel::top("top_bar")
                    .show(ui, |ui| {
                        let ctx = ui.ctx().clone();
                        app.show_top_bar(ui, &ctx);
                        bar_bottom = ui.min_rect().bottom();
                        scrolled = app.show_settings_panel(ui);
                    })
                    .response
                    .rect;
            });
            let (nodes, focus) = a11y(&out);
            SettingsFrame {
                ctx: self.ctx.clone(),
                bar_bottom,
                panel,
                scrolled: scrolled.expect("the settings are open"),
                nodes,
                focus,
            }
        }

        /// Click `pos` the way a mouse does — move, press, release on
        /// successive frames — and return the release frame. The release
        /// follows the press within egui's click window, not a second later.
        fn click(&mut self, pos: Pos2) -> SettingsFrame {
            let [moved, pressed, released] = click_frames(pos, egui::PointerButton::Primary);
            self.frame(moved);
            self.frame(pressed);
            self.frame_after(0.1, released)
        }
    }

    /// Where a widget sits, as AccessKit reports it: a button carries its
    /// text as the node's label, a label as its value.
    fn node_bounds(frame: &SettingsFrame, text: &str) -> egui::accesskit::Rect {
        frame
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some(text) || n.value() == Some(text))
            .and_then(|(_, n)| n.bounds())
            .unwrap_or_else(|| panic!("no {text:?} widget in the settings"))
    }

    /// After three headless frames — a panel sizes itself from the previous
    /// frame, so the first one alone proves nothing.
    fn settings_panel(w: f32, h: f32) -> SettingsFrame {
        let mut run = SettingsRun::new(w, h);
        run.frame(vec![]);
        run.frame(vec![]);
        run.frame(vec![])
    }

    /// A screen reader pages through the settings to the last row and back,
    /// told each time where the rows are.
    #[test]
    fn a_screen_reader_pages_through_the_settings() {
        use egui::accesskit::{Action, ActionRequest, Role, TreeId};
        let mut run = SettingsRun::new(400.0, 500.0);
        run.ctx.enable_accesskit();
        run.frame(vec![]);
        run.frame(vec![]);
        let mut page = |action: Option<Action>| {
            let scroller = |frame: &SettingsFrame| {
                let mut found = frame
                    .nodes
                    .iter()
                    .filter(|(_, n)| n.role() == Role::ScrollView && n.scroll_y().is_some());
                let node = found.next().expect("the settings scroll").clone();
                assert!(found.next().is_none());
                node
            };
            let (target_node, _) = scroller(&run.frame(vec![]));
            if let Some(action) = action {
                run.frame(vec![egui::Event::AccessKitActionRequest(ActionRequest {
                    action,
                    target_tree: TreeId::ROOT,
                    target_node,
                    data: None,
                })]);
                // egui moves its offset in this frame, the rows in the next.
                run.frame(vec![]);
            }
            let frame = run.frame(vec![]);
            let (id, node) = scroller(&frame);
            assert_eq!(id, target_node);
            assert!(node.clips_children());
            let offset = node.scroll_y().unwrap();
            assert!((offset - f64::from(frame.scrolled.state.clamped_offset().y)).abs() < 1.0);
            node
        };

        let start = page(None);
        assert_eq!(start.scroll_y(), Some(0.0));
        assert!(!start.supports_action(Action::ScrollUp));
        assert!(start.supports_action(Action::ScrollDown));

        let height = start.bounds().unwrap().height();
        let second = page(Some(Action::ScrollDown)).scroll_y().unwrap();
        assert!(
            second > height * 0.5 && second < height,
            "{second} of {height}"
        );

        let mut end = page(None);
        for _ in 0..40 {
            if !end.supports_action(Action::ScrollDown) {
                break;
            }
            end = page(Some(Action::ScrollDown));
        }
        assert!(!end.supports_action(Action::ScrollDown));
        assert!((end.scroll_y().unwrap() - end.scroll_y_max().unwrap()).abs() <= 1.0);
        let back = page(Some(Action::ScrollUp)).scroll_y().unwrap();
        assert!(back < end.scroll_y().unwrap());
    }

    /// Whether the focused node is one named `label`, as its label or as its
    /// value, which is how the Device box names the selected meter.
    fn focused_on(frame: &SettingsFrame, label: &str) -> bool {
        frame.nodes.iter().any(|(id, n)| {
            (n.label() == Some(label) || n.value() == Some(label)) && frame.focus == Some(*id)
        })
    }

    /// Whether the focused node is the Device list's entry for `name`, its
    /// label the name and then its support level, whatever that is.
    fn focused_on_entry(frame: &SettingsFrame, name: &str) -> bool {
        let prefix = format!("{name} (");
        frame.nodes.iter().any(|(id, n)| {
            n.label().is_some_and(|l| l.starts_with(&prefix)) && frame.focus == Some(*id)
        })
    }

    /// Whether the open Device list is drawn: its Auto-detect entry is.
    fn device_list_open(frame: &SettingsFrame) -> bool {
        frame.nodes.iter().any(|(_, n)| {
            n.label() == Some("Auto-detect") && n.role() != egui::accesskit::Role::ComboBox
        })
    }

    /// A settings run with the **Device** list opened from the keyboard:
    /// Tab to the box, then Space, as a keyboard user opens it.
    fn open_device_list(run: &mut SettingsRun) -> SettingsFrame {
        run.ctx.enable_accesskit();
        run.frame(vec![]);
        let mut reached = false;
        for _ in 0..60 {
            let frame = run.frame(key_tap(egui::Key::Tab));
            if focused_on(&frame, "Device") {
                reached = true;
                break;
            }
        }
        assert!(reached, "Tab never reached the Device box");
        run.frame(key_tap(egui::Key::Space));
        run.frame(vec![])
    }

    /// The **Bluetooth device** list scans as it opens, shows what the scan
    /// heard under Auto, and Enter saves the focused device, by the keyboard
    /// alone.
    #[test]
    fn the_bluetooth_device_list_scans_and_picks() {
        let mut run = SettingsRun::new(1600.0, 1000.0);
        // Two made-up devices in place of the radio's.
        run.app.bluetooth.scenario = Some(2);
        run.ctx.enable_accesskit();
        run.frame(vec![]);
        let reached = (0..60).any(|_| {
            let frame = run.frame(key_tap(egui::Key::Tab));
            focused_on(&frame, "Bluetooth device")
        });
        assert!(reached, "Tab never reached the Bluetooth device box");
        run.frame(key_tap(egui::Key::Space));
        let listed = |frame: &SettingsFrame, name: &str| {
            frame.nodes.iter().any(|(_, n)| n.label() == Some(name))
        };
        let heard = (0..500).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(2));
            let frame = run.frame(vec![]);
            listed(&frame, "CM2100B")
        });
        assert!(heard, "the scan's devices never reached the list");
        // The list closed and opened again to take its new height, with
        // focus back on Auto, the live entry.
        let frame = run.frame(vec![]);
        assert!(listed(&frame, "Living Room Speaker"));
        run.frame(key_tap(egui::Key::ArrowDown));
        run.frame(key_tap(egui::Key::Enter));
        let frame = run.frame(vec![]);
        let chosen = run
            .app
            .settings
            .shared
            .bluetooth_device
            .as_ref()
            .expect("a choice");
        assert_eq!(chosen.name, "CM2100B");
        assert_eq!(chosen.selector, "12:34:56:78:9A:00");
        assert!(
            !listed(&frame, "Living Room Speaker"),
            "the list stayed open"
        );
    }

    /// Opened from the keyboard, the list puts focus on the selected meter,
    /// so Enter picks it and a screen reader names it, with no Tab first.
    #[test]
    fn the_device_list_opens_on_the_selected_meter() {
        let mut run = SettingsRun::new(1600.0, 1000.0);
        run.app.settings.shared.device_family = "ut61eplus".to_string();
        let frame = open_device_list(&mut run);
        assert!(device_list_open(&frame), "Space did not open the list");
        assert!(
            focused_on_entry(&frame, "UNI-T UT61E+"),
            "focus is not on the selected meter"
        );
    }

    /// Down follows the brand's column, Right jumps to the next column over
    /// — UNI-T to Voltcraft at this width — and Left comes back.
    #[test]
    fn arrows_walk_the_device_list_down_and_across() {
        let mut run = SettingsRun::new(1600.0, 1000.0);
        run.app.settings.shared.device_family = "ut61eplus".to_string();
        open_device_list(&mut run);
        let frame = run.frame(key_tap(egui::Key::ArrowDown));
        assert!(focused_on_entry(&frame, "UNI-T UT71A"));
        let frame = run.frame(key_tap(egui::Key::ArrowRight));
        assert!(
            focused_on_entry(&frame, "Voltcraft VC891"),
            "Right left the row"
        );
        let frame = run.frame(key_tap(egui::Key::ArrowLeft));
        assert!(focused_on_entry(&frame, "UNI-T UT71A"));
    }

    /// Enter picks the focused meter: saved as the device, the list closed
    /// and the keyboard back on the box.
    #[test]
    fn enter_picks_the_focused_meter() {
        let mut run = SettingsRun::new(1600.0, 1000.0);
        run.app.settings.shared.device_family = "ut61eplus".to_string();
        open_device_list(&mut run);
        run.frame(key_tap(egui::Key::ArrowDown));
        run.frame(key_tap(egui::Key::Enter));
        let frame = run.frame(vec![]);
        assert_eq!(run.app.settings.shared.device_family, "ut71a");
        assert!(!device_list_open(&frame), "the list stayed open");
        let (id, node) = frame
            .nodes
            .iter()
            .find(|(_, n)| {
                n.role() == egui::accesskit::Role::ComboBox && n.label() == Some("Device")
            })
            .expect("the Device box, named for a screen reader");
        assert_eq!(node.value(), Some("UNI-T UT71A"));
        assert_eq!(frame.focus, Some(*id), "focus did not return to the box");
    }

    /// Esc leaves the list with nothing picked.
    #[test]
    fn escape_closes_the_device_list_without_a_pick() {
        let mut run = SettingsRun::new(1600.0, 1000.0);
        run.app.settings.shared.device_family = "ut61eplus".to_string();
        open_device_list(&mut run);
        run.frame(key_tap(egui::Key::ArrowDown));
        run.frame(key_tap(egui::Key::Escape));
        let frame = run.frame(vec![]);
        assert_eq!(run.app.settings.shared.device_family, "ut61eplus");
        assert!(!device_list_open(&frame), "the list stayed open");
        assert!(
            focused_on(&frame, "UNI-T UT61E+"),
            "focus did not return to the box"
        );
    }

    /// egui measures a popup once, as it opens, and only widens it after:
    /// narrowed under an open list, the list kept its four columns and ran
    /// off the window. It closes and re-opens at its new size instead.
    #[test]
    fn an_open_device_list_follows_the_window() {
        let mut run = SettingsRun::new(1600.0, 1000.0);
        open_device_list(&mut run);
        for width in [700.0, 1600.0, 700.0] {
            run.screen = Rect::from_min_size(Pos2::ZERO, vec2(width, 1000.0));
            // A frame closed, one measuring, and the list is back.
            run.frame(vec![]);
            run.frame(vec![]);
            let frame = run.frame(vec![]);
            assert!(
                device_list_open(&frame),
                "the list stayed closed at {width}"
            );
            for (_, n) in &frame.nodes {
                if let Some(b) = n.bounds() {
                    assert!(
                        b.x1 <= f64::from(width),
                        "{:?} runs off a {width} pt window: {b:?}",
                        n.label().or(n.value())
                    );
                }
            }
        }
    }

    /// Esc on the frame a resize re-shapes the list closes it for good: the
    /// re-measuring close used to queue a re-open behind the user's.
    #[test]
    fn escape_during_a_resize_keeps_the_device_list_closed() {
        let mut run = SettingsRun::new(1600.0, 1000.0);
        open_device_list(&mut run);
        run.screen = Rect::from_min_size(Pos2::ZERO, vec2(700.0, 1000.0));
        run.frame(key_tap(egui::Key::Escape));
        for _ in 0..3 {
            let frame = run.frame(vec![]);
            assert!(!device_list_open(&frame), "the list opened again");
        }
    }

    /// The longest name, overridden, on the narrowest window: the box cuts
    /// its text short rather than running off the panel.
    #[test]
    fn a_long_device_name_stays_within_a_narrow_panel() {
        let width = 400.0;
        let mut run = SettingsRun::new(width, 900.0);
        run.app.settings.shared.device_family = "bm82x".to_string();
        run.app.settings.overrides.device_family = Some("auto".to_string());
        run.ctx.enable_accesskit();
        run.frame(vec![]);
        let frame = run.frame(vec![]);
        let (_, node) = frame
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some("Device"))
            .expect("the Device box");
        let bounds = node.bounds().expect("the box is laid out");
        let edge = frame.scrolled.inner_rect.right();
        assert!(
            bounds.x1 <= f64::from(edge),
            "the Device box runs off the {edge} pt panel: {bounds:?}"
        );
    }

    #[test]
    fn interval_chips_name_what_they_keep() {
        let l10n = &crate::l10n::english();
        let interval_label = |ms| interval_label(l10n, ms);
        let interval_tooltip = |ms| interval_tooltip(l10n, ms);
        assert_eq!(interval_label(0), "Every reading");
        assert_eq!(interval_label(300), "300ms");
        assert_eq!(interval_label(1000), "1s");
        assert_eq!(interval_label(2000), "2s");
        assert_eq!(
            interval_tooltip(0),
            "Keep every reading the meter produces, at its own pace"
        );
        assert_eq!(
            interval_tooltip(1000),
            "At most one reading a second: the one nearest each tick"
        );
        assert_eq!(
            interval_tooltip(2000),
            "At most one reading every 2 s: the one nearest each tick"
        );
        assert_eq!(
            interval_tooltip(100),
            "At most one reading every 100 ms: the one nearest each tick"
        );
    }

    #[test]
    fn the_scroll_cap_follows_the_window_down_to_a_floor() {
        assert_eq!(
            settings_scroll_cap(900.0, 40.0),
            900.0 - 40.0 - SETTINGS_RESERVE
        );
        // Too short for the reserve: the rows keep their few lines instead.
        assert_eq!(settings_scroll_cap(220.0, 40.0), SETTINGS_MIN_HEIGHT);
    }

    /// A panel clips its content and never scrolls, so without the cap the
    /// top bar grew over the whole window and the central panel — and the
    /// reading with it — was squeezed out from below.
    #[test]
    fn a_short_window_keeps_the_settings_panel_off_the_rest_of_it() {
        let frame = settings_panel(400.0, 220.0);
        // The floor wins at this height, so the panel is the bar row, the
        // rows' cap, the two separators and the frame's margin — and the
        // rest of the window is left to the central panel.
        let bottom = frame.panel.bottom();
        assert!(
            bottom <= frame.bar_bottom + SETTINGS_MIN_HEIGHT + 32.0,
            "settings panel took {bottom} pt of a 220 pt window (bar ends at {})",
            frame.bar_bottom
        );
        // And the rows do scroll: there is more than the cap can show.
        let inner = frame.scrolled.inner_rect;
        assert!(
            frame.scrolled.content_size.y > inner.height(),
            "rows {} pt tall fit a {} pt viewport, nothing to scroll",
            frame.scrolled.content_size.y,
            inner.height()
        );
    }

    /// `set_max_height` would have put the rows here: it unions the new
    /// bound with what was already placed and moves the cursor back to the
    /// top of the panel, so the rows were painted over the bar row.
    #[test]
    fn the_rows_start_below_the_bar_row() {
        for h in [220.0, 900.0] {
            let frame = settings_panel(400.0, h);
            let top = frame.scrolled.inner_rect.top();
            assert!(
                top >= frame.bar_bottom,
                "rows start at {top} pt, over a bar row ending at {} pt, in a {h} pt window",
                frame.bar_bottom
            );
        }
    }

    /// And when the window is tall enough, every row is on screen and the
    /// scroll area is invisible: it shrinks to the rows, so no bar appears
    /// and there is nothing to scroll.
    #[test]
    fn a_tall_window_shows_every_row_with_nothing_scrolled() {
        // Tall enough for every row, wrapped at this width.
        let frame = settings_panel(400.0, 1200.0);
        let height = frame.panel.height();
        assert!(
            height > SETTINGS_MIN_HEIGHT + 40.0,
            "settings panel is only {height} pt tall in a 1200 pt window"
        );
        // Short of the cap, so the rows fit inside it.
        assert!(
            height < settings_scroll_cap(1200.0, 0.0),
            "settings panel is {height} pt tall, at the cap"
        );
        let inner = frame.scrolled.inner_rect;
        assert!(
            frame.scrolled.content_size.y <= inner.height() + 0.01,
            "rows {} pt tall overflow a {} pt viewport",
            frame.scrolled.content_size.y,
            inner.height()
        );
        assert_eq!(frame.scrolled.state.clamped_offset(), egui::Vec2::ZERO);
    }

    /// **Close settings** shows without scrolling, unless the window is so
    /// short that it would take a line the rows need: there it is the last
    /// row, reached with Tab. A click leaves no focus to give back, Enter
    /// does.
    #[test]
    fn close_settings_is_pinned_where_there_is_room() {
        let mut run = SettingsRun::new(700.0, 520.0);
        run.ctx.enable_accesskit();
        run.frame(vec![]);
        let frame = run.frame(vec![]);
        let button = node_bounds(&frame, "Close settings");
        let inner = frame.scrolled.inner_rect;
        // The view, or the rows where they are shorter than it.
        let rows = inner.height().min(frame.scrolled.content_size.y);
        assert!(
            button.y0 >= f64::from(inner.top() + rows) - 0.01,
            "{button:?} is over the rows, {rows} pt of {inner:?}"
        );
        assert!(button.y1 <= f64::from(frame.panel.bottom()));
        run.click(Pos2::new(
            ((button.x0 + button.x1) / 2.0) as f32,
            ((button.y0 + button.y1) / 2.0) as f32,
        ));
        assert!(!run.app.settings_open);
        assert_eq!(run.app.settings_focus.frames_to_check, 0);

        let mut run = SettingsRun::new(700.0, 360.0);
        run.ctx.enable_accesskit();
        let mut tabs = 0;
        let frame = loop {
            run.frame(key_tap(egui::Key::Tab));
            run.frame(vec![]);
            let frame = run.frame(vec![]);
            let focused = frame.nodes.iter().find(|(id, _)| Some(*id) == frame.focus);
            if focused.and_then(|(_, n)| n.label()) == Some("Close settings") {
                break frame;
            }
            tabs += 1;
            assert!(tabs < 120, "Tab never reached the button");
        };
        let button = node_bounds(&frame, "Close settings");
        let inner = frame.scrolled.inner_rect;
        assert!(frame.scrolled.state.clamped_offset().y > 0.0);
        assert!(
            button.y1 <= f64::from(inner.bottom()) + 1.0,
            "{button:?} is not in the rows, {inner:?}"
        );
        run.frame(key_tap(egui::Key::Enter));
        assert!(!run.app.settings_open);
        assert_eq!(run.app.settings_focus.frames_to_check, 2);
    }

    /// egui scrolls to a focused widget only when assistive tech asks, so
    /// Tab walked below the fold with nothing on screen to show for it.
    #[test]
    fn tab_brings_the_focused_row_into_view() {
        let mut run = SettingsRun::new(400.0, 220.0);
        for _ in 0..3 {
            run.frame(vec![]);
        }
        let mut rows_focused = 0;
        let mut scrolled_down = false;
        for _ in 0..60 {
            run.frame(key_tap(egui::Key::Tab));
            // Focus moves within the Tab frame and the scroller is asked at
            // once, but egui animates the move and places the content a frame
            // behind the offset — a person sees it settle within two frames.
            run.frame(vec![]);
            run.frame(vec![]);
            let frame = run.frame(vec![]);
            let Some(id) = run.ctx.memory(|m| m.focused()) else {
                continue;
            };
            let Some(response) = run.ctx.read_response(id) else {
                continue;
            };
            let inner = frame.scrolled.inner_rect;
            let content = Rect::from_min_size(
                inner.min - frame.scrolled.state.unclamped_offset(),
                frame.scrolled.content_size,
            );
            // Only the rows are the scroller's business; the bar row's
            // buttons are outside it, though the scrolled content's rect
            // reaches up over them once the rows are scrolled far enough.
            if !content.contains_rect(response.rect) || response.rect.bottom() <= frame.bar_bottom {
                continue;
            }
            rows_focused += 1;
            scrolled_down |= frame.scrolled.state.clamped_offset().y > 0.0;
            assert!(
                response.rect.top() >= inner.top() - 1.0
                    && response.rect.bottom() <= inner.bottom() + 1.0,
                "focused control at {:?} is outside the {:?} viewport",
                response.rect,
                inner
            );
        }
        assert!(
            rows_focused > 5,
            "Tab reached only {rows_focused} settings controls"
        );
        assert!(scrolled_down, "Tab never had to scroll the rows");
    }

    /// The scroller takes the panel's width, so its bar sits at the panel's
    /// edge — not at the widest row's, part-way across the window.
    /// Expanding **Customize colors** used to run the Graph swatches off the
    /// right edge of a narrow panel, and that overflow held every wrapped row
    /// at the overflowed width: the chip rows stopped reflowing with the
    /// window. Reported with the section opened in a wide window that was
    /// then narrowed, so the run does the same.
    #[test]
    fn the_expanded_colours_wrap_and_the_other_rows_keep_reflowing() {
        // Narrower than the Graph swatch row and than the Zoom row.
        let width = 600.0;
        let mut run = SettingsRun::new(1200.0, 900.0);
        run.ctx.enable_accesskit();
        run.frame(vec![]);
        let frame = run.frame(vec![]);
        let header = node_bounds(&frame, "Customize colors");
        let centre = Pos2::new(
            ((header.x0 + header.x1) / 2.0) as f32,
            ((header.y0 + header.y1) / 2.0) as f32,
        );
        run.click(centre);
        // The body animates open; a second per frame has it fully open.
        run.frame(vec![]);
        run.frame(vec![]);
        run.screen = Rect::from_min_size(Pos2::ZERO, vec2(width, 900.0));
        run.frame(vec![]);
        run.frame(vec![]);
        let frame = run.frame(vec![]);
        // The section is open: its first swatch fits whatever the width.
        node_bounds(&frame, "Background");

        // A widget cut off at the edge leaves the AccessKit tree.
        let crosshair = frame
            .nodes
            .iter()
            .find_map(|(_, n)| {
                n.label()
                    .is_some_and(|l| l.starts_with("Crosshair"))
                    .then(|| n.bounds())
            })
            .flatten()
            .expect("the last Graph swatch is cut off by the panel edge");
        assert!(
            crosshair.x1 <= f64::from(width),
            "the last Graph swatch runs off the panel: {crosshair:?}"
        );
        let scrolled = &frame.scrolled;
        assert!(
            scrolled.content_size.x <= scrolled.inner_rect.width(),
            "the rows overflow the panel: content {} wide in {}",
            scrolled.content_size.x,
            scrolled.inner_rect.width()
        );
        for (_, node) in &frame.nodes {
            if let Some(b) = node.bounds() {
                assert!(
                    b.x1 <= f64::from(width),
                    "{:?} runs off the panel: {b:?}",
                    node.label().or(node.value())
                );
            }
        }
        // The Zoom row folded at the window, not at the swatch row.
        let first = node_bounds(&frame, "30%");
        let last = node_bounds(&frame, "300%");
        assert!(
            last.y0 >= first.y1,
            "the Zoom row did not reflow: 30% at {first:?}, 300% at {last:?}"
        );
    }

    /// The Specifications fields follow their caption on a row of their
    /// own, and fold within a window too narrow for the row.
    #[test]
    fn the_specifications_fields_follow_their_caption() {
        let mut run = SettingsRun::new(1200.0, 900.0);
        run.ctx.enable_accesskit();
        run.frame(vec![]);
        let wide = run.frame(vec![]);
        let caption = node_bounds(&wide, "Specifications:");
        let notes = node_bounds(&wide, "Notes");
        assert!(caption.x1 < node_bounds(&wide, "Resolution").x0);
        assert!(notes.y0 < caption.y1, "the fields left their caption's row");

        run.screen = Rect::from_min_size(Pos2::ZERO, vec2(340.0, 900.0));
        run.frame(vec![]);
        let narrow = run.frame(vec![]);
        let caption = node_bounds(&narrow, "Specifications:");
        let notes = node_bounds(&narrow, "Notes");
        assert!(notes.y0 >= caption.y1, "the row did not fold: {notes:?}");
        assert!(notes.x1 <= 340.0, "{notes:?}");
    }

    /// The settings with the Layout section opened, in a window wide
    /// enough for three columns: that layout is the one in use and open.
    fn layout_editor_run() -> SettingsRun {
        layout_editor_run_at(1400.0)
    }

    /// The same in a window `width` points wide.
    fn layout_editor_run_at(width: f32) -> SettingsRun {
        let mut run = SettingsRun::new(width, 900.0);
        run.ctx.enable_accesskit();
        run.app.pick_layout(&run.ctx);
        run.frame(vec![]);
        let frame = run.frame(vec![]);
        run.click(to_rect(node_bounds(&frame, "Layout")).center());
        run.frame(vec![]);
        run
    }

    /// Click the widget labelled `label` in the settings.
    fn click_label(run: &mut SettingsRun, label: &str) {
        let frame = run.frame(vec![]);
        run.click(to_rect(node_bounds(&frame, label)).center());
        run.frame(vec![]);
    }

    /// Tab to the widget labelled `label`, then tap `key` on it.
    /// The bounds of the grip whose name starts with `name`.
    fn grip_bounds(frame: &SettingsFrame, name: &str) -> egui::accesskit::Rect {
        frame
            .nodes
            .iter()
            .find(|(_, n)| n.label().is_some_and(|l| l.starts_with(name)))
            .and_then(|(_, n)| n.bounds())
            .unwrap_or_else(|| panic!("no {name:?} grip in the settings"))
    }

    fn key_on(run: &mut SettingsRun, label: &str, key: egui::Key) {
        let focused = |frame: &SettingsFrame| {
            let id = frame.focus?;
            let (_, node) = frame.nodes.iter().find(|(n, _)| *n == id)?;
            node.label().map(str::to_owned)
        };
        // A grip's name goes on to say where its panel is.
        let at = |focused: Option<String>| focused.is_some_and(|l| l.starts_with(label));
        let mut reached = at(focused(&run.frame(vec![])));
        for _ in 0..200 {
            if reached {
                break;
            }
            reached = at(focused(&run.frame(key_tap(egui::Key::Tab))));
        }
        assert!(reached, "Tab never reached {label:?}");
        run.frame(key_tap(key));
        run.frame(vec![]);
    }

    /// The cards take the window's proportions: with the graph hidden the
    /// recording's column is the one that takes the spare width, so its
    /// card is the wide one, not the hidden graph's.
    #[test]
    fn a_hidden_graph_leaves_the_wide_card_to_the_recording() {
        let mut run = layout_editor_run();
        run.app.settings.layouts.all_mut()[2].set_shown(crate::settings::Panel::Graph, false);
        for _ in 0..4 {
            run.frame(vec![]);
        }
        let frame = run.frame(vec![]);
        // A grip sits at its card's right end.
        let end = |name: &str| to_rect(grip_bounds(&frame, name)).right();
        let (reading, graph, recording) = (
            end("Move Reading"),
            end("Move Graph"),
            end("Move Recording"),
        );
        assert!(
            recording - graph > graph - reading,
            "the hidden graph's card is the wide one: {reading} {graph} {recording}"
        );
    }

    /// The section is closed until asked for; opened, it shows the layout
    /// in use, its tab marked, with the other two a tab away.
    #[test]
    fn the_layout_in_use_is_the_tab_shown() {
        let mut run = SettingsRun::new(1200.0, 900.0);
        run.ctx.enable_accesskit();
        run.frame(vec![]);
        let closed = run.frame(vec![]);
        let has = |frame: &SettingsFrame, text: &str| {
            frame
                .nodes
                .iter()
                .any(|(_, n)| n.label() == Some(text) || n.value() == Some(text))
        };
        assert!(!has(&closed, "Reset layouts"));

        let mut run = layout_editor_run();
        let open = run.frame(vec![]);
        for text in [
            "This window is 1400 pt wide: 2 columns from 700 pt, 3 from 1300 pt.",
            "1 column",
            "2 columns",
            "3 columns, in use",
            "Column 3",
            "Move Statistics using arrow keys: column 1, row 3 of 3",
            "Columns at this width:",
            "Reset layouts",
        ] {
            assert!(has(&open, text), "no {text:?}");
        }
        assert!(!has(&open, "Column 4"));
        // The other two are behind their tabs: one grip for the graph,
        // not three.
        let arrows = open
            .nodes
            .iter()
            .filter(|(_, n)| {
                n.label()
                    .is_some_and(|l| l.starts_with("Move Graph using arrow keys"))
            })
            .count();
        assert_eq!(arrows, 1);
    }

    /// The Reading row's sizes set the reading's size in the layout shown
    /// and in no other.
    #[test]
    fn the_reading_row_sets_the_readings_size() {
        let mut run = layout_editor_run();
        let sizes = |run: &SettingsRun| {
            run.app
                .settings
                .layouts
                .all()
                .clone()
                .map(|l| l.reading_zoom_pct)
        };
        assert_eq!(sizes(&run), [100, 100, 100]);
        click_label(&mut run, "Reading size 200%");
        assert_eq!(sizes(&run), [100, 100, 200]);
    }

    /// An arrow moves its panel in the layout in use and in no other, a
    /// tick hides it there, and Reset layouts puts everything back.
    #[test]
    fn the_layout_rows_arrange_the_layout_in_use() {
        use crate::settings::Panel;
        use crate::settings::layouts::Layouts;
        let mut run = layout_editor_run();
        let column_of = |run: &SettingsRun, layout: usize, panel| {
            let layout = &run.app.settings.layouts.all()[layout];
            layout
                .panels
                .iter()
                .find(|p| p.panel == panel)
                .map(|p| p.column)
        };
        assert_eq!(column_of(&run, 2, Panel::Recording), Some(2));
        key_on(
            &mut run,
            "Move Recording using arrow keys",
            egui::Key::ArrowLeft,
        );
        assert_eq!(column_of(&run, 2, Panel::Recording), Some(1));
        // The emptied column keeps its heading: an arrow's way back.
        let frame = run.frame(vec![]);
        node_bounds(&frame, "Column 3");
        assert!(
            frame
                .nodes
                .iter()
                .any(|(_, n)| n.value() == Some("Empty") || n.label() == Some("Empty")),
            "the empty column is not named"
        );
        // Side by side, right is to the foot of the next column.
        key_on(
            &mut run,
            "Move Statistics using arrow keys",
            egui::Key::ArrowRight,
        );
        let middle: Vec<Panel> = run.app.settings.layouts.all()[2]
            .column(1)
            .map(|p| p.panel)
            .collect();
        assert_eq!(middle, [Panel::Graph, Panel::Recording, Panel::Statistics]);
        assert_eq!(
            column_of(&run, 1, Panel::Statistics),
            Some(0),
            "another layout"
        );

        click_label(&mut run, "Statistics");
        let [_, two, three] = run.app.settings.layouts.all();
        assert!(!three.shows(Panel::Statistics));
        assert!(two.shows(Panel::Statistics), "another layout");

        // The reading's tick is not one to change.
        click_label(&mut run, "Reading");
        assert!(run.app.settings.shows(Panel::Reading));

        click_label(&mut run, "Reset layouts");
        assert_eq!(run.app.settings.layouts, Layouts::default());
    }

    /// An arrow keeps the keyboard's focus as its row moves, so a second
    /// press moves the panel again. And the closed section says which
    /// layout the window has.
    #[test]
    fn an_arrow_keeps_focus_as_its_row_moves() {
        use crate::settings::Panel;
        let mut run = SettingsRun::new(1200.0, 900.0);
        run.ctx.enable_accesskit();
        run.app.pick_layout(&run.ctx);
        run.frame(vec![]);
        let closed = run.frame(vec![]);
        let caption = "3 columns at this width: Reading \u{00B7} Specifications \u{00B7} \
                       Statistics  |  Graph  |  Recording";
        assert!(
            closed
                .nodes
                .iter()
                .any(|(_, n)| n.value() == Some(caption) || n.label() == Some(caption)),
            "the closed section does not say what it holds"
        );

        let mut run = layout_editor_run();
        key_on(
            &mut run,
            "Move Reading using arrow keys",
            egui::Key::ArrowDown,
        );
        key_on(
            &mut run,
            "Move Reading using arrow keys",
            egui::Key::ArrowDown,
        );
        // At the column's foot, down goes no further: not into the next.
        key_on(
            &mut run,
            "Move Reading using arrow keys",
            egui::Key::ArrowDown,
        );
        // Its grip says where it is now, for a screen reader to say.
        let frame = run.frame(vec![]);
        let place = frame
            .nodes
            .iter()
            .find_map(|(_, n)| n.label().filter(|l| l.starts_with("Move Reading")))
            .map(str::to_owned);
        assert_eq!(
            place.as_deref(),
            Some("Move Reading using arrow keys: column 1, row 3 of 3")
        );
        // And the move itself was said, in a live region.
        assert!(
            frame
                .nodes
                .iter()
                .any(|(_, n)| n.value() == Some("Reading: column 1, row 3 of 3")
                    && n.live() == Some(egui::accesskit::Live::Polite)),
            "the move is not announced"
        );
        let first: Vec<Panel> = run.app.settings.layouts.all()[2]
            .column(0)
            .map(|p| p.panel)
            .collect();
        assert_eq!(
            first,
            [Panel::Specifications, Panel::Statistics, Panel::Reading],
            "the second press did not reach the grip"
        );

        // Dragged by its grip onto the graph's card, above the graph.
        let frame = run.frame(vec![]);
        let from = to_rect(grip_bounds(&frame, "Move Reading using arrow keys")).center();
        let graph = to_rect(grip_bounds(&frame, "Move Graph using arrow keys"));
        let to = egui::pos2(graph.center().x - 40.0, graph.top());
        let [moved, pressed, _] = click_frames(from, egui::PointerButton::Primary);
        let [over, _, released] = click_frames(to, egui::PointerButton::Primary);
        run.frame(moved);
        run.frame(pressed);
        run.frame(vec![egui::Event::PointerMoved(from.lerp(to, 0.5))]);
        run.frame(over);
        run.frame_after(0.1, released);
        run.frame(vec![]);
        let middle: Vec<Panel> = run.app.settings.layouts.all()[2]
            .column(1)
            .map(|p| p.panel)
            .collect();
        assert_eq!(middle, [Panel::Reading, Panel::Graph]);
    }

    /// Too narrow for the columns side by side, the editor lists them one
    /// under another with the same grips, and down at a column's foot
    /// moves a panel to the top of the next: one row, not two.
    #[test]
    fn a_listed_column_hands_a_panel_to_the_next_ones_top() {
        use crate::settings::Panel;
        let mut run = layout_editor_run_at(420.0);
        // The harness picks the layout before its first frame has a size:
        // the three-column one, whose tab is then the one shown.
        assert_eq!(run.app.settings.layouts.columns_in_use(), 3);
        // One under another: the graph's row is under the statistics',
        // not beside it.
        for _ in 0..3 {
            run.frame(vec![]);
        }
        let frame = run.frame(vec![]);
        let row = |label: &str| to_rect(grip_bounds(&frame, label));
        let (statistics, graph) = (
            row("Move Statistics using arrow keys"),
            row("Move Graph using arrow keys"),
        );
        assert!(graph.top() > statistics.bottom() && graph.left() < statistics.right());
        key_on(
            &mut run,
            "Move Statistics using arrow keys",
            egui::Key::ArrowDown,
        );
        let middle: Vec<Panel> = run.app.settings.layouts.all()[2]
            .column(1)
            .map(|p| p.panel)
            .collect();
        assert_eq!(middle, [Panel::Statistics, Panel::Graph]);

        // Two columns, as cards or as a list: whichever it is, nothing
        // runs past the window's edge.
        click_label(&mut run, "2 columns");
        for _ in 0..3 {
            run.frame(vec![]);
        }
        let frame = run.frame(vec![]);
        let wide = frame
            .nodes
            .iter()
            .filter_map(|(_, n)| n.bounds())
            .map(to_rect)
            .filter(|rect| rect.right() > 420.5)
            .count();
        assert_eq!(wide, 0, "widgets run past the window's edge");
    }

    /// Picking a number of columns for this width moves the switch widths
    /// just far enough, the window takes that layout at once, and the tab
    /// shown follows it.
    #[test]
    fn the_columns_at_this_width_are_the_ones_picked() {
        let mut run = layout_editor_run();
        let switches = |run: &SettingsRun| {
            let layouts = &run.app.settings.layouts;
            (
                layouts.two_from,
                layouts.three_from,
                layouts.columns_in_use(),
            )
        };
        assert_eq!(switches(&run), (700.0, 1300.0, 3));
        click_label(&mut run, "2 columns in a window this wide");
        assert_eq!(switches(&run), (700.0, 1410.0, 2));
        // The tab shown follows: the two-column layout, whose changes show.
        let frame = run.frame(vec![]);
        let labelled = |text: &str| {
            frame
                .nodes
                .iter()
                .any(|(_, n)| n.label() == Some(text) || n.value() == Some(text))
        };
        assert!(labelled("Column 2") && !labelled("Column 3"));

        click_label(&mut run, "1 column in a window this wide");
        assert_eq!(switches(&run), (1410.0, 1420.0, 1));
        click_label(&mut run, "3 columns in a window this wide");
        assert_eq!(switches(&run), (1390.0, 1400.0, 3));
    }

    /// With neither the graph nor the recording ticked, the layout says it
    /// is the big meter.
    #[test]
    fn a_layout_without_graph_or_recording_says_it_is_the_big_meter() {
        let note = "Without the graph and the recording, the reading fills the window, \
                    with the specifications and the statistics under it.";
        let mut run = layout_editor_run();
        let has = |frame: &SettingsFrame| {
            frame
                .nodes
                .iter()
                .any(|(_, n)| n.label() == Some(note) || n.value() == Some(note))
        };
        click_label(&mut run, "Graph");
        assert!(!has(&run.frame(vec![])));
        click_label(&mut run, "Recording");
        assert!(has(&run.frame(vec![])));
    }

    /// A replay's frames come from the file whatever this row names — Connect
    /// re-opens the recording — so the row is pinned the way the clock flags
    /// pin it. Picking a meter used to save the choice and reconnect, and the
    /// session went on playing the file under the name of another meter.
    #[test]
    fn a_replay_pins_the_device_row() {
        let mut run = SettingsRun::new(1200.0, 900.0);
        run.app.source.replay = Some(crate::ReplaySource::fixture());
        run.ctx.enable_accesskit();
        run.frame(vec![]);
        let frame = run.frame(vec![]);

        let disabled = frame
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some("Device"))
            .map(|(_, n)| n.is_disabled())
            .expect("the Device row is drawn");
        assert!(disabled, "the list is still pickable during a replay");
        // And the row says how to get the choice back.
        node_bounds(&frame, "(restart without --replay to pick a meter)");
    }

    /// A pick while the meter opens would start a second open on it, so
    /// the Device row and the mock's chips wait until it is done.
    #[test]
    fn the_device_rows_wait_for_a_connect() {
        let mut run = SettingsRun::new(1200.0, 900.0);
        run.app.settings.shared.device_family = dmm_lib::mock::MOCK.id.to_string();
        run.app.connection.state = crate::app::ConnectionState::Connecting;
        run.ctx.enable_accesskit();
        run.frame(vec![]);
        let frame = run.frame(vec![]);
        let disabled = |label: &str| {
            frame
                .nodes
                .iter()
                .find(|(_, n)| n.label() == Some(label))
                .map(|(_, n)| n.is_disabled())
                .unwrap_or_else(|| panic!("no {label:?} widget"))
        };
        assert!(disabled("Device"), "the list is pickable while connecting");
        let auto = tr!(crate::l10n::english(), "settings-mock-auto", pinned = "no").into_owned();
        assert!(
            disabled(&auto),
            "the mock chips are pickable while connecting"
        );
    }

    /// The groups in the panel's order: the meter, what is kept, the
    /// panels, the window, how a screen reader hears the reading, then how
    /// it looks.
    #[test]
    fn the_settings_groups_run_meter_first_appearance_last() {
        let mut run = SettingsRun::new(1200.0, 900.0);
        run.ctx.enable_accesskit();
        run.frame(vec![]);
        let frame = run.frame(vec![]);
        let rows = [
            "Device",
            "Bluetooth device",
            "Auto-connect on start",
            // Not "Every reading", which Screen reader updates offers too.
            "100ms",
            "100K",
            "Layout",
            "Specifications:",
            "30%",
            "Always on top",
            "Check for new versions",
            "Never",
            "Dark",
            "Default",
            "Customize colors",
            "Patterned",
        ];
        let tops = rows.map(|label| node_bounds(&frame, label).y0);
        for (pair, tops) in rows.windows(2).zip(tops.windows(2)) {
            assert!(tops[0] < tops[1], "{} is not above {}", pair[0], pair[1]);
        }
    }

    /// **Screen reader updates** picks the pace, Never included, and its checkbox
    /// focus only; the reading takes both.
    #[test]
    fn an_announce_chip_sets_the_pace() {
        let mut run = SettingsRun::new(1200.0, 900.0);
        run.ctx.enable_accesskit();
        run.frame(vec![]);
        assert_eq!(run.app.settings.announce_interval_secs, Some(5));
        for (chip, want) in [("Never", None), ("30s", Some(30))] {
            let frame = run.frame(vec![]);
            let b = node_bounds(&frame, chip);
            run.click(to_rect(b).center());
            assert_eq!(run.app.settings.announce_interval_secs, want, "{chip}");
            assert_eq!(
                run.app.reading_state().announce,
                crate::a11y::AnnouncePolicy::new(want, false),
                "{chip}"
            );
        }
        let frame = run.frame(vec![]);
        let b = node_bounds(&frame, "Only while the reading has focus");
        run.click(to_rect(b).center());
        assert!(run.app.settings.announce_only_focused);
        assert!(run.app.reading_state().announce.focus_only);
    }

    /// Clicking the preset in use keeps its customizations in both modes;
    /// picking another clears them, as the caption under the chips says.
    #[test]
    fn the_preset_in_use_clicked_again_keeps_its_colours() {
        let mut run = SettingsRun::new(1200.0, 900.0);
        run.ctx.enable_accesskit();
        let custom = Some(crate::settings::HexColor(egui::Color32::from_rgb(
            0x12, 0x34, 0x56,
        )));
        run.app.settings.color_overrides.dark.background = custom;
        run.app.settings.color_overrides.light.background = custom;
        run.frame(vec![]);
        let frame = run.frame(vec![]);
        let b = node_bounds(&frame, "Default (customized)");
        run.click(to_rect(b).center());
        assert_eq!(run.app.settings.color_overrides.dark.background, custom);
        assert_eq!(run.app.settings.color_overrides.light.background, custom);

        let frame = run.frame(vec![]);
        let b = node_bounds(&frame, "High Contrast");
        run.click(to_rect(b).center());
        assert_eq!(
            run.app.settings.color_preset,
            crate::settings::ColorPreset::HighContrast
        );
        assert_eq!(run.app.settings.color_overrides.dark.background, None);
        assert_eq!(run.app.settings.color_overrides.light.background, None);
    }

    /// With English alone there is nothing to pick: no Language row.
    #[test]
    fn the_language_row_hides_with_one_language() {
        let mut run = SettingsRun::new(1200.0, 900.0);
        run.ctx.enable_accesskit();
        run.frame(vec![]);
        let frame = run.frame(vec![]);
        assert!(
            !frame
                .nodes
                .iter()
                .any(|(_, n)| n.label() == Some("Language")),
            "the Language row is drawn"
        );
    }

    /// The languages a test offers: one reviewed, two machine-translated,
    /// the second without a translation of its mark.
    static LANGUAGES: [dmm_shared::l10n::Language; 4] = [
        dmm_shared::l10n::EN_US,
        dmm_shared::l10n::Language {
            id: "fr-CA",
            native_name: "Français",
            reviewed: true,
        },
        dmm_shared::l10n::Language {
            id: "pt-PT",
            native_name: "Português (Brasil)",
            reviewed: false,
        },
        dmm_shared::l10n::Language {
            id: "de",
            native_name: "Deutsch",
            reviewed: false,
        },
    ];

    /// A settings run offering [`LANGUAGES`], whose few translations come
    /// from an override folder, as a translator's would. Their locales are
    /// ones the app doesn't ship, so no built-in file answers for them.
    fn multilingual_run(dir: &std::path::Path) -> SettingsRun {
        let files = [
            (
                "fr-CA",
                "settings-language = Langue (Language):\n    .a11y = Langue\nsettings-zoom = Zoom :\n",
            ),
            (
                "pt-PT",
                "settings-language = Idioma (Language):\n    .a11y = Idioma\nsettings-language-unreviewed = Tradução automática, ainda não revisada.\n\
                 settings-language-machine-translated = tradução automática\n\
                 settings-language-machine-translated-entry = { $language }, tradução automática\n",
            ),
        ];
        for (locale, text) in files {
            std::fs::create_dir_all(dir.join(locale).join("gui")).unwrap();
            std::fs::write(dir.join(locale).join("gui/settings.ftl"), text).unwrap();
        }
        let mut run = SettingsRun::new(1200.0, 900.0);
        run.app.speech.languages = &LANGUAGES;
        run.app.speech.options.override_dir = Some(dir.to_path_buf());
        run.ctx.enable_accesskit();
        run.frame(vec![]);
        run
    }

    /// A setting written loosely, as a hand edit might, shows as the
    /// language it resolves to; one naming no language on offer as System.
    #[test]
    fn a_loose_setting_shows_as_its_language() {
        let mut run = SettingsRun::new(1200.0, 900.0);
        run.app.speech.languages = &LANGUAGES;
        for (setting, picked) in [
            ("fr-FR", Some("fr-CA")),
            ("fr_FR.UTF-8", Some("fr-CA")),
            ("pt", Some("pt-PT")),
            ("xx", None),
            ("", None),
        ] {
            run.app.settings.shared.language = setting.to_string();
            let shown = match run.app.language_choice() {
                LanguageChoice::Language(l) => Some(l.id),
                LanguageChoice::System => None,
            };
            assert_eq!(shown, picked, "{setting:?}");
        }
    }

    /// A second language brings the row, first of the window group, with
    /// System naming what the system speaks.
    #[test]
    fn a_second_language_shows_the_row_above_zoom() {
        let dir = tempfile::tempdir().unwrap();
        let mut run = multilingual_run(dir.path());
        let frame = run.frame(vec![]);
        let (_, node) = frame
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some("Language"))
            .expect("the Language box");
        assert_eq!(node.value(), Some("System (English)"));
        let row = node_bounds(&frame, "Language:").y0;
        assert!(
            node_bounds(&frame, "Layout").y0 < row,
            "not in the window group"
        );
        assert!(row < node_bounds(&frame, "30%").y0, "not above Zoom");
        assert!(
            !frame
                .nodes
                .iter()
                .any(|(_, n)| n.value() == Some("Machine-translated, not yet reviewed.")),
            "the notice shows for English"
        );
    }

    /// Picking a language from the keyboard saves it and speaks it from the
    /// next frame on, the fonts swapped once for it; a machine-translated
    /// one is marked in the list in its own words, and adds its notice.
    #[test]
    fn picking_a_language_switches_the_window() {
        let dir = tempfile::tempdir().unwrap();
        let mut run = multilingual_run(dir.path());
        let mut reached = false;
        for _ in 0..120 {
            let frame = run.frame(key_tap(egui::Key::Tab));
            if focused_on(&frame, "Language") {
                reached = true;
                break;
            }
        }
        assert!(reached, "Tab never reached the Language box");
        run.frame(key_tap(egui::Key::Space));
        let frame = run.frame(vec![]);
        assert!(
            focused_on(&frame, "System (English)"),
            "focus is not on the live entry"
        );
        // A machine-translated language is marked in its own words, else in
        // English, whatever the window speaks.
        for spoken in [
            "Português (Brasil), tradução automática",
            "Deutsch, machine-translated",
        ] {
            assert!(
                frame.nodes.iter().any(|(_, n)| n.label() == Some(spoken)),
                "no entry named {spoken}"
            );
        }
        // System, English, then Français.
        run.frame(key_tap(egui::Key::ArrowDown));
        run.frame(key_tap(egui::Key::ArrowDown));
        run.frame(key_tap(egui::Key::Enter));
        let mut frame = run.frame(vec![]);
        for _ in 0..3 {
            frame = run.frame(vec![]);
        }
        assert_eq!(run.app.settings.shared.language, "fr-CA");
        assert_eq!(run.app.l10n.language().id, "fr-CA");
        node_bounds(&frame, "Langue (Language):");
        node_bounds(&frame, "Zoom :");
        // What the file lacks stays English.
        node_bounds(&frame, "Always on top");
        assert_eq!(run.app.speech.font_installs, 1, "fonts swapped per frame");

        run.app
            .choose_language(&run.ctx.clone(), LanguageChoice::Language(&LANGUAGES[2]));
        let frame = run.frame(vec![]);
        node_bounds(&frame, "Idioma (Language):");
        node_bounds(&frame, "Tradução automática, ainda não revisada.");
        assert_eq!(run.app.speech.font_installs, 2);

        // Back to System: English again, the setting empty.
        run.app
            .choose_language(&run.ctx.clone(), LanguageChoice::System);
        let frame = run.frame(vec![]);
        assert_eq!(run.app.settings.shared.language, "");
        node_bounds(&frame, "Language:");
        assert_eq!(run.app.speech.font_installs, 3);
    }

    /// Customize colors opens near the foot of the panel, below the fold of a
    /// short window: once open, the rows scroll to show it, header first.
    #[test]
    fn opening_customize_colors_scrolls_it_into_view() {
        let mut run = SettingsRun::new(1200.0, 590.0);
        run.ctx.enable_accesskit();
        run.frame(vec![]);
        let frame = run.frame(vec![]);
        assert_eq!(frame.scrolled.state.clamped_offset(), egui::Vec2::ZERO);
        let header = node_bounds(&frame, "Customize colors");
        run.click(Pos2::new(
            ((header.x0 + header.x1) / 2.0) as f32,
            ((header.y0 + header.y1) / 2.0) as f32,
        ));
        // Open, then the scroll's animation, a second a frame.
        for _ in 0..3 {
            run.frame(vec![]);
        }
        let frame = run.frame(vec![]);
        let inner = frame.scrolled.inner_rect;
        assert!(
            frame.scrolled.state.clamped_offset().y > 0.0,
            "nothing scrolled: content {:?} in {inner:?}",
            frame.scrolled.content_size
        );
        let header = node_bounds(&frame, "Customize colors");
        assert!(
            header.y0 >= f64::from(inner.top()) - 1.0,
            "the header is scrolled off the top: {header:?} in {inner:?}"
        );
        // And the swatches are on screen below it.
        let background = node_bounds(&frame, "Background");
        assert!(
            background.y1 <= f64::from(inner.bottom()) + 1.0,
            "the first swatch is below the fold: {background:?} in {inner:?}"
        );
    }

    /// The connection checkboxes share a row, and so do the window's two.
    /// On a narrow window each moves down whole rather than folding its
    /// label a word to a line, with the longest labels they can carry.
    #[test]
    fn the_merged_checkbox_rows_wrap_a_checkbox_at_a_time() {
        let bluetooth = format!(
            "{} (--no-bluetooth)",
            crate::l10n::english().help().bluetooth_setting()
        );
        let meter = [
            "Auto-connect on start",
            "Show device name on connect (beeps)",
            bluetooth.as_str(),
        ];
        let window = ["Always on top", "Hide window decorations"];
        for width in [1200.0, 400.0] {
            let mut run = SettingsRun::new(width, 1600.0);
            run.app.settings.overrides.bluetooth = Some(true);
            run.ctx.enable_accesskit();
            run.frame(vec![]);
            let frame = run.frame(vec![]);
            let line = f64::from(frame.ctx.global_style().spacing.interact_size.y);
            for label in meter.iter().chain(&window) {
                let b = node_bounds(&frame, label);
                assert!(
                    b.y1 - b.y0 <= line + 0.5,
                    "{label:?} folds at {width}: {b:?}"
                );
                assert!(b.x1 <= f64::from(width), "{label:?} runs off: {b:?}");
            }
            if width == 1200.0 {
                for row in [&meter[..], &window[..]] {
                    let first = node_bounds(&frame, row[0]).y0;
                    for label in &row[1..] {
                        assert_eq!(node_bounds(&frame, label).y0, first, "{label:?}");
                    }
                }
            }
        }
    }

    /// On Wayland the note on the greyed Always on top follows it on its
    /// line, and ends the row: Hide window decorations comes before them.
    #[test]
    fn the_wayland_note_follows_always_on_top() {
        let note = tr!(crate::l10n::english(), "settings-always-on-top-wayland").into_owned();
        for width in [1200.0, 700.0, 400.0] {
            let mut run = SettingsRun::new(width, 1600.0);
            run.app.on_wayland = true;
            run.ctx.enable_accesskit();
            run.frame(vec![]);
            let frame = run.frame(vec![]);
            let [hide, on_top, note] = ["Hide window decorations", "Always on top", note.as_str()]
                .map(|label| node_bounds(&frame, label));
            for b in [hide, on_top, note] {
                assert!(b.x1 <= f64::from(width), "runs off at {width}: {b:?}");
            }
            assert_eq!(hide.y0, on_top.y0, "the checkboxes split at {width}");
            assert!(hide.x1 <= on_top.x0, "out of order at {width}");
            // A note that wraps spans the row from its left edge, so it is
            // placed by where it starts: on the checkbox's line.
            assert_eq!(note.y0, on_top.y0, "the note left the line at {width}");
        }
    }

    /// Open Customize colors in `run`, and return the frame it is open in.
    fn open_customize_colors(run: &mut SettingsRun) -> SettingsFrame {
        run.ctx.enable_accesskit();
        run.frame(vec![]);
        let frame = run.frame(vec![]);
        let header = node_bounds(&frame, "Customize colors");
        run.click(Pos2::new(
            ((header.x0 + header.x1) / 2.0) as f32,
            ((header.y0 + header.y1) / 2.0) as f32,
        ));
        run.frame(vec![]);
        run.frame(vec![])
    }

    fn has_node(frame: &SettingsFrame, text: &str) -> bool {
        frame
            .nodes
            .iter()
            .any(|(_, n)| n.label() == Some(text) || n.value() == Some(text))
    }

    /// Reset colors and Save as theme show once a colour is changed, and
    /// not before: with nothing changed there is nothing to reset or save.
    #[test]
    fn the_colour_buttons_wait_for_a_change() {
        let mut run = SettingsRun::new(1200.0, 1200.0);
        let frame = open_customize_colors(&mut run);
        node_bounds(&frame, "Background");
        assert!(!has_node(&frame, "Reset colors"));
        assert!(!has_node(&frame, "Save as theme\u{2026}"));

        *crate::theme::PaletteField::Background
            .override_slot(&mut run.app.settings.color_overrides.dark) =
            Some(crate::settings::HexColor(egui::Color32::from_rgb(1, 2, 3)));
        let frame = run.frame(vec![]);
        assert!(has_node(&frame, "Reset colors"));
        assert!(has_node(&frame, "Save as theme\u{2026}"));
    }

    /// The AccessKit nodes in reading order: depth first from the roots,
    /// children in the order they were added — the order a screen reader
    /// walks them.
    fn reading_order(frame: &SettingsFrame) -> Vec<egui::accesskit::NodeId> {
        let children: std::collections::HashSet<_> = frame
            .nodes
            .iter()
            .flat_map(|(_, n)| n.children().iter().copied())
            .collect();
        let mut todo: Vec<_> = frame
            .nodes
            .iter()
            .map(|(id, _)| *id)
            .filter(|id| !children.contains(id))
            .collect();
        todo.reverse();
        let mut order = Vec::new();
        while let Some(id) = todo.pop() {
            order.push(id);
            if let Some((_, n)) = frame.nodes.iter().find(|(nid, _)| *nid == id) {
                todo.extend(n.children().iter().rev().copied());
            }
        }
        order
    }

    /// A screen reader meets the caption with the header it sits beside,
    /// before the swatches — not after every one of them, where a child
    /// drawn once the section was done had put it.
    #[test]
    fn the_editing_caption_is_read_before_the_swatches() {
        let mut run = SettingsRun::new(1200.0, 1200.0);
        let frame = open_customize_colors(&mut run);
        let order = reading_order(&frame);
        let at = |text: &str| {
            let (id, _) = frame
                .nodes
                .iter()
                .find(|(_, n)| n.label() == Some(text) || n.value() == Some(text))
                .unwrap_or_else(|| panic!("no {text:?} node"));
            order
                .iter()
                .position(|o| o == id)
                .expect("every node is in the tree")
        };
        let header = at("Customize colors");
        let caption = at("(editing dark theme colors)");
        let background = at("Background");
        assert!(
            header < caption && caption < background,
            "read as header {header}, caption {caption}, first swatch {background}"
        );
    }

    /// Reset colors goes once there is nothing left to reset. Pressed from
    /// the keyboard, it hands focus to the section's header, so the next Tab
    /// carries on from there rather than from the top of the window.
    #[test]
    fn reset_colors_leaves_the_focus_on_the_section() {
        let mut run = SettingsRun::new(1200.0, 1200.0);
        *crate::theme::PaletteField::Background
            .override_slot(&mut run.app.settings.color_overrides.dark) =
            Some(crate::settings::HexColor(egui::Color32::from_rgb(1, 2, 3)));
        open_customize_colors(&mut run);
        let mut on_reset = false;
        for _ in 0..120 {
            let frame = run.frame(key_tap(egui::Key::Tab));
            if focused_on(&frame, "Reset colors") {
                on_reset = true;
                break;
            }
        }
        assert!(on_reset, "Tab never reached Reset colors");
        run.frame(key_tap(egui::Key::Enter));
        let frame = run.frame(vec![]);
        assert!(
            !has_node(&frame, "Reset colors"),
            "the reset did not happen"
        );
        assert!(
            focused_on(&frame, "Customize colors"),
            "the focus did not land on the section's header"
        );
    }

    /// The open section names the palette it edits beside its header, not
    /// on a line of its own under it.
    #[test]
    fn the_editing_caption_sits_beside_the_header() {
        let mut run = SettingsRun::new(1200.0, 1200.0);
        let frame = open_customize_colors(&mut run);
        let header = node_bounds(&frame, "Customize colors");
        let caption = node_bounds(&frame, "(editing dark theme colors)");
        assert!(
            caption.y0 >= header.y0 && caption.y1 <= header.y1,
            "the caption left the header's line: {caption:?} by {header:?}"
        );
        assert!(caption.x0 >= header.x1, "{caption:?} overlaps {header:?}");
        // And the swatches start under the header, not a caption line lower.
        let background = node_bounds(&frame, "Background");
        let line = f64::from(frame.ctx.global_style().spacing.interact_size.y);
        assert!(
            background.y0 < header.y1 + line,
            "a line is left between the header and the swatches: {background:?}"
        );
    }

    /// A zoom picked on a short window reflows every row at the new scale
    /// under the same scroll offset: the Zoom row is followed back into view,
    /// whether a chip was clicked or the zoom came from a shortcut.
    #[test]
    fn the_zoom_row_stays_in_view_after_a_zoom_change() {
        let zoom_row_in_view = |run: &mut SettingsRun, label: &str| {
            for _ in 0..4 {
                run.frame(vec![]);
            }
            let frame = run.frame(vec![]);
            let chip = node_bounds(&frame, label);
            let inner = frame.scrolled.inner_rect;
            assert!(
                chip.y0 >= f64::from(inner.top()) - 1.0
                    && chip.y1 <= f64::from(inner.bottom()) + 1.0,
                "{label} at {chip:?} is outside the {inner:?} viewport"
            );
        };
        let mut run = SettingsRun::new(1200.0, 520.0);
        run.ctx.enable_accesskit();
        run.frame(vec![]);
        let frame = run.frame(vec![]);
        let chip = node_bounds(&frame, "200%");
        run.click(Pos2::new(
            ((chip.x0 + chip.x1) / 2.0) as f32,
            ((chip.y0 + chip.y1) / 2.0) as f32,
        ));
        assert_eq!(run.app.settings.zoom_pct, 200);
        zoom_row_in_view(&mut run, "200%");

        // Ctrl+Plus, as the shortcut sets it.
        run.app.settings.zoom_pct = 240;
        zoom_row_in_view(&mut run, "240%");
    }

    #[test]
    fn the_scroller_spans_the_panel() {
        let frame = settings_panel(400.0, 220.0);
        let right = frame.scrolled.inner_rect.right();
        assert!(right >= 400.0 - 24.0, "scroller ends at {right} pt of 400");
    }
}
