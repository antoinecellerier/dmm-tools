//! The graph's toolbar: the time windows, the analysis toggles, and the text
//! fields feeding them. The row between the two, the **Plot:** and **Show:**
//! groups, is [`super::series`].

use std::sync::Arc;

use dmm_shared::l10n::Localizer;
use dmm_shared::{input, tr, tr_keys};
use eframe::egui::{self, TextStyle, Ui};

use super::field::{Mark, Undrawn};
use super::tools::{Cx, Tool};
use super::{Graph, GraphAction, MIN_PLOT_AND_TRACE, ReadingDigits, TIME_WINDOWS, under_plot};
use crate::a11y::ResponseA11yExt;
use crate::layout::{
    AsNode as _, Button, Custom, Node, Part, choice, column, form, height_across, parts, pt, row,
    said, show_across, space, text, text_size, wrap,
};
use crate::text_marks::{self, MarkStyle, TextMark};
use crate::theme::ThemeColors;

/// The cursor readout's text size: the floor `.claude/rules/gui.md` sets.
const READOUT_SIZE: f32 = 11.0;

/// The room between two groups of a row, or two figures.
const GROUP_GAP: f32 = 6.0;

/// Which group of the toolbar takes a better form first.
#[repr(u8)]
pub(super) enum Rank {
    Plot,
    Show,
    Readout,
}

impl From<Rank> for u8 {
    fn from(rank: Rank) -> Self {
        rank as Self
    }
}

/// A text field `width` wide, drawn by `paint`.
fn field(
    ui: &Ui,
    name: &'static str,
    width: f32,
    paint: impl Fn(&mut Graph, &mut Ui) + 'static,
) -> Node<Graph> {
    let line = ui.text_style_height(&TextStyle::Body);
    let high = line + 2.0 * ui.spacing().button_padding.y;
    let size = egui::vec2(width, high.max(ui.spacing().interact_size.y));
    Custom::new(name, size, move |graph, at| paint(graph, at.ui)).into()
}

/// How wide a box that opens a list is, `content` wide without its arrow.
/// The arrow is drawn at the text's height, not at Touch's checkbox size,
/// which would make the box taller than the chips beside it.
pub(super) fn list_box_size(ui: &Ui, content: f32) -> egui::Vec2 {
    let spacing = ui.spacing();
    let arrow = spacing.icon_width.min(list_arrow(ui));
    let width = content + spacing.icon_spacing + arrow + 2.0 * spacing.button_padding.x;
    let line = ui.text_style_height(&TextStyle::Button) + 2.0 * spacing.button_padding.y;
    egui::vec2(width.ceil(), line.max(spacing.interact_size.y))
}

fn list_arrow(ui: &Ui) -> f32 {
    ui.text_style_height(&TextStyle::Button)
}

/// Draw the arrow of the lists in `ui` as [`list_box_size`] has it.
pub(super) fn fit_list_arrow(ui: &mut Ui) {
    let text = list_arrow(ui);
    let spacing = ui.spacing_mut();
    spacing.icon_width = spacing.icon_width.min(text);
}

