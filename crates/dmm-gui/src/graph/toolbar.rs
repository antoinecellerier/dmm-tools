//! The graph's toolbar: the time windows, the analysis toggles, and the text
//! fields feeding them. The row between the two, the **Plot:** and **Show:**
//! groups, is [`super::series`].

use dmm_shared::l10n::Localizer;
use dmm_shared::{input, tr, tr_keys};
use eframe::egui::{self, Ui};

use super::field::{Mark, Undrawn};
use super::{Graph, GraphAction, KeyText, ReadingDigits, TIME_WINDOWS};
use crate::a11y::ResponseA11yExt;
use crate::text_marks::{self, MarkStyle, TextMark};

/// The cursor readout's text size: the floor `.claude/rules/gui.md` sets.
const READOUT_SIZE: f32 = 11.0;
use crate::app::Sizing;
use crate::theme::ThemeColors;

/// One toolbar chip: a `selectable_label` showing `on`'s state, with hover
/// text, reporting whether it was clicked and changing nothing itself.
///
/// What the click does is the caller's, so that a chip whose flip carries
/// side effects can run the same method its keyboard shortcut does.
fn chip(ui: &mut Ui, on: bool, label: &str, hover: &str) -> bool {
    ui.selectable_label(on, label)
        .on_hover_text(hover)
        .clicked()
}

/// How wide a chip showing `text` is, known before it is drawn, so a row
/// can tell whether a group would wrap.
pub(super) fn chip_width(ui: &Ui, text: impl Into<egui::WidgetText>) -> f32 {
    text.into()
        .into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            egui::TextStyle::Button,
        )
        .size()
        .x
        + 2.0 * ui.spacing().button_padding.x
}

/// What the time-window list shows: the preset's own label, or for a span
/// the minimap or a zoom set, that span as the time axis writes it, to a
/// tenth of a second under ten.
fn window_label(secs: f64, preset: Option<usize>) -> String {
    match preset {
        Some(i) => TIME_WINDOWS[i].1.to_string(),
        None if secs < 10.0 => format!("{secs:.1}s"),
        None => super::time::format_time_label(secs),
    }
}

/// The gap between the first row's groups.
const VIEW_GAP: f32 = 6.0;

/// The width a run of widgets takes on one line, added up as they are drawn,
/// whichever lines a narrow row wraps them onto.
struct RowWidth {
    width: f32,
    spacing: f32,
}

impl RowWidth {
    fn new(ui: &Ui) -> Self {
        Self {
            width: 0.0,
            spacing: ui.spacing().item_spacing.x,
        }
    }

    /// A widget, and the gap after it.
    fn add(&mut self, response: &egui::Response) {
        self.width += response.rect.width() + self.spacing;
    }

    /// Space added between widgets.
    fn space(&mut self, width: f32) {
        self.width += width;
    }

    /// The run's width, without the gap after its last widget.
    fn width(&self) -> f32 {
        (self.width - self.spacing).max(0.0)
    }
}

/// A [`chip`] over a plain flag, flipped in place when clicked.
///
/// Returns whether it was clicked, so a caller with extra work to do on the
/// transition can see it — the flag is already flipped by then, so such a
/// caller tests the *new* state.
fn toggle_chip(ui: &mut Ui, on: &mut bool, label: &str, hover: &str) -> bool {
    let clicked = chip(ui, *on, label, hover);
    if clicked {
        *on = !*on;
    }
    clicked
}

/// One toolbar text entry: a fixed-width single-line edit with hint and hover
/// text, under `id`, whose focus a field asks before it is drawn. Parsing
/// stays at the call site — each field accepts a different shape of value —
/// and so does the response, which the reference field also takes the focus
/// from.
fn text_field(
    ui: &mut Ui,
    id: egui::Id,
    text: &mut String,
    width: f32,
    hint: &str,
    hover: &str,
) -> egui::Response {
    let resp = ui.add(text_edit(id, text, width, hint, ui));
    field_cues(ui, resp, hover)
}

/// The edit [`text_field`] draws, for a field that lays its text out itself.
fn text_edit<'t>(
    id: egui::Id,
    text: &'t mut String,
    width: f32,
    hint: &str,
    ui: &Ui,
) -> egui::TextEdit<'t> {
    egui::TextEdit::singleline(text)
        .id(id)
        .desired_width(width)
        // The buttons' padding rather than egui's 2 pt, so a field
        // showing up beside them doesn't make its row taller and shift
        // the graph below.
        .margin(ui.spacing().button_padding)
        .hint_text(hint)
}

