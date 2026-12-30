//! The toolbar's second row, only for a meter that sends sub-values: the
//! **Plot:** group, the series the graph plots, and the **Show:** group, the
//! lines drawn beside it. Each is a chip per series while they all fit one
//! line, else a list. Which lines are drawn is [`super::choice`]'s to say.

use std::borrow::Cow;
use std::hash::{Hash, Hasher};

use dmm_lib::text::TextKind;
use dmm_lib::transform::prefix_ratio;
use dmm_shared::l10n::Localizer;
use dmm_shared::tr;
use eframe::egui::{self, AtomExt as _, Ui};

use super::choice::{Line, LineState};
use super::key::{KeyStyle, SAMPLE_STROKE, SAMPLE_WIDTH, line_sample};
use super::toolbar::chip_width;
use super::{AxisRefusal, Graph, MAX_AXES, MAX_OVERLAYS, ReadingDigits};
use crate::a11y::ResponseA11yExt;
use crate::app::Sizing;
use crate::display;
use crate::listbox::{self, LIVE_CHOICE_MARK, TICK, TickList, ValueRow, navigate_choice_entries};
use crate::theme::ThemeColors;

/// Faint container for one labelled toolbar group (**Plot:**, **Show:**).
///
/// The two groups do different things — one picks the series the graph plots,
/// the other picks which sub-value traces are drawn over it — and inline chips
/// gave a first-time user nothing to tell them apart, or apart from the
/// analysis toggles beside them. Boxing each group makes that grouping
/// visible.
///
/// Both colours come from `Visuals`, so the box follows the theme. The fill is
/// `faint_bg_color`, well clear of `selection.bg_fill`: the frame is only a
/// container, and a selected chip inside it must still read as selected.
///
/// The border is `widgets.noninteractive.bg_stroke` — the same stroke egui
/// draws separators with, and the palette's Border colour. It is decorative
/// under the presets that leave that colour at egui's own grey, landing around
/// 1.6:1 against the panel in dark mode and 1.8:1 in light, under WCAG's 3:1
/// threshold for graphical elements; the High Contrast preset pins a border
/// that clears 3:1. Nothing depends on seeing it either way: the grouping is
/// carried by the **Plot:**/**Show:** caption text inside each box, and every
/// chip states its own group in its accessible name.
fn group_frame(ui: &Ui) -> egui::Frame {
    egui::Frame::new()
        .corner_radius(4)
        .inner_margin(egui::Margin::symmetric(6, 2))
        .fill(ui.visuals().faint_bg_color)
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
}

/// Caption naming one toolbar group, sitting on the same line as its chips.
///
/// Body size, not `.small()`: these name a group of controls rather than
/// annotating one, so they sit at the same size as the labels inside it and
/// are set apart by weight and colour instead.
///
/// `add_sized` at `interact_size.y` is what keeps the caption's text level
/// with the chip text, and it is load-bearing rather than cosmetic. A plain
/// `ui.label` here rendered ~2 logical px high. The group frame's content ui
/// inherits the toolbar's `horizontal_wrapped` layout, and when the caption is
/// added the row is only as tall as the space the frame started with.
/// `Layout::next_frame_ignore_wrap` sizes each widget to
/// `max(child_size.y, cursor.height())` and then force-translates it down to
/// the row top ("we always want to expand down, or we will overlap the row
/// above") — so the caption and the chips are both top-aligned, and egui never
/// re-centres the caption once the taller chips grow the row. A
/// `selectable_label` is a `Button`: it takes `interact_size.y` and centres
/// its text in that box, while a bare label's text fills its own shorter box
/// from the top. Giving the caption the chips' height and letting `add_sized`
/// centre it inside closes the gap.
///
/// A plain `Label`, deliberately: the caption must stay `Role::Label` for
/// AccessKit. Sizing it as a button would line it up too, but would announce a
/// control that isn't one.
fn group_caption(ui: &mut Ui, text: &str) {
    let text = egui::RichText::new(text)
        .strong()
        .color(ui.visuals().weak_text_color());
    // Zero width: only the height is being imposed, the label keeps its own.
    let height = ui.spacing().interact_size.y;
    ui.add_sized(egui::vec2(0.0, height), egui::Label::new(text));
}