/// The width of `words` on a chip.
pub(super) fn chip_text_width(ui: &Ui, words: &str) -> f32 {
    let size = text_size(ui, &TextStyle::Button);
    crate::layout::measure_text(ui, words, size, &egui::FontFamily::Proportional).width
        * size.at(0.0)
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
const Y_FIELD_WIDTH: f32 = 50.0;
const REF_FIELD_WIDTH: f32 = 120.0;

/// What sets a group off from the one before it on its row, whose items are
/// `gap` apart.
pub(super) fn set_off(gap: f32) -> Node<Graph> {
    space((GROUP_GAP - gap).max(0.0), 0.0).into()
}

/// Between the chips of a row.
const CHIPS: f32 = 2.0;

/// `what` set off from the chips before it.
fn apart(cx: &Cx<'_>, what: impl Into<Node<Graph>>) -> Part<Graph> {
    what.led_by(set_off(cx.finger_gap(CHIPS)))
}

impl Graph {
    /// Draw the toolbar in the width `ui` has.
    pub(super) fn show_toolbar(
        &mut self,
        ui: &mut Ui,
        l10n: &Arc<Localizer>,
        tc: &ThemeColors,
        digits: ReadingDigits,
    ) {
        let node = self.toolbar(ui, l10n, tc, digits);
        let mut kept = std::mem::take(&mut self.toolbar_kept);
        self.more_lines = None;
        show_across(self, ui, &node, &mut kept);
        self.toolbar_kept = kept;
        self.draw_line_list(ui.ctx(), l10n, tc, digits);
    }

    /// The least height the graph takes in `width`: its toolbar as it is, the
    /// plot and the minimap at their least, and the histogram's band where it
    /// is under them.
    pub(crate) fn least_height(
        &mut self,
        ui: &Ui,
        l10n: &Arc<Localizer>,
        tc: &ThemeColors,
        digits: ReadingDigits,
        width: f32,
    ) -> f32 {
        self.fit_axes_to(width);
        let toolbar = self.toolbar(ui, l10n, tc, digits);
        height_across(ui, &toolbar, width, &self.toolbar_kept)
            + ui.spacing().item_spacing.y
            + under_plot(0.0)
            + MIN_PLOT_AND_TRACE
            + self.histogram_band_height(width)
    }

    /// Row 1: time presets, LIVE, Y-axis, Reset Zoom. Row 2, present only for
    /// meters that send sub-values: the boxed **Plot:** and **Show:** groups
    /// ([`super::series`]). Row 3: the analysis overlays (Mean, Min/Max,
    /// Histogram, Ref, Cursors).
    ///
    /// The series controls get a row of their own rather than sharing one
    /// with the analysis toggles: inline, nothing distinguished the two kinds
    /// of control for a user who didn't already know them. The rows now read
    /// view → what is plotted → what is drawn over it.
    fn toolbar(
        &self,
        ui: &Ui,
        l10n: &Arc<Localizer>,
        tc: &ThemeColors,
        digits: ReadingDigits,
    ) -> Node<Graph> {
        let cx = &Cx::new(ui, l10n, tc);
        let gap = cx.finger_gap(CHIPS);
        let line = |chips: Node<Self>| chips.gap(pt(gap)).line_gap(cx.line_gap());
        // What its chips have needed is kept for one mode of one meter.
        column![
            line(self.view_row(cx)),
            self.series_row(ui, l10n, tc, digits, gap).map(line),
            line(self.analysis_row(cx)),
        ]
        .gap(cx.line_gap())
        .epoch((self.meter, &self.last_mode))
    }

    /// The time windows, LIVE, the Y axis's Auto or Fixed with its range, and
    /// Reset Zoom. The windows' chips collapse into one list rather than have
    /// the row take another line.
    fn view_row(&self, cx: &Cx<'_>) -> Node<Self> {
        let unit = self.plotted_unit_if_any().filter(|unit| !unit.is_empty());
        wrap![
            self.time_windows(cx),
            apart(cx, self.live_button(cx)),
            apart(cx, self.y_axis_chip(cx)),
            self.y_axis.fixed.then(|| parts![
                self.y_bound(cx, true),
                cx.note(".."),
                self.y_bound(cx, false),
                // The one the bounds are in: it moves a prefix with an
                // auto-range step, and the numbers with it.
                unit.map(|unit| cx.note(unit)),
            ]),
            apart(cx, self.reset_zoom(cx)),
        ]
    }

    /// On, it is filled as the presets beside it are. Off, dimmed text in a
    /// plain frame still reads as a button.
    fn live_button(&self, cx: &Cx<'_>) -> Button<Self> {
        let keys = self.key_text.of(GraphAction::JumpToLive);
        let style = if self.live {
            cx.small_style()
        } else {
            cx.note_style()
        };
        cx.button(said!(cx, "graph-live").keys(keys))
            .style(style)
            .selected(self.live)
            .does(|graph| {
                if graph.live {
                    graph.leave_live();
                } else {
                    graph.set_live(true);
                }
            })
    }

    fn y_axis_chip(&self, cx: &Cx<'_>) -> Button<Self> {
        let said = if self.y_axis.fixed {
            said!(cx, "graph-y-fixed")
        } else {
            said!(cx, "graph-y-auto")
        };
        cx.chip(said, self.y_axis.fixed)
            .named("y axis")
            .does(|graph| {
                graph.y_axis.fixed = !graph.y_axis.fixed;
                if graph.y_axis.fixed {
                    graph.pin_y_axes_to_view();
                }
            })
    }

    fn y_bound(&self, cx: &Cx<'_>, min: bool) -> Node<Self> {
        let (l10n, error) = (cx.l10n.clone(), cx.tc.status_error());
        let id = if min { Y_MIN_FIELD } else { Y_MAX_FIELD };
        field(cx.ui, id, Y_FIELD_WIDTH, move |graph, ui| {
            graph.show_y_bound(ui, &l10n, min, error);
        })
    }

    fn reset_zoom(&self, cx: &Cx<'_>) -> Button<Self> {
        let zoomed = self.is_view_zoomed();
        let said = said!(cx, "graph-reset-zoom");
        let said = if zoomed {
            said
        } else {
            said.hover(tr!(cx.l10n, "graph-reset-zoom.hover-disabled"))
        };
        cx.button(said).enabled(zoomed).does(Self::reset_view)
    }

    /// The time windows: a chip each, or one list of them.
    fn time_windows(&self, cx: &Cx<'_>) -> Node<Self> {
        let (shorter, longer) = (GraphAction::WindowShorter, GraphAction::WindowLonger);
        let keys = self.key_text.pair(shorter, longer);
        let on = |secs: f64| (self.time_window_secs - secs).abs() < 0.1;
        let chip = |&(secs, label)| {
            cx.chip(
                said!(cx, "graph-window", window = label)
                    .label(label)
                    .keys(&keys),
                on(secs),
            )
            .named(("window", label))
            .does(move |graph| graph.set_time_window(secs))
        };
        let chips = row![TIME_WINDOWS.iter().map(chip).collect::<Vec<_>>()];
        choice(
            "time windows",
            vec![
                form("chips", chips.gap(pt(cx.finger_gap(CHIPS)))),
                form(
                    "list",
                    self.window_list(cx, keys.clone(), TIME_WINDOWS.iter().position(|w| on(w.0))),
                ),
            ],
        )
        .free()
    }

    fn window_list(&self, cx: &Cx<'_>, keys: String, current: Option<usize>) -> Custom<Self> {
        let shown = window_label(self.time_window_secs, current);
        let size = list_box_size(cx.ui, chip_text_width(cx.ui, &shown));
        let l10n = cx.l10n.clone();
        Custom::new("graph windows", size, move |graph: &mut Self, at| {
            graph.show_window_list(at.ui, &l10n, &keys, &shown, current);
        })
    }

    /// One bound of a fixed Y axis.
    fn show_y_bound(&mut self, ui: &mut Ui, l10n: &Localizer, min: bool, error: egui::Color32) {
        let (id, bound) = if min {
            (Y_MIN_FIELD, &mut self.y_axis.min)
        } else {
            (Y_MAX_FIELD, &mut self.y_axis.max)
        };
        let (hint, hover) = if min {
            (tr!(l10n, "graph-y-min"), tr!(l10n, "graph-y-min.hover"))
        } else {
            (tr!(l10n, "graph-y-max"), tr!(l10n, "graph-y-max.hover"))
        };
        let id = egui::Id::unique(id);
        // A decade step rewrites a field's text only once it isn't being
        // typed in.
        if !ui.memory(|m| m.has_focus(id)) {
            bound.flush();
        }
        let width = Y_FIELD_WIDTH;
        let text = bound.text_mut();
        let field = number_field(ui, id, text, width, &hint, &hover, l10n, error);
        if field.changed() && bound.parse() {
            self.y_axis.user_set = true;
        }
    }

    /// The time windows as one list, for a row too narrow for their chips.
    fn show_window_list(
        &mut self,
        ui: &mut Ui,
        l10n: &Localizer,
        cycle_keys: &str,
        shown: &str,
        current: Option<usize>,
    ) {
        fit_list_arrow(ui);
        let (response, picked) = crate::listbox::listbox_dropdown(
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
                    let entry =
                        ui.selectable_label(on, crate::listbox::choice_entry_text(label, on));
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
        );
        response
            .on_hover_text(tr_keys!(l10n, "graph-window-list.hover", keys = cycle_keys))
            .a11y_label(&tr!(l10n, "graph-window-list.a11y"));
        if let Some(i) = picked {
            self.set_time_window(TIME_WINDOWS[i].0);
        }
    }

    /// The tools drawn over the plot, each with what it is set by beside it.
    fn analysis_row(&self, cx: &Cx<'_>) -> Node<Self> {
        wrap![
            self.tool(cx, Tool::Mean),
            self.tool(cx, Tool::Envelope),
            self.show_envelope
                .then(|| parts![self.envelope_window(cx), cx.note("s"),]),
            self.tool(cx, Tool::Histogram),
            self.tool(cx, Tool::RefLines),
            self.show_ref_line
                .then(|| parts![self.ref_values(cx), self.tool(cx, Tool::Triggers),]),
            self.tool(cx, Tool::Cursors),
            self.cursors.active.then(|| self.readout(cx)),
        ]
    }

    fn envelope_window(&self, cx: &Cx<'_>) -> Node<Self> {
        let hint = tr!(cx.l10n, "graph-envelope-window").into_owned();
        let hover = tr!(cx.l10n, "graph-envelope-window.hover").into_owned();
        field(cx.ui, ENVELOPE_FIELD, 30.0, move |graph, ui| {
            let id = egui::Id::unique(ENVELOPE_FIELD);
            let window = graph.envelope_window.text_mut();
            if text_field(ui, id, window, 30.0, &hint, &hover).changed() {
                // A zero or negative window would bucket every sample
                // together, so it is left as a draft.
                graph.envelope_window.parse_if(|v| v > 0.0);
            }
        })
    }

    fn ref_values(&self, cx: &Cx<'_>) -> Node<Self> {
        let (l10n, error) = (cx.l10n.clone(), cx.tc.status_error());
        field(cx.ui, REF_FIELD, REF_FIELD_WIDTH, move |graph, ui| {
            graph.show_ref_values(ui, &l10n, error);
        })
    }

    /// What the cursors measure, or how to place them.
    fn readout(&self, cx: &Cx<'_>) -> Part<Self> {
        if self.cursor_readout.is_empty() {
            let hint = cx.note(tr!(cx.l10n, "graph-cursors-hint"));
            Node::from(hint).into()
        } else {
            apart(cx, self.readout_figures(cx))
        }
    }

    /// The values the reference lines are drawn at, as they are typed.
    fn show_ref_values(&mut self, ui: &mut Ui, l10n: &Localizer, error: egui::Color32) {
        let id = egui::Id::unique(REF_FIELD);
        if !ui.memory(|m| m.has_focus(id)) {
            let plotted = self.plotted_unit_if_any().map(str::to_string);
            self.ref_lines.flush(plotted.as_deref());
        }
        let units = self.shown_units();
        let known = |unit: &str| units.iter().any(|u| u == unit);
        let marker = self.ref_lines.marker();
        let weak = ui.visuals().weak_text_color();
        let font_id = TextStyle::Body.resolve(ui.style());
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
        let output = text_edit(id, self.ref_lines.text_mut(), REF_FIELD_WIDTH, &hint, ui)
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
        text_marks::underline(ui, &output, text, &drawn, error, weak);
        let mut hover = tr!(l10n, "graph-ref-values.hover").into_owned();
        for m in &marks {
            hover.push('\n');
            hover.push_str(&mark_text(l10n, text, m));
        }
        let resp = field_cues(ui, output.response.response, &hover);
        if std::mem::take(&mut self.focus_ref_field) {
            resp.request_focus();
        }
    }

    /// The cursors' readout, in their colour and written as Statistics'
    /// wrapped lines are. It stays together: only a window too narrow for all
    /// of it on one line splits it, between two figures. It keeps the room it
    /// has needed, all of it together: its figures stay side by side, and
    /// cursors moved to and fro don't break the toolbar's lines anew.
    fn readout_figures(&self, cx: &Cx<'_>) -> Node<Graph> {
        // Monospace a point under egui's: Hack's glyphs stand as tall at
        // 11 pt as the chips' Ubuntu Light at 12.5, where at 12 they read
        // a size larger.
        let figure = |words: &String| {
            text(words, pt(READOUT_SIZE))
                .mono()
                .color(cx.tc.graph_cursor_delta())
        };
        let figures = || self.cursor_readout.iter().map(figure).collect::<Vec<_>>();
        let between = pt(GROUP_GAP + cx.finger_gap(CHIPS));
        choice(
            "cursor readout",
            vec![
                form("whole", row![figures()].gap(between).hold("readout")),
                form("split", wrap![figures()].gap(between).hold("readout lines")),
            ],
        )
        .rank(Rank::Readout)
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