/// A [`text_field`] holding one number, its entry marked when it doesn't
/// read as one, which leaves the value in force as it is
/// ([`crate::text_marks`]); the hover says why.
#[allow(
    clippy::too_many_arguments,
    reason = "text_field's six, and what judging a number needs"
)]
fn number_field(
    ui: &mut Ui,
    id: egui::Id,
    text: &mut String,
    width: f32,
    hint: &str,
    hover: &str,
    l10n: &Localizer,
    error: egui::Color32,
) -> egui::Response {
    let font_id = egui::TextStyle::Body.resolve(ui.style());
    let margin = ui.spacing().button_padding;
    let judge = |t: &str| {
        let t = t.trim();
        let reads = t.is_empty() || t.parse::<f64>().is_ok_and(f64::is_finite);
        (!reads).then(|| (MarkStyle::Unread, input::not_a_number(l10n, t).into_owned()))
    };
    let (output, why) = text_marks::show_judged(
        ui,
        text,
        // As `text_edit` sets one up.
        |edit| {
            edit.id(id)
                .desired_width(width)
                .margin(margin)
                .hint_text(hint)
        },
        &font_id,
        error,
        &judge,
    );
    let hover = match why {
        Some(why) => format!("{hover}\n{why}"),
        None => hover.to_string(),
    };
    field_cues(ui, output.response.response, &hover)
}

/// The focus ring and hover text every toolbar field has.
fn field_cues(ui: &Ui, resp: egui::Response, hover: &str) -> egui::Response {
    // egui's own focused frame is invisible under a pinned Accent; the ring
    // is the field's only keyboard cue then (`a11y::paint_focus_ring`).
    crate::a11y::paint_focus_ring(ui, &resp);
    resp.on_hover_text(hover)
}

/// The hover text's line for an entry that draws no line, saying why.
fn mark_text(l10n: &Localizer, text: &str, m: &Mark) -> String {
    let entry = &text[m.span.clone()];
    match &m.why {
        Undrawn::NotANumber => tr!(l10n, "graph-ref-not-a-number", entry = entry).into_owned(),
        Undrawn::UnknownUnit => tr!(l10n, "graph-ref-unknown-unit", entry = entry).into_owned(),
        Undrawn::OtherQuantity(unit) if unit.is_empty() => {
            tr!(l10n, "graph-ref-other-quantity-unitless", entry = entry).into_owned()
        }
        Undrawn::OtherQuantity(unit) => tr!(
            l10n,
            "graph-ref-other-quantity",
            entry = entry,
            unit = unit.as_str()
        )
        .into_owned(),
    }
}

/// The toolbar fields' ids. Those a decade step re-expresses say by their
/// focus whether their text can be rewritten (see `field.rs`).
pub(super) const Y_MIN_FIELD: &str = "graph-y-min-field";
pub(super) const Y_MAX_FIELD: &str = "graph-y-max-field";
pub(super) const REF_FIELD: &str = "graph-ref-field";
const ENVELOPE_FIELD: &str = "graph-envelope-window-field";

impl Graph {
    /// Render the toolbar. Row 1: time presets, LIVE, Y-axis, Reset Zoom.
    /// Row 2, present only for meters that send sub-values: the boxed
    /// **Plot:** and **Show:** groups ([`super::series`]). Row 3: the
    /// analysis overlays (Mean, Min/Max, Histogram, Ref, Cursors).
    ///
    /// The series controls get a row of their own rather than sharing one
    /// with the analysis toggles: inline, nothing distinguished the two kinds
    /// of control for a user who didn't already know them. The rows now read
    /// view → what is plotted → what is drawn over it. Each uses
    /// `horizontal_wrapped` so items wrap instead of clipping.
    pub(super) fn show_toolbar(
        &mut self,
        ui: &mut Ui,
        l10n: &Localizer,
        tc: &ThemeColors,
        digits: ReadingDigits,
    ) {
        // Captions ("Plot:") and labels level with the chips beside them;
        // the plot below keeps the column's own row height.
        let row = ui.spacing().interact_size.y;
        Sizing::rows_fit_controls(ui);
        self.show_toolbar_rows(ui, l10n, tc, digits);
        ui.spacing_mut().interact_size.y = row;
    }