/// How wide what `add_group` draws is with a row of any length to itself.
///
/// Known before the group is drawn for good, so that one the rest of the
/// row can't hold starts a row of its own. Left where it is, a frame is
/// handed what remains of the row and wraps its chips inside that: a column
/// of them beside the group before it, taller than the plot in a narrow
/// window.
///
/// Measured by laying the group out once more, so its width has the one
/// definition: what egui makes of the widgets. The rehearsal leaves nothing
/// behind. Invisible, it paints nothing, its widgets are disabled and egui
/// keeps them out of the accessibility tree; and it stands far under the
/// window, since a disabled widget still shows its hover text wherever the
/// pointer is over its rect.
fn width_on_one_row(ui: &mut Ui, add_group: impl FnOnce(&mut Ui)) -> f32 {
    const FAR_BELOW: f32 = 1e6;
    let row = egui::Rect::from_min_size(egui::pos2(0.0, FAR_BELOW), egui::vec2(f32::INFINITY, 0.0));
    let mut rehearsal = ui.new_child(egui::UiBuilder::new().max_rect(row).invisible());
    add_group(&mut rehearsal);
    rehearsal.min_rect().width()
}

/// Accessible name for one **Plot:** chip, or its row in the list. `None` is
/// the main reading.
///
/// The chips are `selectable_label`s whose visible text is just the
/// sub-value's name, so a screen reader would otherwise announce a **Plot:**
/// chip and a **Show:** chip identically ("T2, button"). egui passes the
/// hover text on only as the description, which a screen reader reads after
/// the name if at all, so the distinction has to be in the name.
/// `series` is the chip's series by name: a sub-value's label, or the name
/// the meter gives its main reading; `None` for an unnamed main reading.
pub(super) fn series_chip_label<'a>(l10n: &'a Localizer, series: Option<&str>) -> Cow<'a, str> {
    match series {
        Some(label) => tr!(l10n, "graph-plot-series.a11y", series = label),
        None => tr!(l10n, "graph-plot-main.a11y"),
    }
}

/// Accessible name for one **Show:** chip, or its row in the list. See
/// [`series_chip_label`].
pub(super) fn overlay_chip_label<'a>(l10n: &'a Localizer, label: &str) -> Cow<'a, str> {
    tr!(l10n, "graph-show-chip.a11y", series = label)
}

/// What a **Plot:** or **Show:** chip reads: its series' `label`, with its
/// `unit` where the meter's series are in more than one (`with_units`). The
/// **Plot:** chips then say which one plots hertz, and a **Show:** chip
/// ties its line to an axis, where two traces share one.
pub(super) fn chip_text<'a>(
    l10n: &'a Localizer,
    label: &'a str,
    unit: &str,
    with_units: bool,
) -> Cow<'a, str> {
    if with_units && !unit.is_empty() {
        tr!(l10n, "graph-chip-with-unit", series = label, unit = unit)
    } else {
        Cow::Borrowed(label)
    }
}

/// Room a chip's line sample has around it on its ground, each side.
const SAMPLE_PAD: egui::Vec2 = egui::vec2(4.0, 5.0);

/// A chip's line sample with its ground.
fn sample_size() -> egui::Vec2 {
    egui::vec2(SAMPLE_WIDTH, SAMPLE_STROKE) + 2.0 * SAMPLE_PAD
}

/// A **Plot:** or **Show:** chip carrying a sample of its trace's line left
/// of its `label`, so the chips are the graph's key.
///
/// The sample lies on a patch of the plot's background, not on the chip's
/// fill: a line's colour is picked to show on the plot, and against a
/// selected chip's fill most of them fall under the 3:1 a graphic needs —
/// the default dark theme's plotted line among them. On its own ground the
/// sample is the line as the plot draws it, whatever the chip's state and
/// the palette.
///
/// One `Button` with the sample as a painted atom, not a row of two
/// widgets: it wraps in the toolbar as one unit, and its accessible name is
/// its text alone.
///
/// A series no line stands for yet has the ground alone.
fn sample_atom(sample: Sample) -> egui::Atom<'static> {
    egui::Atom::paint(sample_size(), move |ui, args| {
        let painter = ui.painter();
        painter.rect_filled(args.rect, 2.0, sample.ground);
        if let Some((color, style)) = sample.line {
            let left = args.rect.left_center() + egui::vec2(SAMPLE_PAD.x, 0.0);
            painter.extend(line_sample(left, color, style));
        }
    })
}

