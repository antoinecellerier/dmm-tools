//! The toolbar's second row, only for a meter that sends sub-values: the
//! **Plot:** group, the series the graph plots, and the **Show:** group, the
//! lines drawn beside it. Each is a chip per series while they all fit one
//! line, else a list. Which lines are drawn is [`super::choice`]'s to say.

use std::borrow::Cow;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::Arc;

use dmm_lib::text::TextKind;
use dmm_lib::transform::prefix_ratio;
use dmm_shared::l10n::Localizer;
use dmm_shared::tr;
use eframe::egui::{self, AtomExt as _, Ui};

use super::choice::{AxisRefusal, Line, LineState, MAX_OVERLAYS};
use super::key::{KeyStyle, SAMPLE_STROKE, SAMPLE_WIDTH, line_sample};
use super::plot_axes::MAX_AXES;
use super::toolbar::{Group, chip_text_width, fit_list_arrow, list_box_size, set_off};
use super::{Graph, ReadingDigits};
use crate::a11y::ResponseA11yExt;
use crate::display;
use crate::layout::{
    AsNode as _, Button, Custom, Draw, Id, Measure, Node, Piece, Size, Slot, choice, form, forms,
    id, leaf, measure_text, pt, row, text, text_size, wrap,
};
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

/// `inside` boxed as a group of its own ([`group_frame`]).
fn group(ui: &Ui, inside: Node<Graph>) -> Node<Graph> {
    let margin = group_frame(ui).total_margin();
    let pad = Size {
        w: margin.left,
        h: margin.top,
    };
    inside.within(Rc::new(GroupBox), pad)
}

struct GroupBox;

impl Draw<Graph> for GroupBox {
    fn measure(&self, _ui: &Ui) -> Measure {
        Measure::fixed(0.0, 0.0)
    }
    fn draw(&self, _graph: &mut Graph, at: Slot<'_>) {
        let frame = group_frame(at.ui);
        at.ui
            .painter()
            .add(frame.paint(at.rect - frame.total_margin()));
    }
}

/// Caption naming one toolbar group, on the same line as its chips.
///
/// Body size, not `.small()`: these name a group of controls rather than
/// annotating one, so they sit at the same size as the labels inside it and
/// are set apart by weight and colour instead.
fn group_caption(ui: &Ui, words: impl Into<String>) -> Node<Graph> {
    let caption = text(words, text_size(ui, &egui::TextStyle::Body));
    let weak = ui.visuals().weak_text_color();
    caption.strong().color(weak).into()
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
    samples_size(1)
}

/// `count` samples beside each other on one ground.
fn samples_size(count: usize) -> egui::Vec2 {
    let across = (SAMPLE_WIDTH + 2.0 * SAMPLE_PAD.x) * count as f32;
    egui::vec2(across, SAMPLE_STROKE + 2.0 * SAMPLE_PAD.y)
}

fn paint_samples(painter: &egui::Painter, rect: egui::Rect, samples: &[Sample]) {
    let Some(ground) = samples.first().map(|sample| sample.ground) else {
        return;
    };
    painter.rect_filled(rect, 2.0, ground);
    let mut left = rect.left_center() + egui::vec2(SAMPLE_PAD.x, 0.0);
    for sample in samples {
        if let Some((color, style)) = sample.line {
            painter.extend(line_sample(left, color, style));
        }
        left.x += SAMPLE_WIDTH + 2.0 * SAMPLE_PAD.x;
    }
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
        paint_samples(ui.painter(), args.rect, &[sample]);
    })
}

/// A line sample and what it lies on: see [`sample_atom`].
#[derive(Clone, Copy)]
struct Sample {
    ground: egui::Color32,
    line: Option<(egui::Color32, egui_plot::LineStyle)>,
}

/// A chip of either group: `text` after the `sample` of its line, where it
/// has one.
struct SeriesChip {
    id: Id,
    text: String,
    sample: Option<Sample>,
    selected: bool,
    enabled: bool,
    hover: String,
    a11y_name: String,
    /// The **Plot:** group's, of which exactly one is selected at a time.
    /// egui maps its own radio widgets to that role with a toggled state, so
    /// AT handling of the pairing is proven.
    radio: bool,
    act: ChipAct,
}