    fn show_toolbar_rows(
        &mut self,
        ui: &mut Ui,
        l10n: &Localizer,
        tc: &ThemeColors,
        digits: ReadingDigits,
    ) {
        // Row 1
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = Sizing::of(ui.ctx()).gap(2.0);
            self.show_view_row(ui, l10n, tc);
        });

        // Row 2: what is plotted, and what is drawn beside it. Skipped
        // entirely for single-display meters, which keep the two-row toolbar.
        self.show_series_row(ui, l10n, tc, digits);

        // Row 3
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = Sizing::of(ui.ctx()).gap(2.0);
            self.show_analysis_row(ui, l10n, tc);
        });
    }

    /// The toolbar's first row: the time windows, LIVE, the Y axis's Auto or
    /// Fixed with its range, and Reset Zoom.
    ///
    /// While the row would wrap, the windows' chips collapse into one list.
    /// Decided from the chips' text and the rest of the row as last frame
    /// drew it, which the list leaves as it is: the choice never flips back
    /// and forth.
    fn show_view_row(&mut self, ui: &mut Ui, l10n: &Localizer, tc: &ThemeColors) {
        let cycle_keys = self
            .key_text
            .pair(GraphAction::WindowShorter, GraphAction::WindowLonger);
        let spacing = ui.spacing().item_spacing.x;
        let chips: f32 = TIME_WINDOWS
            .iter()
            .map(|&(_, label)| chip_width(ui, label) + spacing)
            .sum();
        let room = ui.available_size_before_wrap().x;
        // The rest counts the gap it starts with.
        if chips + self.view_row_rest > room {
            self.show_window_list(ui, l10n, &cycle_keys);
        } else {
            for &(secs, label) in TIME_WINDOWS {
                let tooltip = tr_keys!(
                    l10n,
                    "graph-window.hover",
                    keys = &cycle_keys,
                    window = label
                );
                if ui
                    .selectable_label((self.time_window_secs - secs).abs() < 0.1, label)
                    .on_hover_text(tooltip)
                    .clicked()
                {
                    self.set_time_window(secs);
                }
            }
        }
        let mut rest = RowWidth::new(ui);

        ui.add_space(VIEW_GAP);
        rest.space(VIEW_GAP);

        // On: the selected fill and text colour come from `selected`, like the
        // presets beside it. Off: dimmed text in a plain frame, so it still
        // reads as a button.
        let live_text = egui::RichText::new(tr!(l10n, "graph-live")).small();
        let live_text = if self.live {
            live_text
        } else {
            live_text.color(ui.visuals().weak_text_color())
        };
        let live_resp = ui
            .add(egui::Button::new(live_text).selected(self.live))
            .on_hover_text(tr_keys!(
                l10n,
                "graph-live.hover",
                keys = self.key_text.of(GraphAction::JumpToLive)
            ));
        rest.add(&live_resp);
        if live_resp.clicked() {
            if self.live {
                self.leave_live();
            } else {
                self.set_live(true);
            }
        }

        ui.add_space(VIEW_GAP);
        rest.space(VIEW_GAP);

        let (y_label, y_tooltip) = if self.y_axis.fixed {
            (tr!(l10n, "graph-y-fixed"), tr!(l10n, "graph-y-fixed.hover"))
        } else {
            (tr!(l10n, "graph-y-auto"), tr!(l10n, "graph-y-auto.hover"))
        };
        // The chip has already flipped the flag, so `self.y_axis.fixed` below
        // reads "fixed mode was just switched on".
        let y_chip = ui
            .selectable_label(self.y_axis.fixed, y_label.as_ref())
            .on_hover_text(y_tooltip.as_ref());
        rest.add(&y_chip);
        if y_chip.clicked() {
            self.y_axis.fixed = !self.y_axis.fixed;
            if self.y_axis.fixed {
                self.pin_y_axes_to_view();
            }
        }
        if self.y_axis.fixed {
            let field_width = 50.0;
            // A decade step rewrites a field's text only once it isn't being
            // typed in.
            let ids = (egui::Id::unique(Y_MIN_FIELD), egui::Id::unique(Y_MAX_FIELD));
            if !ui.memory(|m| m.has_focus(ids.0)) {
                self.y_axis.min.flush();
            }
            if !ui.memory(|m| m.has_focus(ids.1)) {
                self.y_axis.max.flush();
            }
            let error = tc.status_error();
            let min = number_field(
                ui,
                ids.0,
                self.y_axis.min.text_mut(),
                field_width,
                &tr!(l10n, "graph-y-min"),
                &tr!(l10n, "graph-y-min.hover"),
                l10n,
                error,
            );
            rest.add(&min);
            rest.add(
                &ui.label(
                    egui::RichText::new("..")
                        .small()
                        .color(ui.visuals().weak_text_color()),
                ),
            );
            let max = number_field(
                ui,
                ids.1,
                self.y_axis.max.text_mut(),
                field_width,
                &tr!(l10n, "graph-y-max"),
                &tr!(l10n, "graph-y-max.hover"),
                l10n,
                error,
            );
            rest.add(&max);
            let (changed_min, changed_max) = (min.changed(), max.changed());
            // The unit the bounds are in, the plotted one: it moves a prefix
            // with an auto-range step, and the numbers with it.
            if let Some(unit) = self.plotted_unit_if_any().filter(|u| !u.is_empty()) {
                rest.add(
                    &ui.label(
                        egui::RichText::new(unit)
                            .small()
                            .color(ui.visuals().weak_text_color()),
                    ),
                );
            }
            if changed_min && self.y_axis.min.parse() {
                self.y_axis.user_set = true;
            }
            if changed_max && self.y_axis.max.parse() {
                self.y_axis.user_set = true;
            }
        }

        ui.add_space(VIEW_GAP);
        rest.space(VIEW_GAP);

        let zoomed = self.is_view_zoomed();
        let reset = ui
            .add_enabled(zoomed, egui::Button::new(tr!(l10n, "graph-reset-zoom")))
            .on_hover_text(tr!(l10n, "graph-reset-zoom.hover"))
            .on_disabled_hover_text(tr!(l10n, "graph-reset-zoom.hover-disabled"));
        rest.add(&reset);
        if reset.clicked() {
            self.reset_view();
        }
        // Next frame's choice between the windows' chips and their list;
        // drawn again at once when it moves, rather than at the next input.
        let rest = rest.width();
        if (rest - self.view_row_rest).abs() > 0.5 {
            self.view_row_rest = rest;
            ui.ctx().request_repaint();
        }
    }

    /// The time windows as one list, for a row too narrow for their chips.
    fn show_window_list(&mut self, ui: &mut Ui, l10n: &Localizer, cycle_keys: &str) {
        let current = TIME_WINDOWS
            .iter()
            .position(|&(secs, _)| (self.time_window_secs - secs).abs() < 0.1);
        let shown = window_label(self.time_window_secs, current);
        let (response, picked) = ui
            .scope(|ui| {
                // The arrow at the text's height, not Touch's checkbox size,
                // which would make the box taller than the chips beside it.
                let text = ui.text_style_height(&egui::TextStyle::Button);
                let spacing = ui.spacing_mut();
                spacing.icon_width = spacing.icon_width.min(text);
                crate::listbox::listbox_dropdown(
                    ui,
                    "graph-window-list",
                    || 0,
                    |combo| egui::ComboBox::width(combo, 0.0).selected_text(shown),
                    |ui, was_open| {
                        let mut picked = None;
                        let mut entries = Vec::with_capacity(TIME_WINDOWS.len());
                        for (i, &(_, label)) in TIME_WINDOWS.iter().enumerate() {
                            let on = current == Some(i);
                            // Marked as the readouts' lists mark theirs, not
                            // by the fill alone.
                            let entry = ui
                                .selectable_label(on, crate::listbox::choice_entry_text(label, on));
                            if !was_open && (on || (current.is_none() && i == 0)) {
                                entry.request_focus();
                            }
                            if entry.clicked() {
                                picked = Some(i);
                            }
                            entries.push(entry);
                        }
                        crate::listbox::navigate_choice_entries(ui.ctx(), &entries);
                        picked
                    },
                )
            })
            .inner;
        response
            .on_hover_text(tr_keys!(l10n, "graph-window-list.hover", keys = cycle_keys))
            .a11y_label(&tr!(l10n, "graph-window-list.a11y"));
        if let Some(i) = picked {
            self.set_time_window(TIME_WINDOWS[i].0);
        }
    }

    /// The toolbar's analysis row: Mean, Min/Max with its window,
    /// Histogram, Ref with its values and Triggers, and Cursors with their
    /// readout.
    fn show_analysis_row(&mut self, ui: &mut Ui, l10n: &Localizer, tc: &ThemeColors) {
        // Taken for the row: its chips borrow the graph's flags mutably.
        let keys = std::mem::take(&mut self.key_text);
        self.show_analysis_chips(ui, l10n, tc, &keys);
        self.key_text = keys;
    }

    fn show_analysis_chips(
        &mut self,
        ui: &mut Ui,
        l10n: &Localizer,
        tc: &ThemeColors,
        keys: &KeyText,
    ) {
        let key = |action| keys.of(action);
        toggle_chip(
            ui,
            &mut self.show_mean,
            &tr!(l10n, "graph-mean"),
            &tr_keys!(
                l10n,
                "graph-mean.hover",
                keys = key(GraphAction::ToggleMean)
            ),
        );
        toggle_chip(
            ui,
            &mut self.show_envelope,
            &tr!(l10n, "graph-envelope"),
            &tr_keys!(
                l10n,
                "graph-envelope.hover",
                keys = key(GraphAction::ToggleEnvelope)
            ),
        );
        if self.show_envelope {
            let changed = text_field(
                ui,
                egui::Id::unique(ENVELOPE_FIELD),
                self.envelope_window.text_mut(),
                30.0,
                &tr!(l10n, "graph-envelope-window"),
                &tr!(l10n, "graph-envelope-window.hover"),
            )
            .changed();
            if changed {
                // A zero or negative window would bucket every sample together,
                // so it is left as a draft.
                self.envelope_window.parse_if(|v| v > 0.0);
            }
            ui.label(
                egui::RichText::new("s")
                    .small()
                    .color(ui.visuals().weak_text_color()),
            );
        }
        let hover = self.histogram_hover(l10n, key(GraphAction::ToggleHistogram));
        let label = tr!(l10n, "graph-histogram");
        toggle_chip(ui, &mut self.show_histogram, &label, &hover);
        if chip(
            ui,
            self.show_ref_line,
            &tr!(l10n, "graph-ref"),
            &tr_keys!(
                l10n,
                "graph-ref.hover",
                keys = key(GraphAction::ToggleRefLines)
            ),
        ) {
            self.toggle_ref_lines();
        }
        if self.show_ref_line {
            let id = egui::Id::unique(REF_FIELD);
            if !ui.memory(|m| m.has_focus(id)) {
                let plotted = self.plotted_unit_if_any().map(str::to_string);
                self.ref_lines.flush(plotted.as_deref());
            }
            let units = self.shown_units();
            let known = |unit: &str| units.iter().any(|u| u == unit);
            let marker = self.ref_lines.marker();
            let weak = ui.visuals().weak_text_color();
            let font_id = egui::TextStyle::Body.resolve(ui.style());
            let mut layouter = |ui: &Ui, text: &dyn egui::TextBuffer, _wrap: f32| {
                let marks: Vec<TextMark> = marker
                    .marks(text.as_str(), known)
                    .iter()
                    .map(Mark::text_mark)
                    .collect();
                let job = text_marks::marked_job(ui, &font_id, text.as_str(), &marks, weak);
                ui.fonts_mut(|f| f.layout_job(job))
            };
            let hint = tr!(l10n, "graph-ref-values");
            let output = text_edit(id, self.ref_lines.text_mut(), 120.0, &hint, ui)
                .layouter(&mut layouter)
                .show(ui);
            if output.response.changed() {
                let plotted = self.plotted_unit_if_any().map(str::to_string);
                self.ref_lines.parse(plotted.as_deref());
            }
            let text = self.ref_lines.text();
            // The entry the caret is in may be half typed: nothing is said
            // of it until it is finished, under the text or in the hover.
            let caret = text_marks::caret(&output, text);
            let mut marks = self.ref_lines.marker().marks(text, known);
            marks.retain(|m| !m.text_mark().held_back(caret));
            let drawn: Vec<TextMark> = marks.iter().map(Mark::text_mark).collect();
            text_marks::underline(ui, &output, text, &drawn, tc.status_error(), weak);
            let mut hover = tr!(l10n, "graph-ref-values.hover").into_owned();
            for m in &marks {
                hover.push('\n');
                hover.push_str(&mark_text(l10n, text, m));
            }
            let resp = field_cues(ui, output.response.response, &hover);
            if std::mem::take(&mut self.focus_ref_field) {
                resp.request_focus();
            }
            toggle_chip(
                ui,
                &mut self.show_crossings,
                &tr!(l10n, "graph-triggers"),
                &tr_keys!(
                    l10n,
                    "graph-triggers.hover",
                    keys = key(GraphAction::ToggleTriggers)
                ),
            );
        }
        if chip(
            ui,
            self.cursors.active,
            &tr!(l10n, "graph-cursors"),
            &tr_keys!(
                l10n,
                "graph-cursors.hover",
                keys = key(GraphAction::ToggleCursors)
            ),
        ) {
            self.cursors.toggle();
        }
        if self.cursors.active {
            self.show_cursor_readout(ui, l10n, tc);
        }
    }

    /// The cursors' readout beside their chip, in their colour and written
    /// as Statistics' wrapped lines are, or how to place them until both are.
    fn show_cursor_readout(&mut self, ui: &mut Ui, l10n: &Localizer, tc: &ThemeColors) {
        if !self.cursor_readout.is_empty() {
            let color = tc.graph_cursor_delta();
            const GAP: f32 = 6.0;
            // Monospace a point under egui's: Hack's glyphs stand as tall at
            // 11 pt as the chips' Ubuntu Light at 12.5, where at 12 they read
            // a size larger.
            let font = egui::FontId::monospace(READOUT_SIZE);
            let galleys: Vec<_> = self
                .cursor_readout
                .iter()
                .map(|text| {
                    egui::WidgetText::from(
                        egui::RichText::new(text).font(font.clone()).color(color),
                    )
                    .into_galley(
                        ui,
                        Some(egui::TextWrapMode::Extend),
                        f32::INFINITY,
                        egui::TextStyle::Monospace,
                    )
                })
                .collect();
            // The readout stays together: on the chips' row while it fits
            // there, else on a row of its own, and only a window too narrow for
            // that splits it, between two figures.
            let between = GAP + 2.0 * ui.spacing().item_spacing.x;
            let width = galleys.iter().map(|g| g.size().x).sum::<f32>()
                + between * galleys.len().saturating_sub(1) as f32;
            // Set off from the chip by the gap between two figures, while it
            // shares the chip's row.
            let own_row = width + between > ui.available_size_before_wrap().x;
            if own_row {
                ui.end_row();
            }
            for (k, galley) in galleys.into_iter().enumerate() {
                if k > 0 || !own_row {
                    ui.add_space(GAP);
                }
                ui.add(egui::Label::new(galley));
            }
        } else {
            ui.label(
                egui::RichText::new(tr!(l10n, "graph-cursors-hint"))
                    .small()
                    .color(ui.visuals().weak_text_color()),
            );
        }
    }

    /// Flip the reference lines, taking the caret into the values field when
    /// they come on: the field is where the lines are actually chosen, and
    /// on an empty one the chip alone draws nothing.
    ///
    /// Shared by the **Ref** chip and its key, as [`super::MeasureCursors::toggle`]
    /// is — the two paths would otherwise be free to drift apart.
    pub(super) fn toggle_ref_lines(&mut self) {
        self.show_ref_line = !self.show_ref_line;
        self.focus_ref_field = self.show_ref_line;
    }

    /// Draw a reference line at `v` too, switching the lines on: the plot's
    /// menu. Lines switched off with the chip come back with it, as the chip
    /// would bring them. The caret stays where it was: the value is chosen.
    pub(super) fn add_ref_line(&mut self, v: f64) {
        if !self.ref_lines.values().contains(&v) {
            self.ref_lines.push(v, &self.current_unit);
        }
        self.show_ref_line = true;
    }

    /// Stop drawing the reference line at `v`: the plot's menu.
    pub(super) fn remove_ref_line(&mut self, v: f64) {
        self.ref_lines.remove(v, &self.current_unit);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A span set off the presets reads as one in the list's box.
    #[test]
    fn the_window_list_names_a_span_off_the_presets() {
        assert_eq!(window_label(60.0, Some(3)), TIME_WINDOWS[3].1);
        assert_eq!(window_label(47.3, None), "47s");
        assert_eq!(window_label(72.0, None), "1m12s");
        assert_eq!(window_label(2.45, None), "2.5s");
    }
}