/// A line sample and what it lies on: see [`sample_atom`].
#[derive(Clone, Copy)]
struct Sample {
    ground: egui::Color32,
    line: Option<(egui::Color32, egui_plot::LineStyle)>,
}

/// A chip of either group: `text` after the `sample` of its line, where it
/// has one, at least `width` wide.
fn series_chip<'a>(
    selected: bool,
    text: &'a str,
    sample: Option<Sample>,
    width: f32,
) -> egui::Button<'a> {
    // From the left in a chip kept wider than its text now needs.
    let text = text.atom_grow(true).atom_align(egui::Align2::LEFT_CENTER);
    let chip = match sample {
        Some(sample) => egui::Button::selectable(selected, (sample_atom(sample), text)),
        None => egui::Button::selectable(selected, text),
    };
    chip.min_size(egui::vec2(width, 0.0))
}

/// The mark of a button that opens a list (U+23F7, in egui's icon font).
const LIST_ARROW: &str = "\u{23F7}";

fn line_list_id() -> egui::Id {
    egui::Id::unique("graph-line-list")
}

/// The open list of lines to draw. Its rows keep the places they opened in
/// while they are ticked: ticking one can move its unit's axis into the plot
/// or out of it.
pub(super) struct ShowList {
    list: TickList,
    /// The mode it was opened in: it closes with it.
    mode: String,
    /// The lines by label: first those on an axis drawn as it opened, then,
    /// from `own_axis_from`, those in need of one.
    rows: Vec<String>,
    own_axis_from: usize,
}

impl Graph {
    /// Whether the toolbar's series row has anything to show: a sub-value to
    /// pick from (**Plot:**) or a trace to draw beside the plotted series
    /// (**Show:**). False for single-display meters, which keep the two-row
    /// toolbar they had before sub-values existed.
    pub(super) fn has_series_row(&self) -> bool {
        !self.series_options.is_empty() || !self.overlays.is_empty()
    }