type ChipAct = Box<dyn Fn(&mut Graph, &egui::Response)>;

impl Draw<Graph> for SeriesChip {
    fn id(&self) -> Option<Id> {
        Some(self.id)
    }
    fn measure(&self, ui: &Ui) -> Measure {
        let spacing = ui.spacing();
        let size = text_size(ui, &egui::TextStyle::Button);
        let words = measure_text(ui, &self.text, size, &egui::FontFamily::Proportional);
        let mut pad = 2.0 * spacing.button_padding;
        let mut high = spacing.interact_size.y;
        if self.sample.is_some() {
            pad.x += sample_size().x + spacing.icon_spacing;
            high = high.max(sample_size().y + pad.y);
        }
        Measure {
            pad: Size { w: pad.x, h: pad.y },
            high,
            ..words
        }
    }
    fn draw(&self, graph: &mut Graph, at: Slot<'_>) {
        // From the left in a chip kept wider than its text now needs.
        let words = self.text.as_str();
        let words = words.atom_grow(true).atom_align(egui::Align2::LEFT_CENTER);
        let chip = match self.sample {
            Some(sample) => egui::Button::selectable(self.selected, (sample_atom(sample), words)),
            None => egui::Button::selectable(self.selected, words),
        };
        let chip = chip
            .wrap_mode(egui::TextWrapMode::Extend)
            .min_size(at.rect.size());
        let put = |ui: &mut Ui| ui.put(at.rect, chip);
        let mut chip = at.ui.add_enabled_ui(self.enabled, put).inner;
        chip = chip
            .on_hover_text(&self.hover)
            .on_disabled_hover_text(&self.hover)
            .a11y_label(&self.a11y_name);
        if self.radio {
            chip = chip.a11y_role(egui::accesskit::Role::RadioButton);
        }
        if chip.clicked() {
            (self.act)(graph, &chip);
        }
    }
}

impl SeriesChip {
    /// As wide as it has been while the meter stays in its mode: units and
    /// samples come and go, and nothing beside it moves.
    fn node(self) -> Node<Graph> {
        let kept = (self.id, self.sample.is_some());
        let chip: Piece<Graph> = Rc::new(self);
        leaf(chip).hold(kept)
    }
}