    /// Draw the row: the two groups, side by side while both fit it.
    pub(super) fn show_series_row(
        &mut self,
        ui: &mut Ui,
        l10n: &Localizer,
        tc: &ThemeColors,
        digits: ReadingDigits,
    ) {
        let mut button = None;
        if self.has_series_row() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = Sizing::of(ui.ctx()).gap(2.0);
                self.show_series_selector(ui, l10n, tc, digits);
                button = self.show_lines(ui, l10n, tc);
            });
        }
        self.draw_line_list(ui.ctx(), l10n, tc, digits, button);
    }

    /// The main reading's unit, where the graph knows it: it is plotted, or
    /// kept beside the plotted series. Empty otherwise.
    fn main_unit(&self) -> &str {
        if self.current_series.is_none() {
            return &self.current_unit;
        }
        let main = self.main_name();
        self.overlays
            .iter()
            .find(|o| o.label == main)
            .map_or("", |o| o.unit.as_str())
    }

    /// Whether the meter's series are in more than one unit, whatever its
    /// prefix, so that a chip has to say which is its own ([`chip_text`]).
    pub(super) fn series_in_several_units(&self) -> bool {
        let mut units = std::iter::once(self.current_unit.as_str())
            .chain(self.series_options.iter().map(|s| s.unit.as_str()))
            .chain(self.overlays.iter().map(|o| o.unit.as_str()))
            .filter(|unit| !unit.is_empty());
        units
            .next()
            .is_some_and(|first| units.any(|unit| prefix_ratio(first, unit).is_none()))
    }

    /// The most room `what` has needed in this mode of this meter, now that
    /// it needs `room`: chips and axes keep it as units and values change, so
    /// nothing beside them moves. It starts again with a new mode or meter,
    /// and with another size of text.
    pub(super) fn widest(&self, ui: &Ui, what: impl Hash, room: f32) -> f32 {
        let mut h = std::hash::DefaultHasher::new();
        (self.meter, &self.last_mode, what).hash(&mut h);
        ui.text_style_height(&egui::TextStyle::Button)
            .to_bits()
            .hash(&mut h);
        ui.spacing().button_padding.x.to_bits().hash(&mut h);
        let id = egui::Id::unique("graph-widest").with(h.finish());
        ui.data_mut(|d| {
            let widest: &mut f32 = d.get_temp_mut_or_default(id);
            *widest = widest.max(room);
            *widest
        })
    }

    /// Add a chip of the `group`, for the series `name`, as wide as it has
    /// been.
    fn add_series_chip(
        &self,
        ui: &mut Ui,
        (group, name): (&str, &str),
        (selected, enabled): (bool, bool),
        text: &str,
        sample: Option<Sample>,
    ) -> egui::Response {
        let what = (group, name, sample.is_some());
        let chip = series_chip(selected, text, sample, self.widest(ui, what, 0.0));
        let response = ui.add_enabled(enabled, chip);
        self.widest(ui, what, response.rect.width());
        response
    }

    /// The meter's main reading, then each sub-value it is sending, by label:
    /// what **Plot:** offers.
    fn plottable(&self) -> Vec<Option<String>> {
        let sent = self.series_options.iter().map(|o| Some(o.label.clone()));
        std::iter::once(None).chain(sent).collect()
    }

    /// The **Plot:** group: which series the graph plots, the meter's main
    /// reading or any sub-value it is sending. Chips while they fit one line,
    /// else one button that opens a list of them.
    ///
    /// Only rendered when the meter sends sub-values, so single-display
    /// meters see the toolbar exactly as before.
    fn show_series_selector(
        &mut self,
        ui: &mut Ui,
        l10n: &Localizer,
        tc: &ThemeColors,
        digits: ReadingDigits,
    ) {
        if self.series_options.is_empty() {
            return;
        }
        let row = ui.available_size_before_wrap().x;
        let chips = width_on_one_row(ui, |ui| {
            self.series_chips(ui, l10n, tc);
        });
        let choice = if chips > row {
            self.series_list(ui, l10n, tc, digits)
        } else {
            self.series_chips(ui, l10n, tc)
        };
        // A series kept beside the plotted one changes places with it now, so
        // the switch shows with no reading coming (paused, a replay that has
        // ended). One not kept yet takes over at its next sample:
        // `push_sample` restarts the graph on it.
        if let Some(choice) = choice {
            self.selected_series = choice;
            self.swap_to_selected();
            ui.ctx().request_repaint();
        }
    }

    /// The plotted line's sample, for the chip or the button that names it.
    fn plotted_sample(&self, tc: &ThemeColors) -> Sample {
        Sample {
            ground: tc.plot_background(),
            line: Some(KeyStyle::Plotted.line(tc, self.solid_lines)),
        }
    }

    /// What series `label` (`None` the main reading) is called on screen, and
    /// what its **Plot:** chip reads.
    fn plot_text<'a>(&self, l10n: &'a Localizer, label: Option<&'a str>) -> (Cow<'a, str>, String) {
        let (name, unit) = match label {
            None => (self.main_text(l10n), self.main_unit()),
            Some(label) => {
                let option = self.series_options.iter().find(|o| o.label == label);
                let unit = option.map_or("", |o| o.unit.as_str());
                (l10n.label(TextKind::Aux, label), unit)
            }
        };
        let text = chip_text(l10n, &name, unit, self.series_in_several_units()).into_owned();
        (name, text)
    }

    /// The accessible name of `label`'s **Plot:** chip or row, `name` being
    /// what it is called on screen.
    fn plot_a11y_name<'a>(
        &self,
        l10n: &'a Localizer,
        label: Option<&str>,
        name: &str,
    ) -> Cow<'a, str> {
        let named = label.is_some() || self.main_label.is_some();
        series_chip_label(l10n, named.then_some(name))
    }

    /// The **Plot:** group as chips. Returns the series picked.
    ///
    /// The chip of the series drawn as the plotted line carries its sample:
    /// it is the only thing naming that line. The others carry none: picking
    /// one doesn't draw the line its series has now, and a series drawn
    /// beside the plotted one has its sample on its **Show:** chip.
    fn series_chips(
        &self,
        ui: &mut Ui,
        l10n: &Localizer,
        tc: &ThemeColors,
    ) -> Option<Option<String>> {
        let mut choice = None;
        group_frame(ui).show(ui, |ui| {
            group_caption(ui, &tr!(l10n, "graph-plot"));
            for label in self.plottable() {
                let label = label.as_deref();
                let (name, text) = self.plot_text(l10n, label);
                // The sample goes with the series drawn, the selected look
                // with the one chosen: they part while a choice waits for its
                // first reading, as it does while paused.
                let selected = self.selected_series.as_deref() == label;
                let drawn = self.current_series.as_deref() == label;
                let sample = drawn.then(|| self.plotted_sample(tc));
                let hover = match label {
                    Some(label) => {
                        let option = self.series_options.iter().find(|o| o.label == label);
                        tr!(
                            l10n,
                            "graph-plot-series.hover",
                            series = name.as_ref(),
                            unit = option.map_or("", |o| o.unit.as_str())
                        )
                    }
                    None if self.main_label.is_some() => {
                        tr!(l10n, "graph-plot-main-named.hover", series = name.as_ref())
                    }
                    None => tr!(l10n, "graph-plot-main.hover"),
                };
                // `Role::RadioButton` rather than the default button role:
                // exactly one chip is selected at a time, and egui maps its
                // own radio widgets to that role with a toggled state, so AT
                // handling of the pairing is proven.
                if self
                    .add_series_chip(ui, ("plot", &name), (selected, true), &text, sample)
                    .on_hover_text(hover)
                    .a11y_label(&self.plot_a11y_name(l10n, label, &name))
                    .a11y_role(egui::accesskit::Role::RadioButton)
                    .clicked()
                {
                    choice = Some(label.map(str::to_owned));
                }
            }
        });
        choice
    }

    /// The **Plot:** group as one button, with the plotted line's sample and
    /// name, that opens a list of the series with their readings. Returns the
    /// one picked.
    fn series_list(
        &self,
        ui: &mut Ui,
        l10n: &Localizer,
        tc: &ThemeColors,
        digits: ReadingDigits,
    ) -> Option<Option<String>> {
        let series = self.plottable();
        let names: Vec<Cow<str>> = series
            .iter()
            .map(|label| self.plot_text(l10n, label.as_deref()).0)
            .collect();
        let current = self.selected_series.as_deref();
        let (name, text) = self.plot_text(l10n, current);
        let mut picked = None;
        group_frame(ui).show(ui, |ui| {
            group_caption(ui, &tr!(l10n, "graph-plot"));
            // The room for the list under its button, or over it if there is
            // more there.
            let window = ui.ctx().content_rect();
            let top = ui.cursor().top();
            let under = window.bottom() - top - ui.spacing().interact_size.y;
            let height = under.max(top - window.top()) - 4.0 * ui.spacing().interact_size.y / 3.0;
            // The arrow at the text's height: see `show_window_list`.
            let arrow = ui.text_style_height(&egui::TextStyle::Button);
            let spacing = ui.spacing_mut();
            spacing.icon_width = spacing.icon_width.min(arrow);
            let what = ("plot list", &*name);
            let width = self.widest(ui, what, 0.0);
            let content = (sample_atom(self.plotted_sample(tc)), text.as_str());
            let (response, choice) = listbox::listbox_dropdown(
                ui,
                "graph-plot-list",
                || series.len(),
                |combo| {
                    egui::ComboBox::width(combo, width)
                        .height(height.max(3.0 * arrow))
                        .selected_text(content)
                },
                |ui, was_open| {
                    ui.set_width(listbox::values_width(
                        ui.ctx(),
                        names.iter().map(|name| &**name),
                    ));
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let mut picked = None;
                    let mut entries = Vec::with_capacity(series.len());
                    for (label, name) in series.iter().zip(&names) {
                        let label = label.as_deref();
                        let on = label == current;
                        let mark = on.then_some((LIVE_CHOICE_MARK, tc.accent()));
                        let a11y_name = self.plot_a11y_name(l10n, label, name);
                        let reading = self.reading_now(label, digits);
                        let role = egui::Role::RadioButton;
                        let entry = value_row(ui, tc, role, &a11y_name, name, reading, mark, true);
                        if on && !was_open {
                            entry.request_focus();
                        }
                        if entry.clicked() {
                            picked = Some(label.map(str::to_owned));
                        }
                        entries.push(entry);
                    }
                    navigate_choice_entries(ui.ctx(), &entries);
                    crate::a11y::scroll_to_focus(ui);
                    picked
                },
            );
            self.widest(ui, what, response.rect.width());
            response
                .on_hover_text(tr!(l10n, "graph-plot-list.hover"))
                .a11y_label(&tr!(l10n, "graph-plot-list.a11y"));
            picked = choice;
        });
        picked
    }

    /// What series `label` (`None` the main reading) reads now, as a number
    /// and its unit: the digits the meter showed for it last. Dashes when
    /// there are none.
    fn reading_now(&self, label: Option<&str>, digits: ReadingDigits) -> (String, String) {
        let at = match label {
            None => self.last_heard,
            Some(label) => {
                let option = self.series_options.iter().find(|o| o.label == label);
                option.map(|o| o.last_seen)
            }
        };
        match at.and_then(|at| digits(at, label)) {
            Some(text) => match text.rsplit_once(' ') {
                Some((number, unit)) => (number.to_string(), unit.to_string()),
                None => (text, String::new()),
            },
            None => (display::DASHES.to_string(), String::new()),
        }
    }

    /// The **Show:** group: which lines are drawn beside the plotted series,
    /// in its unit or on an axis of their own. A chip per line while they all
    /// fit one line of the toolbar; else chips for the lines drawn, which
    /// stay the graph's key, and a button that opens a list of them all. The
    /// chips of the lines drawn wrap where even they don't fit. Returns
    /// that button, where there is one.
    fn show_lines(&mut self, ui: &mut Ui, l10n: &Localizer, tc: &ThemeColors) -> Option<egui::Id> {
        if self.overlays.is_empty() {
            return None;
        }
        let lines = self.lines();
        let chips = width_on_one_row(ui, |ui| {
            self.line_chips(ui, l10n, tc, &lines, false);
        });
        let listed = chips > ui.max_rect().width();
        // Beside the **Plot:** group while it fits there whole, else on a
        // row of its own ([`width_on_one_row`]).
        if !self.series_options.is_empty() {
            // The gap between the two groups, where they share a row: after
            // a **Plot:** group filling its row it would overhang the toolbar.
            const GROUP_GAP: f32 = 6.0;
            let group = if listed {
                width_on_one_row(ui, |ui| {
                    self.line_chips(ui, l10n, tc, &lines, true);
                })
            } else {
                chips
            };
            if GROUP_GAP + group > ui.available_size_before_wrap().x {
                ui.end_row();
            } else {
                ui.add_space(GROUP_GAP);
            }
        }
        let (toggled, more) = self.line_chips(ui, l10n, tc, &lines, listed);
        // Applied once the group is drawn, which reads the lines.
        if let Some((label, by_key)) = toggled {
            self.click_overlay_chip(label);
            // The chip leaves the row for the list.
            self.focus_more = by_key && listed;
            ui.ctx().request_repaint();
        } else if let Some(more) = &more
            && std::mem::take(&mut self.focus_more)
        {
            more.request_focus();
        }
        let more = more?;
        if more.clicked() {
            self.toggle_line_list(ui.ctx(), l10n, &lines, more.rect);
        }
        Some(more.id)
    }

    /// The **Show:** group: its frame, its caption, and a chip for each of
    /// `lines`, or with `listed` for those drawn and a button for the rest.
    /// Returns the label of the line whose chip was clicked, with whether the
    /// keyboard did, and the button.
    fn line_chips(
        &self,
        ui: &mut Ui,
        l10n: &Localizer,
        tc: &ThemeColors,
        lines: &[Line],
        listed: bool,
    ) -> (Option<(String, bool)>, Option<egui::Response>) {
        let mut toggled = None;
        let mut more = None;
        let with_units = self.series_in_several_units();
        group_frame(ui).show(ui, |ui| {
            group_caption(ui, &tr!(l10n, "graph-show"));
            let drawn = |line: &&Line| line.state == LineState::Drawn;
            for line in lines.iter().filter(|line| !listed || drawn(line)) {
                let name = self.series_text(l10n, &line.label);
                let text = chip_text(l10n, &name, &line.unit, with_units);
                let hover = self.line_hover(l10n, line, &name);
                let style = |k| KeyStyle::Overlay(k).line(tc, self.solid_lines);
                let sample = Sample {
                    ground: tc.plot_background(),
                    line: line.place.map(style),
                };
                let on = line.state == LineState::Drawn;
                let look = (on, line.state.can_toggle());
                // Toggle buttons, unlike the mutually exclusive **Plot:**
                // chips — but with the same naming problem, so the group goes
                // in the accessible name here too.
                let chip = self
                    .add_series_chip(ui, ("show", &name), look, &text, Some(sample))
                    .on_hover_text(&*hover)
                    .on_disabled_hover_text(&*hover)
                    .a11y_label(&overlay_chip_label(l10n, &name));
                if chip.clicked() {
                    toggled = Some((line.label.clone(), chip.has_focus()));
                }
            }
            let rest = lines.iter().filter(|line| !drawn(line)).count();
            // Kept under the list as its last line is ticked.
            if listed && (rest > 0 || self.show_list.is_some()) {
                more = Some(self.more_button(ui, l10n, rest));
            }
        });
        (toggled, more)
    }

    /// Why a click on `line`, called `name`, does what it does, or nothing.
    fn line_hover<'a>(&self, l10n: &'a Localizer, line: &Line, name: &str) -> Cow<'a, str> {
        let (state, max) = match line.state {
            LineState::Refused(AxisRefusal::Full) => ("full", MAX_AXES),
            LineState::Refused(AxisRefusal::Narrow) => ("narrow", MAX_AXES),
            LineState::Crowded => ("crowded", MAX_OVERLAYS),
            LineState::Drawn => ("shown", MAX_AXES),
            LineState::Hidden => ("hidden", MAX_AXES),
        };
        tr!(
            l10n,
            "graph-show-chip.hover",
            state = state,
            series = name,
            max = max
        )
    }

    /// The button that opens the list of lines, `rest` of them not drawn. In
    /// a ui of its own, so that its id outlives the chips before it.
    fn more_button(&self, ui: &mut Ui, l10n: &Localizer, rest: usize) -> egui::Response {
        let text = tr!(l10n, "graph-show-more", count = rest);
        let label = format!("{text} {LIST_ARROW}");
        let width = self.widest(ui, "more", chip_width(ui, label.as_str()));
        let size = egui::vec2(width, ui.spacing().interact_size.y);
        let (rect, space) = ui.allocate_exact_size(size, egui::Sense::hover());
        if !ui.is_visible() {
            return space;
        }
        let mut own = ui.new_child(
            egui::UiBuilder::new()
                .scope_id(egui::Id::unique("graph-more-lines"))
                .max_rect(rect),
        );
        own.add_sized(size, egui::Button::new(label))
            .on_hover_text(tr!(l10n, "graph-show-more.hover"))
            .a11y_label(&tr!(l10n, "graph-show-more.a11y", count = rest))
    }

    /// Open the list of `lines` under its `button`, or close it.
    fn toggle_line_list(
        &mut self,
        ctx: &egui::Context,
        l10n: &Localizer,
        lines: &[Line],
        button: egui::Rect,
    ) {
        if self.show_list.is_some() {
            egui::Popup::close_id(ctx, line_list_id());
            return;
        }
        // Those on an axis drawn, then the others, and in each the lines of
        // one axis together, in the order of its first.
        let drawn = self.drawn_units();
        let mut axes: Vec<&str> = Vec::new();
        for line in lines {
            if !axes.contains(&line.unit.as_str()) {
                axes.push(&line.unit);
            }
        }
        axes.sort_by_key(|unit| !drawn.contains(unit));
        let of = |unit: &str| axes.iter().position(|axis| *axis == unit);
        let mut sorted: Vec<&Line> = lines.iter().collect();
        sorted.sort_by_key(|line| of(&line.unit));
        let own_axis_from = sorted.partition_point(|line| drawn.contains(&line.unit.as_str()));

        let names: Vec<_> = lines
            .iter()
            .map(|line| self.series_text(l10n, &line.label))
            .collect();
        let captions = usize::from(own_axis_from > 0) + usize::from(own_axis_from < sorted.len());
        let size = egui::vec2(
            listbox::values_width(ctx, names.iter().map(|name| &**name)),
            (sorted.len() + captions) as f32 * listbox::row_height(ctx),
        );
        self.show_list = Some(ShowList {
            list: TickList::open(ctx, line_list_id(), button, false, size),
            mode: self.last_mode.clone(),
            rows: sorted.iter().map(|line| line.label.clone()).collect(),
            own_axis_from,
        });
    }

    /// Draw the open list of lines: a row with its reading for each, ticked
    /// while it is drawn, and why the others can't be. It closes when the
    /// `button` that opened it goes, and with the mode.
    fn draw_line_list(
        &mut self,
        ctx: &egui::Context,
        l10n: &Localizer,
        tc: &ThemeColors,
        digits: ReadingDigits,
        button: Option<egui::Id>,
    ) {
        let Some(open) = self.show_list.take() else {
            return;
        };
        let ShowList {
            list,
            mode,
            mut rows,
            own_axis_from,
        } = open;
        let lines = self.lines();
        // One the meter starts sending while the list is open.
        for line in &lines {
            if !rows.contains(&line.label) {
                rows.push(line.label.clone());
            }
        }
        let any = |state| lines.iter().any(|line| line.state == state);
        let narrow = any(LineState::Refused(AxisRefusal::Narrow));
        let crowded = any(LineState::Crowded);
        let lines_drawn = || tr!(l10n, "graph-show-list-lines", max = MAX_OVERLAYS);
        // Why the rows under each caption that aren't ticked can't be.
        let on_an_axis = if crowded && (narrow || own_axis_from == rows.len()) {
            lines_drawn()
        } else {
            tr!(l10n, "graph-show-list-drawn")
        };
        let own_axis = if narrow {
            tr!(l10n, "graph-show-list-narrow")
        } else if crowded {
            lines_drawn()
        } else if any(LineState::Refused(AxisRefusal::Full)) {
            tr!(l10n, "graph-show-list-axes", max = MAX_AXES)
        } else {
            tr!(l10n, "graph-show-list-own")
        };

        let mut toggled = None;
        let list = list.show(
            ctx,
            line_list_id(),
            button.unwrap_or(line_list_id()),
            &tr!(l10n, "graph-show-list.a11y"),
            button.is_some() && mode == self.last_mode,
            |ui, take_focus| {
                listbox::scrolled_rows(ui, |ui| {
                    let mut entries: Vec<egui::Response> = Vec::with_capacity(rows.len());
                    for (i, label) in rows.iter().enumerate() {
                        if i == own_axis_from {
                            list_caption(ui, &own_axis);
                        } else if i == 0 {
                            list_caption(ui, &on_an_axis);
                        }
                        let name = self.series_text(l10n, label);
                        let line = lines.iter().find(|line| line.label == *label);
                        let on = line.is_some_and(|line| line.state == LineState::Drawn);
                        let enabled = line.is_some_and(|line| line.state.can_toggle());
                        let key = (!self.is_main_trace(label)).then_some(label.as_str());
                        let row = value_row(
                            ui,
                            tc,
                            egui::Role::CheckBox,
                            &overlay_chip_label(l10n, &name),
                            &name,
                            self.reading_now(key, digits),
                            on.then_some((TICK, tc.accent())),
                            enabled,
                        );
                        if !enabled {
                            if let Some(line) = line {
                                row.on_hover_text(self.line_hover(l10n, line, &name));
                            }
                            continue;
                        }
                        if row.clicked() {
                            toggled = Some(label.clone());
                            row.request_focus();
                        }
                        entries.push(row);
                    }
                    if take_focus && let Some(first) = entries.first() {
                        first.request_focus();
                    }
                    navigate_choice_entries(ui.ctx(), &entries);
                });
            },
        );
        if let Some(label) = toggled {
            self.click_overlay_chip(label);
            ctx.request_repaint();
        }
        self.show_list = list.map(|list| ShowList {
            list,
            mode,
            rows,
            own_axis_from,
        });
    }
}

/// A caption over some of the rows of the list of lines, as high as one.
fn list_caption(ui: &mut Ui, text: &str) {
    let size = egui::vec2(ui.available_width(), listbox::row_height(ui.ctx()));
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    let color = ui.visuals().weak_text_color();
    let font = egui::TextStyle::Small.resolve(ui.style());
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, color);
    let at = rect.left_center() + egui::vec2(listbox::ROW_PADDING.x, -galley.size().y / 2.0);
    ui.painter().galley(at, galley, color);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
}

/// A row of either list: a series' name and what it reads now.
#[allow(
    clippy::too_many_arguments,
    reason = "what each list says of a row, in one place"
)]
fn value_row(
    ui: &mut Ui,
    tc: &ThemeColors,
    role: egui::Role,
    a11y_name: &str,
    name: &str,
    (value, unit): (String, String),
    mark: Option<(&str, egui::Color32)>,
    enabled: bool,
) -> egui::Response {
    let row = ValueRow {
        name,
        value: (&value, tc.reading()),
        unit: (&unit, tc.reading()),
        mark,
        enabled,
    };
    listbox::value_row(ui, role, a11y_name, &row)
}