/// The room a row of the **Show:** list has for its line's sample, and round
/// it.
const SIGN_WIDTH: f32 = SAMPLE_WIDTH + 4.0 * SAMPLE_PAD.x;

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

    /// The two groups, side by side while both fit it.
    pub(super) fn series_row(
        &self,
        ui: &Ui,
        l10n: &Arc<Localizer>,
        tc: &ThemeColors,
        digits: ReadingDigits,
        gap: f32,
    ) -> Option<Node<Graph>> {
        let plot =
            (!self.series_options.is_empty()).then(|| self.plot_group(ui, l10n, tc, digits, gap));
        let show = (!self.overlays.is_empty()).then(|| self.show_group(ui, l10n, tc, gap));
        let show = show.map(|show| show.led_by(set_off(gap)));
        self.has_series_row().then(|| wrap![plot, show])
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
    /// it needs `room`: the axes keep it as units and values change, so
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
    /// Only there when the meter sends sub-values, so single-display meters
    /// see the toolbar exactly as before.
    fn plot_group(
        &self,
        ui: &Ui,
        l10n: &Arc<Localizer>,
        tc: &ThemeColors,
        digits: ReadingDigits,
        gap: f32,
    ) -> Node<Graph> {
        let caption = || group_caption(ui, tr!(l10n, "graph-plot"));
        let line = |line: Node<Self>| group(ui, line.gap(pt(gap)));
        let list = self.series_list(ui, l10n, tc, digits);
        choice(
            "plot group",
            forms![
                form("chips", line(row![caption(), self.series_chips(l10n, tc)])),
                form("list", line(row![caption(), list])),
            ],
        )
        .rank(Group::Plot)
    }

    /// Plot the series `choice` from now on.
    fn plot_series(&mut self, ctx: &egui::Context, choice: Option<String>) {
        // A series kept beside the plotted one changes places with it now, so
        // the switch shows with no reading coming (paused, a replay that has
        // ended). One not kept does once `draw_picked` has filled it in.
        self.pick_series(choice);
        ctx.request_repaint();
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

    /// The **Plot:** group's chips.
    ///
    /// The chip of the series drawn as the plotted line carries its sample:
    /// it is the only thing naming that line. The others carry none: picking
    /// one doesn't draw the line its series has now, and a series drawn
    /// beside the plotted one has its sample on its **Show:** chip.
    fn series_chips(&self, l10n: &Localizer, tc: &ThemeColors) -> Vec<Node<Graph>> {
        let chip = |series: Option<String>| {
            let label = series.as_deref();
            let (name, text) = self.plot_text(l10n, label);
            // The sample goes with the series drawn, the selected look
            // with the one chosen: they part while a choice waits for its
            // first reading, as after Clear while paused.
            let drawn = self.current_series.as_deref() == label;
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
            SeriesChip {
                id: id(("plot", &*name)),
                text,
                sample: drawn.then(|| self.plotted_sample(tc)),
                selected: self.selected_series.as_deref() == label,
                enabled: true,
                hover: hover.into_owned(),
                a11y_name: self.plot_a11y_name(l10n, label, &name).into_owned(),
                radio: true,
                act: Box::new(move |graph, chip| graph.plot_series(&chip.ctx, series.clone())),
            }
            .node()
        };
        self.plottable().into_iter().map(chip).collect()
    }

    /// The **Plot:** group as one button, with the plotted line's sample and
    /// name, that opens a list of the series with their readings.
    fn series_list(
        &self,
        ui: &Ui,
        l10n: &Arc<Localizer>,
        tc: &ThemeColors,
        digits: ReadingDigits,
    ) -> Node<Graph> {
        let entry = |series: Option<String>| {
            let label = series.as_deref();
            let name = self.plot_text(l10n, label).0.into_owned();
            ListedSeries {
                a11y_name: self.plot_a11y_name(l10n, label, &name).into_owned(),
                reading: self.reading_now(label, digits),
                name,
                on: label == self.selected_series.as_deref(),
                series,
            }
        };
        let entries: Vec<_> = self.plottable().into_iter().map(entry).collect();
        let (name, text) = self.plot_text(l10n, self.selected_series.as_deref());
        let sample = self.plotted_sample(tc);
        let content = sample_size().x + ui.spacing().icon_spacing + chip_text_width(ui, &text);
        let size = list_box_size(ui, content);
        let kept = ("plot list", name.into_owned());
        let (l10n, colors) = (l10n.clone(), (tc.reading(), tc.accent()));
        let list = Custom::new("graph plot list", size, move |graph: &mut Graph, at| {
            let ctx = at.ui.ctx().clone();
            let picked = show_series_list(at, &l10n, colors, (sample, &text), &entries);
            if let Some(series) = picked {
                graph.plot_series(&ctx, series);
            }
        });
        Node::from(list).hold(kept)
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
    /// chips of the lines drawn wrap where even they don't fit, and where that
    /// takes height the plot needs, the button alone carries their samples.
    fn show_group(
        &self,
        ui: &Ui,
        l10n: &Arc<Localizer>,
        tc: &ThemeColors,
        gap: f32,
    ) -> Node<Graph> {
        let lines = self.lines();
        let caption = || group_caption(ui, tr!(l10n, "graph-show"));
        let chip = |line, listed| self.line_chip(l10n, tc, line, listed).node();
        let is_drawn = |line: &&Line| line.state == LineState::Drawn;
        let all: Vec<_> = lines.iter().map(|line| chip(line, false)).collect();
        let drawn = lines.iter().filter(is_drawn).map(|line| chip(line, true));
        let drawn: Vec<_> = drawn.collect();
        let rest = lines.len() - drawn.len();
        // Kept under the list as its last line is ticked.
        let more = rest > 0 || self.show_list.is_some();
        let words = tr!(l10n, "graph-show-more", count = rest);
        let more = more.then(|| {
            let heard = tr!(l10n, "graph-show-more.a11y", count = rest);
            let more = self.lines_button(ui, l10n, &words, &heard);
            more.hold("graph more lines")
        });
        let all = row![caption(), all].gap(pt(gap));
        let drawn = wrap![caption(), drawn, more]
            .gap(pt(gap))
            .line_gap(pt(ui.spacing().item_spacing.y));
        let (on, of) = (lines.len() - rest, lines.len());
        let heard = tr!(l10n, "graph-show-drawn.a11y", drawn = on, count = of);
        let samples = lines.iter().filter(is_drawn);
        let samples: Vec<_> = samples.map(|line| self.line_sample(tc, line)).collect();
        let button = self.lines_button(ui, l10n, &format!("{on}/{of}"), &heard);
        let button = match samples.len() {
            0 => button,
            drawn => button.picture(samples_size(drawn), move |ui, rect| {
                paint_samples(ui.painter(), rect, &samples);
            }),
        };
        let list = row![caption(), button.hold("graph lines drawn")].gap(pt(gap));
        choice(
            "show group",
            forms![
                form("all", group(ui, all)),
                form("drawn", group(ui, drawn)),
                form("list", group(ui, list)),
            ],
        )
        .rank(Group::Show)
    }

    /// The chip that draws `line` or stops drawing it. `listed`: beside the
    /// button for the rest, which the chip leaves the row for.
    fn line_chip(
        &self,
        l10n: &Localizer,
        tc: &ThemeColors,
        line: &Line,
        listed: bool,
    ) -> SeriesChip {
        let name = self.series_text(l10n, &line.label);
        let with_units = self.series_in_several_units();
        let label = line.label.clone();
        // A toggle button, unlike the mutually exclusive **Plot:** chips, but
        // with the same naming problem, so the group goes in the accessible
        // name here too.
        SeriesChip {
            id: id(("show", &*name)),
            text: chip_text(l10n, &name, &line.unit, with_units).into_owned(),
            sample: Some(self.line_sample(tc, line)),
            selected: line.state == LineState::Drawn,
            enabled: line.state.can_toggle(),
            hover: self.line_hover(l10n, line, &name).into_owned(),
            a11y_name: overlay_chip_label(l10n, &name).into_owned(),
            radio: false,
            act: Box::new(move |graph, chip| {
                graph.click_overlay_chip(label.clone());
                graph.focus_more = listed && chip.has_focus();
                chip.ctx.request_repaint();
            }),
        }
    }

    fn line_sample(&self, tc: &ThemeColors, line: &Line) -> Sample {
        let style = |k| KeyStyle::Overlay(k).line(tc, self.solid_lines);
        Sample {
            ground: tc.plot_background(),
            line: line.place.map(style),
        }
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

    /// The button that opens the list of lines. It reads `words`, and a
    /// screen reader says `heard`.
    fn lines_button(
        &self,
        ui: &Ui,
        l10n: &Arc<Localizer>,
        words: &str,
        heard: &str,
    ) -> Button<Graph> {
        let size = text_size(ui, &egui::TextStyle::Button);
        let face = text(format!("{words} {LIST_ARROW}"), size);
        let l10n_of_list = l10n.clone();
        let more = Button::new("graph more lines", face, move |graph: &mut Graph, more| {
            graph.toggle_line_list(&more.ctx, &l10n_of_list, more.rect);
        });
        more.hover(tr!(l10n, "graph-show-more.hover"))
            .a11y_label(heard.to_owned())
            .each_frame(|graph, more| {
                graph.more_lines = Some(more.id);
                if std::mem::take(&mut graph.focus_more) {
                    more.request_focus();
                }
            })
    }

    /// Open the list of lines under its `button`, or close it.
    fn toggle_line_list(&mut self, ctx: &egui::Context, l10n: &Localizer, button: egui::Rect) {
        if self.show_list.is_some() {
            egui::Popup::close_id(ctx, line_list_id());
            return;
        }
        // Those on an axis drawn, then the others, and in each the lines of
        // one axis together, in the order of its first.
        let lines = self.lines();
        let drawn = self.drawn_units();
        let mut axes: Vec<&str> = Vec::new();
        for line in &lines {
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
            listbox::values_width(ctx, names.iter().map(|name| &**name), SIGN_WIDTH),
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
    /// button that opened it goes, and with the mode.
    pub(super) fn draw_line_list(
        &mut self,
        ctx: &egui::Context,
        l10n: &Localizer,
        tc: &ThemeColors,
        digits: ReadingDigits,
    ) {
        let button = self.more_lines;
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
                            tc.reading(),
                            egui::Role::CheckBox,
                            &overlay_chip_label(l10n, &name),
                            &name,
                            &self.reading_now(key, digits),
                            on.then_some((TICK, tc.accent())),
                            SIGN_WIDTH,
                            enabled,
                        );
                        if on && let Some(line) = line {
                            let middle = listbox::ROW_PADDING.x + listbox::MARK_WIDTH;
                            let middle = middle + SIGN_WIDTH / 2.0;
                            let at = row.rect.left_center() + egui::vec2(middle, 0.0);
                            let at = egui::Rect::from_center_size(at, sample_size());
                            paint_samples(ui.painter(), at, &[self.line_sample(tc, line)]);
                        }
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

/// A row of the **Plot:** group's list.
struct ListedSeries {
    /// `None` the main reading.
    series: Option<String>,
    name: String,
    a11y_name: String,
    reading: (String, String),
    on: bool,
}

/// The **Plot:** group's list, its box showing the plotted line's `sample`
/// and name. Returns the series picked.
fn show_series_list(
    at: Slot<'_>,
    l10n: &Localizer,
    (reading, accent): (egui::Color32, egui::Color32),
    content: (Sample, &str),
    entries: &[ListedSeries],
) -> Option<Option<String>> {
    let Slot { ui, rect, .. } = at;
    // The room for the list under its button, or over it if there is more
    // there.
    let window = ui.ctx().content_rect();
    let line = ui.spacing().interact_size.y;
    let under = window.bottom() - rect.top() - line;
    let height = under.max(rect.top() - window.top()) - 4.0 * line / 3.0;
    fit_list_arrow(ui);
    let least = 3.0 * ui.spacing().icon_width;
    let (response, picked) = listbox::listbox_dropdown(
        ui,
        "graph-plot-list",
        || entries.len(),
        |combo| {
            egui::ComboBox::width(combo, rect.width())
                .height(height.max(least))
                .selected_text((sample_atom(content.0), content.1))
        },
        |ui, was_open| {
            let names = entries.iter().map(|entry| entry.name.as_str());
            ui.set_width(listbox::values_width(ui.ctx(), names, 0.0));
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut picked = None;
            let mut rows = Vec::with_capacity(entries.len());
            for entry in entries {
                let mark = entry.on.then_some((LIVE_CHOICE_MARK, accent));
                let role = egui::Role::RadioButton;
                let (name, a11y_name) = (&entry.name, &entry.a11y_name);
                let row = value_row(
                    ui,
                    reading,
                    role,
                    a11y_name,
                    name,
                    &entry.reading,
                    mark,
                    0.0,
                    true,
                );
                if entry.on && !was_open {
                    row.request_focus();
                }
                if row.clicked() {
                    picked = Some(entry.series.clone());
                }
                rows.push(row);
            }
            navigate_choice_entries(ui.ctx(), &rows);
            crate::a11y::scroll_to_focus(ui);
            picked
        },
    );
    response
        .on_hover_text(tr!(l10n, "graph-plot-list.hover"))
        .a11y_label(&tr!(l10n, "graph-plot-list.a11y"));
    picked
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
    reading: egui::Color32,
    role: egui::Role,
    a11y_name: &str,
    name: &str,
    (value, unit): &(String, String),
    mark: Option<(&str, egui::Color32)>,
    sign: f32,
    enabled: bool,
) -> egui::Response {
    let row = ValueRow {
        name,
        value: (value, reading),
        unit: (unit, reading),
        mark,
        sign,
        enabled,
    };
    listbox::value_row(ui, role, a11y_name, &row)
}
