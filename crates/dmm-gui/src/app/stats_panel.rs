//! The statistics panel: min/max/mean/σ and the running integral of the
//! session since its last reset and of the readings the graph shows, as one
//! table that takes the shape its width allows.
//!
//! The table is transposed when it fits, one row per group; else it has one
//! column per group; else the groups are stacked. Where the panels need the
//! height, a wrapped line per group is another form,
//! `Min 0.00 mA · Max 108.51 mA · …`.
//!
//! The columns are as wide as the widest figure the panel has drawn since its
//! figures started over ([`StatsWidths`]), never as wide as the current one,
//! so a figure ticking from 9.99 to 10.00 never moves a column or changes the
//! shape.

use crate::settings::Panel;
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use dmm_lib::stats::{self, RunningStats, ShownDigits};
use dmm_shared::l10n::Localizer;
use dmm_shared::tr;
use eframe::egui::{self, Color32, FontId, Ui, text::LayoutJob, text::TextFormat};

use super::App;
use crate::a11y::ResponseA11yExt;
use crate::display::UNDER_READING;
use crate::layout::{
    Draw, Id, Len, Measure, Node, Rank, Slot, Text, choice, column, em, form, id, line_across,
    piece, pt, text,
};

/// The shapes the table may take in a column of panels, the best first: a
/// wrapped line per group is for where the height is short.
const IN_COLUMN: &[Shape] = &[
    Shape::Transposed,
    Shape::Columns,
    Shape::Stacked,
    Shape::Lines,
];
/// Under the big meter's reading, which gives it the height it takes.
const UNDER_BIG_METER: &[Shape] = &[Shape::Transposed, Shape::Columns, Shape::Stacked];

/// The shape the table is drawn in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// A row per group, a column per statistic.
    Transposed,
    /// A column per group, a row per statistic.
    Columns,
    /// The groups one under another, a row per statistic each.
    Stacked,
    /// A wrapped line of figures per group.
    Lines,
}

impl Shape {
    fn name(self) -> &'static str {
        match self {
            Self::Transposed => "transposed",
            Self::Columns => "columns",
            Self::Stacked => "stacked",
            Self::Lines => "lines",
        }
    }
}

/// One figure as it is drawn: the number apart from its unit, so numbers can
/// end on one edge and units start on another.
#[derive(Debug, Clone, PartialEq)]
struct Figure {
    number: String,
    unit: String,
}

impl Figure {
    /// A figure there is nothing to write for yet.
    fn absent() -> Self {
        Self {
            number: crate::NO_DATA.to_string(),
            unit: String::new(),
        }
    }

    /// The figure as one string, `0.00 mA`.
    fn text(&self) -> String {
        if self.unit.is_empty() {
            self.number.clone()
        } else {
            format!("{} {}", self.number, self.unit)
        }
    }
}

/// The statistics a group writes, in the order they are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stat {
    Min,
    Max,
    Mean,
    Sd,
    Integral,
    /// The readings at the two cursors apart: the cursors' group only.
    Delta,
}

impl Stat {
    const ALL: [Stat; 6] = [
        Stat::Min,
        Stat::Max,
        Stat::Mean,
        Stat::Sd,
        Stat::Integral,
        Stat::Delta,
    ];

    fn caption(self, l10n: &Localizer) -> Cow<'_, str> {
        match self {
            Stat::Min => tr!(l10n, "stats-min"),
            Stat::Max => tr!(l10n, "stats-max"),
            Stat::Mean => tr!(l10n, "stats-mean"),
            Stat::Sd => tr!(l10n, "stats-sd"),
            Stat::Integral => tr!(l10n, "stats-integral"),
            Stat::Delta => tr!(l10n, "stats-delta"),
        }
    }
}

/// Which readings a group's figures cover.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Group {
    /// Since the last reset, over the meter's main reading.
    Session,
    /// The readings the graph shows, in the unit it plots.
    Visible,
    /// The readings from cursor A to cursor B, while the Cursors tool is on.
    Cursors,
}

impl Group {
    fn name(self, l10n: &Localizer) -> Cow<'_, str> {
        match self {
            Group::Session => tr!(l10n, "stats-session"),
            Group::Visible => tr!(l10n, "stats-visible"),
            Group::Cursors => tr!(l10n, "stats-cursors"),
        }
    }

    /// What a screen reader calls the group: `A–B` is said as the
    /// cursors it lies between.
    fn spoken(self, l10n: &Localizer) -> Cow<'_, str> {
        match self {
            Group::Cursors => tr!(l10n, "stats-cursors.a11y"),
            _ => self.name(l10n),
        }
    }
}

/// How a group writes its figures.
#[derive(Clone, Copy)]
enum FigureStyle<'a> {
    /// In a range and to the resolution the meter showed the session in, by
    /// [`dmm_shared::stat_figure`], as `dmm-cli read`'s summary writes them.
    AsShown(&'a ShownDigits),
    /// To five significant digits in their own prefix: what the meter
    /// showed is the main reading's, and a plotted sub-value (a Raw value, a
    /// MIN/MAX in another prefix) may share its base unit and not its ranges.
    Significant,
    /// As the graph writes a plotted level ([`Graph::decimals`] of a point,
    /// of a mean): an NCV level's Min and Max are whole numbers, its mean
    /// and σ get one decimal.
    ///
    /// [`Graph::decimals`]: crate::graph::Graph::decimals
    Level,
}

/// One group's figures, written once a frame for every shape to draw.
#[derive(Debug, Clone)]
struct FormattedStatsGroup {
    group: Group,
    min: Figure,
    max: Figure,
    avg: Figure,
    /// Sample standard deviation, written like the average.
    sd: Figure,
    /// `None` when the unit has no integral.
    integral: Option<Figure>,
    /// The cursors' group's Δ, `None` for the other groups.
    delta: Option<Figure>,
    count: u64,
    /// Seconds from the first to the last reading the figures cover; the
    /// cursors' group's are the time between them, `None` until both are
    /// placed.
    span: Option<f64>,
}

impl FormattedStatsGroup {
    /// The figures of `stats`, captioned with `unit` and written in `style`.
    ///
    /// The integral arrives already scaled to its display unit (see
    /// [`stats::integral_display`]) as `(value, display_unit)`, and is
    /// written by [`dmm_shared::stat_figure`] to five significant digits.
    /// `delta`, the cursors' group's only, is written as a point is.
    fn new(
        group: Group,
        stats: &RunningStats,
        unit: &str,
        style: FigureStyle<'_>,
        integral: Option<(f64, &str)>,
        span: Option<f64>,
    ) -> Self {
        Self::with_delta(group, stats, unit, style, integral, span, None)
    }

    fn with_delta(
        group: Group,
        stats: &RunningStats,
        unit: &str,
        style: FigureStyle<'_>,
        integral: Option<(f64, &str)>,
        span: Option<f64>,
        delta: Option<Option<f64>>,
    ) -> Self {
        let (point, mean, shown) = match style {
            FigureStyle::AsShown(shown) => (None, None, Some(shown)),
            FigureStyle::Significant => (None, None, None),
            FigureStyle::Level => (Some(0), Some(1), None),
        };
        let figure = |v: Option<f64>, decimals: Option<usize>| -> Figure {
            match (v, decimals) {
                (Some(val), Some(decimals)) => Figure {
                    number: format!("{val:.decimals$}"),
                    unit: unit.to_string(),
                },
                (Some(val), None) => {
                    let (number, unit) = dmm_shared::stat_figure(val, unit, shown);
                    Figure {
                        number,
                        unit: unit.into_owned(),
                    }
                }
                (None, _) => Figure::absent(),
            }
        };
        let integral = integral.map(|(val, disp_unit)| {
            let (number, disp_unit) = dmm_shared::stat_figure(val, disp_unit, None);
            Figure {
                number,
                unit: disp_unit.into_owned(),
            }
        });
        Self {
            group,
            min: figure(stats.min, point),
            max: figure(stats.max, point),
            avg: figure(stats.avg(), mean),
            sd: figure(stats.std_dev(), mean),
            integral,
            delta: delta.map(|d| figure(d, point)),
            count: stats.count,
            span,
        }
    }

    /// The figure of `stat`, `None` for an integral the unit lacks.
    fn figure(&self, stat: Stat) -> Option<&Figure> {
        match stat {
            Stat::Min => Some(&self.min),
            Stat::Max => Some(&self.max),
            Stat::Mean => Some(&self.avg),
            Stat::Sd => Some(&self.sd),
            Stat::Integral => self.integral.as_ref(),
            Stat::Delta => self.delta.as_ref(),
        }
    }

    /// The span as the group writes it: the cursors' to the hundredth of a
    /// second, as a short pulse is measured; the others' whole.
    fn span_text(&self) -> String {
        match (self.group, self.span) {
            // Rounded first: 59.997 s is a minute, not "60.00 s".
            (Group::Cursors, Some(secs)) if secs.is_finite() && (secs * 100.0).round() < 6000.0 => {
                format!("{secs:.2} s")
            }
            _ => span_text(self.span),
        }
    }

    /// Whether `other` writes exactly the same figures over as many
    /// readings: the visible window covering the whole session.
    fn repeats(&self, other: &Self) -> bool {
        self.count == other.count
            && self.min == other.min
            && self.max == other.max
            && self.avg == other.avg
            && self.sd == other.sd
            && self.integral == other.integral
    }
}

/// How the graph's figures are written: as a level, as the meter showed
/// the main reading, or to five significant digits for a sub-value.
///
/// The visible and cursors' groups take the session's ranges, so a window
/// lying wholly before a range the meter has since left may be written in a
/// range it did not show itself; accepted, as the groups then read alike.
fn plotted_style<'a>(graph: &crate::graph::Graph, shown: &'a ShownDigits) -> FigureStyle<'a> {
    if graph.plots_levels() {
        FigureStyle::Level
    } else if graph.plots_main() {
        FigureStyle::AsShown(shown)
    } else {
        FigureStyle::Significant
    }
}

/// The cursors' group while their tool is on: what they measure, or
/// dashes until both are placed.
fn cursor_group(
    graph: &mut crate::graph::Graph,
    shown: &ShownDigits,
) -> Option<FormattedStatsGroup> {
    if !graph.cursors.active {
        return None;
    }
    let measure = graph.cursor_measure();
    let unit = graph.plotted_unit().to_string();
    let style = plotted_style(graph, shown);
    Some(match measure {
        Some(m) => FormattedStatsGroup::with_delta(
            Group::Cursors,
            &m.stats,
            &unit,
            style,
            m.integral
                .and_then(|raw| stats::integral_display(raw, &unit)),
            Some(m.dt),
            Some(m.delta),
        ),
        None => FormattedStatsGroup::with_delta(
            Group::Cursors,
            &RunningStats::new(),
            &unit,
            style,
            None,
            None,
            Some(None),
        ),
    })
}

/// The cursor readout's figures from their group: `ΔT 2.37 s`, `Δ 0.03 mA`
/// and, `full`, the rest, each but the last ending in the separator, as
/// the wrapped lines write them. Empty until both cursors are placed.
fn cursor_readout(l10n: &Localizer, g: &FormattedStatsGroup, full: bool) -> Vec<String> {
    if g.span.is_none() {
        return Vec::new();
    }
    let figure = |s: Stat| {
        g.figure(s)
            .map(|f| format!("{} {}", s.caption(l10n), f.text()))
    };
    // ΔT is notation, as Δ and σ are.
    let mut figures = vec![format!("\u{394}T {}", g.span_text())];
    figures.extend(figure(Stat::Delta));
    if full {
        figures.extend(
            [Stat::Integral, Stat::Mean, Stat::Sd]
                .into_iter()
                .filter_map(figure),
        );
        figures.push(tr!(l10n, "stats-count", count = g.count).into_owned());
    }
    let last = figures.len().saturating_sub(1);
    for f in &mut figures[..last] {
        f.push_str(SEPARATOR.trim_end());
    }
    figures
}

/// A span as the graph's time axis writes one: `59 s`, `1m 49s`, `2h 05m`.
fn span_text(secs: Option<f64>) -> String {
    let Some(secs) = secs.filter(|s| s.is_finite() && *s >= 0.0) else {
        return crate::NO_DATA.to_string();
    };
    let whole = secs.floor() as u64;
    if whole < 60 {
        format!("{whole} s")
    } else if whole < 3600 {
        format!("{}m {:02}s", whole / 60, whole % 60)
    } else {
        format!("{}h {:02}m", whole / 3600, whole % 3600 / 60)
    }
}

/// The least gap between two columns, which the shape is picked at, and the
/// most the room left over spreads them to: tight in a narrow panel, airy
/// in a wide one.
const MIN_GAP: f32 = 8.0;
const MAX_GAP: f32 = 24.0;

/// The size of the table's text in a column. What stands around it is in
/// proportion where that is another size.
const TEXT: f32 = 12.0;

/// Between two figures on a wrapped line.
const SEPARATOR: &str = " \u{b7} ";

/// Reset's icon: an arrow turning back, as an undo is drawn.
const RESET_ICON: &str = "\u{21BA}";
/// Its size at scale 1: the captions', so it sits in the line as a glyph.
const RESET_ICON_SIZE: f32 = 12.0;

/// The span template a slot is sized for, so the table holds still as the
/// span grows through the first hour.
const SPAN_TEMPLATE: &str = "59m 59s";

/// Characters the number column is always wide enough for: a sign, five
/// digits and the point.
const MIN_NUMBER_CHARS: usize = 7;
/// A base unit and a prefix.
const MIN_UNIT_CHARS: usize = 2;
/// An integral's unit and a prefix, `µAh`.
const MIN_INTEGRAL_UNIT_CHARS: usize = 3;
/// Digits of a count, `#1103`, until a session counts more.
const MIN_COUNT_DIGITS: usize = 4;

/// The widest figure parts the panel has drawn since its figures started
/// over, in characters. The columns are sized from these, not from the
/// figures of the frame: a figure that grows widens its column once, and one
/// that shrinks back moves nothing, so the table never flips between shapes
/// as the readings change.
#[derive(Debug, Default, Clone, PartialEq, Eq, Hash)]
pub(super) struct StatsWidths {
    /// When the session's figures started, as last seen: they start over
    /// on Reset, Clear and a new series, drawn or not.
    since: Option<std::time::Instant>,
    /// The groups drawn, as last seen: hiding the graph or the cursors
    /// takes the widths their figures brought away with them.
    groups: Vec<Group>,
    number: usize,
    unit: usize,
    integral_unit: usize,
    count: usize,
}

impl StatsWidths {
    /// Widen for `groups`, after starting over if the session did, which
    /// began `since`, or the groups drawn changed.
    fn update(&mut self, since: Option<std::time::Instant>, groups: &[FormattedStatsGroup]) {
        if since != self.since
            || !groups
                .iter()
                .map(|g| g.group)
                .eq(self.groups.iter().copied())
        {
            *self = Self {
                since,
                groups: groups.iter().map(|g| g.group).collect(),
                ..Self::default()
            };
        }
        let chars = |s: &str| s.chars().count();
        for g in groups.iter() {
            for f in [&g.min, &g.max, &g.avg, &g.sd] {
                self.number = self.number.max(chars(&f.number));
                self.unit = self.unit.max(chars(&f.unit));
            }
            if let Some(f) = &g.integral {
                self.number = self.number.max(chars(&f.number));
                self.integral_unit = self.integral_unit.max(chars(&f.unit));
            }
            if let Some(f) = &g.delta {
                self.number = self.number.max(chars(&f.number));
                self.unit = self.unit.max(chars(&f.unit));
            }
            self.count = self.count.max(g.count.to_string().len());
        }
    }

    fn number(&self) -> usize {
        self.number.max(MIN_NUMBER_CHARS)
    }

    fn unit(&self) -> usize {
        self.unit.max(MIN_UNIT_CHARS)
    }

    fn integral_unit(&self) -> usize {
        self.integral_unit.max(MIN_INTEGRAL_UNIT_CHARS)
    }

    fn count(&self) -> usize {
        self.count.max(MIN_COUNT_DIGITS)
    }

    /// The count as wide as its column is kept for, `#0000`.
    fn count_template<'a>(&self, l10n: &'a Localizer) -> Cow<'a, str> {
        tr!(l10n, "stats-count", count = "0".repeat(self.count()))
    }
}

/// Width of `text` in `font` as it is drawn, unrounded: a width rounded up
/// to the pixel would move a right-aligned figure off its edge.
fn text_width(ui: &Ui, text: &str, font: &FontId) -> f32 {
    let mut job = LayoutJob::simple_singleline(text.to_string(), font.clone(), Color32::WHITE);
    job.round_output_to_gui = false;
    ui.fonts_mut(|f| f.layout_job(job).size().x)
}

/// The fonts, colours and widths every shape is laid out from.
#[derive(Clone)]
struct Metrics {
    /// Captions and group names.
    main: FontId,
    /// The heading, the statistic captions over a transposed table, and the
    /// span and count.
    sub: FontId,
    /// Numbers and units, and the wrapped lines.
    mono: FontId,
    /// Reset's icon.
    icon: FontId,
    /// One monospace cell.
    digit: f32,
    /// Between two columns: [`MIN_GAP`] when the shape is picked, up to
    /// [`MAX_GAP`] once the room left over is spread between them.
    gap: f32,
    /// The text's scale, the big meter's.
    scale: f32,
    /// Between a group's name, span and count.
    small: f32,
    /// A wrapped line's continuation.
    indent: f32,
    number_w: f32,
    unit_w: f32,
    integral_unit_w: f32,
    /// The widest caption of the rows drawn, in `main`.
    caption_w: f32,
    /// The widest group name, in `main`.
    name_w: f32,
    /// Each group's name in `sub`, in the groups' order: over its column.
    group_names: Vec<f32>,
    /// Each statistic's caption in `sub`, in the statistics' order: over its
    /// column in a transposed table.
    stat_captions: Vec<f32>,
    /// Session's name in `main`, which Reset follows.
    session_w: f32,
    /// The slot a group's name takes at the start of its row or line: the
    /// widest name, or Session's with Reset after it.
    name_slot: f32,
    span_w: f32,
    count_w: f32,
    heading_w: f32,
    reset_w: f32,
    /// A space in `main`, `sub` and `mono`.
    space: [f32; 3],
    text: Color32,
    weak: Color32,
    heading: Color32,
    /// The cursors' colour, their group's name and figures.
    cursor: Color32,
}

impl Metrics {
    /// The unit slot of `stat`.
    fn unit_slot(&self, stat: Stat) -> f32 {
        match stat {
            Stat::Integral => self.integral_unit_w,
            _ => self.unit_w,
        }
    }

    /// The unit column shared by every row of a group.
    fn unit_column(&self, stats: &[Stat]) -> f32 {
        stats.iter().map(|s| self.unit_slot(*s)).fold(0.0, f32::max)
    }

    fn format(&self, font: &FontId, color: Color32) -> TextFormat {
        TextFormat {
            font_id: font.clone(),
            color,
            valign: egui::Align::BOTTOM,
            ..Default::default()
        }
    }

    fn space_in(&self, font: &FontId) -> f32 {
        if *font == self.mono {
            self.space[2]
        } else if *font == self.sub {
            self.space[1]
        } else {
            self.space[0]
        }
    }
}

/// One drawn line of the table as a single galley: each cell a section
/// placed at its x by its leading space, after a real space, so a selection
/// copies the line as `Min 0.00 mA 0.00 mA` and a screen reader reads it as
/// one line. Session's line leaves a slot for Reset, which splits it into
/// the galleys either side.
struct RowJob {
    job: LayoutJob,
    /// Where the line's next text may start, from the line's left edge.
    x: f32,
    /// The text before Reset, and where Reset starts.
    before_reset: Option<(LayoutJob, f32)>,
}

fn empty_job() -> LayoutJob {
    LayoutJob {
        round_output_to_gui: false,
        ..Default::default()
    }
}

impl RowJob {
    fn new() -> Self {
        Self {
            job: empty_job(),
            x: 0.0,
            before_reset: None,
        }
    }

    /// Leave Reset's slot at `x`, after a small gap, `m.reset_w` wide: the
    /// text after it goes in a galley of its own.
    fn reset_slot(&mut self, m: &Metrics, x: f32) {
        let before = std::mem::replace(&mut self.job, empty_job());
        self.before_reset = Some((before, x));
        self.x = x + m.reset_w;
    }

    /// `text`, `width` wide, starting at `x` or right after what is there.
    fn put(&mut self, m: &Metrics, x: f32, text: &str, width: f32, font: &FontId, color: Color32) {
        let format = m.format(font, color);
        let (text, start) = if self.job.text.is_empty() {
            (Cow::Borrowed(text), self.x)
        } else {
            (Cow::Owned(format!(" {text}")), self.x + m.space_in(font))
        };
        let lead = (x - start).max(0.0);
        self.job.append(&text, lead, format);
        self.x = start + lead + width;
    }

    /// `text` ending at `right`.
    fn put_right(
        &mut self,
        m: &Metrics,
        ui: &Ui,
        right: f32,
        text: &str,
        font: &FontId,
        color: Color32,
    ) {
        let w = text_width(ui, text, font);
        self.put(m, right - w, text, w, font, color);
    }

    /// `text` starting at `left`.
    fn put_left(
        &mut self,
        m: &Metrics,
        ui: &Ui,
        left: f32,
        text: &str,
        font: &FontId,
        color: Color32,
    ) {
        let w = text_width(ui, text, font);
        self.put(m, left, text, w, font, color);
    }
}

/// `m` with the room `shape` leaves in `available` spread between its
/// columns: the widest gap up to [`MAX_GAP`] that still fits. The shape was
/// picked at the least gap, so this never changes it.
///
/// Searched rather than worked out: the gap after Session's column grows
/// nothing while Reset already holds the next name off, so the width is
/// not one slope in the gap. It never shrinks as the gap grows, so the gap
/// found only grows with the room.
fn spread(
    m: &Metrics,
    groups: &[FormattedStatsGroup],
    stats: &[Stat],
    shape: Shape,
    available: f32,
) -> Metrics {
    if !matches!(shape, Shape::Columns | Shape::Transposed) {
        return m.clone();
    }
    // One copy, its gap tried in turn.
    let mut trial = m.clone();
    let mut fits = |gap: f32| {
        trial.gap = gap;
        let width = match shape {
            Shape::Columns => columns_width(&trial, groups, stats),
            _ => transposed_width(&trial, stats),
        };
        width <= available
    };
    let (mut lo, mut hi) = (m.gap, MAX_GAP * m.scale);
    if fits(hi) {
        lo = hi;
    } else {
        // A tenth of a point is finer than anyone sees.
        while hi - lo > 0.1 {
            let mid = (lo + hi) / 2.0;
            if fits(mid) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
    }
    Metrics {
        gap: lo,
        ..m.clone()
    }
}

/// The first column of a transposed table: a group's name slot, its span
/// and its count, or the heading over them.
fn transposed_first(m: &Metrics) -> f32 {
    m.heading_w
        .max(m.name_slot + m.small + m.span_w + m.small + m.count_w)
}

/// The number slot of `stat`'s column in a transposed table: its caption is
/// centred over the numbers and units, and a caption wider than them
/// widens the slot.
fn transposed_number(m: &Metrics, stats: &[Stat], i: usize) -> f32 {
    m.number_w
        .max(m.stat_captions[i] - m.digit - m.unit_slot(stats[i]))
}

fn transposed_width(m: &Metrics, stats: &[Stat]) -> f32 {
    let columns: f32 = (0..stats.len())
        .map(|i| m.gap + transposed_number(m, stats, i) + m.digit + m.unit_slot(stats[i]))
        .sum();
    transposed_first(m) + columns
}

/// One group's column in a column table.
struct Column {
    /// Where its numbers end and, a cell on, its units start.
    number_edge: f32,
    /// The middle of its cell, which its name is centred on.
    centre: f32,
}

/// Where a column table puts things: its caption column's width, each
/// group's column, and how wide it all is.
///
/// Each group's name is centred over its numbers and units, so a name
/// longer than them (a translation) has room either side. The heading sits
/// in the corner over the captions, on the line of the names, reaching right
/// into the space the first name leaves before it: the caption column widens
/// only by what the heading still lacks there. Reset follows Session's name,
/// centred with it, and a column moves right by what the name before would
/// otherwise touch.
fn columns_layout(
    m: &Metrics,
    groups: &[FormattedStatsGroup],
    stats: &[Stat],
) -> (f32, Vec<Column>, f32) {
    let unit_col = m.unit_column(stats);
    // Session's name is centred with Reset after it, as one.
    let names: Vec<f32> = groups
        .iter()
        .zip(&m.group_names)
        .map(|(g, name)| match g.group {
            Group::Session => name + m.small + m.reset_w,
            _ => *name,
        })
        .collect();
    // A cell is the number slot (wide enough for the span ending on its
    // edge), a cell's gap and the unit column; a name wider than that
    // widens the number slot.
    let cells: Vec<(f32, f32)> = names
        .iter()
        .map(|name| {
            let number = m.number_w.max(m.span_w);
            let cell = number + m.digit + unit_col;
            let number = number + (name - cell).max(0.0);
            (number, number + m.digit + unit_col)
        })
        .collect();
    let first_name_at = cells
        .first()
        .zip(names.first())
        .map_or(0.0, |((_, cell), name)| m.gap + (cell - name) / 2.0);
    let caption = m.caption_w.max(m.heading_w + m.gap - first_name_at);
    let mut columns = Vec::with_capacity(cells.len());
    let mut x = caption;
    // Where the line of names ends (Reset included), and where the line of
    // counts does: a count may run on past its unit slot.
    let mut names_end = 0.0_f32;
    let mut counts_end = 0.0_f32;
    for (i, ((number, cell), name)) in cells.iter().zip(&names).enumerate() {
        let mut start = x + m.gap;
        if i > 0 {
            // Clear of the name before, and of the count before by the span.
            let name_at = start + (cell - name) / 2.0;
            let span_at = start + number - m.span_w;
            let clash = (names_end + m.small - name_at).max(counts_end + m.small - span_at);
            start += clash.max(0.0);
        }
        let centre = start + cell / 2.0;
        names_end = centre + name / 2.0;
        counts_end = start + number + m.digit + m.count_w;
        columns.push(Column {
            number_edge: start + number,
            centre,
        });
        x = start + cell;
    }
    // The last count may run on past its unit slot, Reset past the cell.
    let width = columns.last().map_or(caption, |c| {
        (c.number_edge + m.digit + unit_col.max(m.count_w)).max(names_end)
    });
    (caption, columns, width)
}

fn columns_width(m: &Metrics, groups: &[FormattedStatsGroup], stats: &[Stat]) -> f32 {
    columns_layout(m, groups, stats).2
}

/// One line of the table: its text, what a screen reader says of it, and the
/// gap over it beside the usual one.
struct Line {
    row: RowJob,
    said: String,
    above: f32,
}

impl Line {
    fn new(row: RowJob, said: impl Into<String>) -> Self {
        Self {
            row,
            said: said.into(),
            above: 0.0,
        }
    }

    /// How high it is drawn.
    fn height(&self, ui: &Ui, m: &Metrics) -> f32 {
        let high = |job: &LayoutJob| ui.fonts_mut(|f| f.layout_job(job.clone())).size().y;
        let line = match &self.row.before_reset {
            // Reset is a control, in a row as high as one.
            Some((before, _)) => high(before)
                .max(ui.fonts_mut(|f| f.row_height(&m.icon)))
                .max(ui.spacing().interact_size.y),
            None => high(&self.row.job),
        };
        self.above + line
    }

    /// A line of the table, Reset in the slot its row left for it: right
    /// after Session's name, the figures it starts over. The text either side
    /// is a galley of its own, so the button takes its own hover and click,
    /// and a selection still copies the line as it reads.
    fn draw(self, app: &mut App, ui: &mut Ui, m: &Metrics) {
        let Self { row, said, above } = self;
        ui.add_space(above);
        let label = |ui: &mut Ui, job: LayoutJob, said: &str| {
            ui.add(egui::Label::new(job).extend()).a11y_label(said)
        };
        let Some((before, reset_x)) = row.before_reset else {
            label(ui, row.job, &said);
            return;
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let first = label(ui, before, &said);
            ui.add_space((reset_x - first.rect.width()).max(0.0));
            let reset = reset_button(ui, app, m, first.rect.height());
            if !row.job.text.is_empty() {
                // What a screen reader needs of the line is in the first
                // galley's name.
                let rest = label(ui, row.job, "");
                crate::a11y::hide_from_screen_readers(ui, rest.id);
            }
            // Under Touch a finger takes Reset from a control's width, but
            // only up to the gaps between the lines: a reach into the lines
            // around it would start the statistics over on a tap meant for
            // them.
            let reach = egui::vec2(
                crate::app::Sizing::of(ui.ctx()).control,
                reset.rect.height() + ui.spacing().item_spacing.y,
            );
            if reset.clicked() || crate::app::Sizing::tapped_around(ui, &reset, reach) {
                app.reset_session();
            }
        });
    }
}

/// The session-stats reset control, drawn like the big-meter toggle: a
/// small icon button in the weak text colour, so it reads as a control
/// beside the figures rather than one of them, and fits the line of the
/// groups' names at any width the column layout takes. Named for a
/// screen reader.
fn reset_button(ui: &mut Ui, app: &App, m: &Metrics, height: f32) -> egui::Response {
    let weak = ui.visuals().weak_text_color();
    let name = tr!(app.l10n, "stats-reset").into_owned();
    // The line's height: a button any taller would push the line apart.
    let size = egui::vec2(m.reset_w, height);
    let button = |ui: &mut Ui| {
        ui.add_sized(
            size,
            egui::Button::new(
                egui::RichText::new(RESET_ICON)
                    .font(m.icon.clone())
                    .color(weak),
            )
            .small()
            .frame_when_inactive(false),
        )
    };
    // Named, as the lines before it are not the same in every shape.
    let named = egui::UiBuilder::new().scope_id(egui::Id::unique("stats-reset"));
    ui.scope_builder(named, button)
        .inner
        .on_hover_text(tr!(app.l10n, "stats-reset.hover").as_ref())
        .a11y_label(&name)
}

/// What the table shows, to be laid out at any size of its text.
struct Figures {
    l10n: Arc<Localizer>,
    groups: Rc<[FormattedStatsGroup]>,
    stats: Rc<[Stat]>,
    widths: StatsWidths,
    heading: Color32,
    cursor: Color32,
    /// The sizes asked for so far, by their bits.
    sheets: RefCell<HashMap<u32, Rc<Sheet>>>,
}

impl Figures {
    /// The figures with their text at `text` points.
    fn sheet(&self, ui: &Ui, text: f32) -> Rc<Sheet> {
        let mut sheets = self.sheets.borrow_mut();
        let sheet = || Rc::new(Sheet::new(ui, self, text / TEXT));
        sheets.entry(text.to_bits()).or_insert_with(sheet).clone()
    }

    fn metrics(&self, ui: &Ui, scale: f32) -> Metrics {
        let main = FontId::proportional(TEXT * scale);
        let sub = FontId::proportional(11.0 * scale);
        let mono = FontId::monospace(TEXT * scale);
        let digit = text_width(ui, "0", &mono);
        let Self {
            l10n,
            groups,
            stats,
            widths,
            ..
        } = self;
        let count_template = widths.count_template(l10n);
        let span_w = groups
            .iter()
            .map(|g| text_width(ui, &g.span_text(), &sub))
            .fold(text_width(ui, SPAN_TEMPLATE, &sub), f32::max);
        let icon = FontId::proportional(RESET_ICON_SIZE * scale);
        let reset_w = text_width(ui, RESET_ICON, &icon) + 2.0 * ui.spacing().button_padding.x;
        let name_w = groups
            .iter()
            .map(|g| text_width(ui, &g.group.name(l10n), &main))
            .fold(0.0, f32::max);
        let session_w = text_width(ui, &Group::Session.name(l10n), &main);
        let small = 6.0 * scale;
        let visuals = ui.visuals();
        Metrics {
            caption_w: stats
                .iter()
                .map(|s| text_width(ui, &s.caption(l10n), &main))
                .fold(0.0, f32::max),
            name_w,
            group_names: groups
                .iter()
                .map(|g| text_width(ui, &g.group.name(l10n), &sub))
                .collect(),
            stat_captions: stats
                .iter()
                .map(|s| text_width(ui, &s.caption(l10n), &sub))
                .collect(),
            session_w,
            name_slot: name_w.max(session_w + small + reset_w),
            span_w,
            count_w: text_width(ui, &count_template, &sub),
            heading_w: text_width(ui, &tr!(l10n, "stats-heading"), &sub),
            reset_w,
            number_w: digit * widths.number() as f32,
            unit_w: digit * widths.unit() as f32,
            integral_unit_w: digit * widths.integral_unit() as f32,
            digit,
            gap: MIN_GAP * scale,
            scale,
            small,
            indent: 12.0 * scale,
            space: [
                text_width(ui, " ", &main),
                text_width(ui, " ", &sub),
                text_width(ui, " ", &mono),
            ],
            text: visuals.text_color(),
            weak: visuals.weak_text_color(),
            heading: self.heading,
            cursor: self.cursor,
            main,
            sub,
            mono,
            icon,
        }
    }
}

/// The groups' figures as they are written, with what they are laid out
/// from: all that any shape of the table takes.
struct Sheet {
    l10n: Arc<Localizer>,
    m: Metrics,
    groups: Rc<[FormattedStatsGroup]>,
    stats: Rc<[Stat]>,
    /// The room a wrapped line gives the span and count, and each statistic
    /// with its caption: by the columns' widths, not the figures of the frame.
    meta_w: f32,
    figure_ws: Vec<f32>,
}

impl Sheet {
    fn new(ui: &Ui, of: &Figures, scale: f32) -> Self {
        let m = of.metrics(ui, scale);
        let count = of.widths.count_template(&of.l10n);
        let meta = format!("{SPAN_TEMPLATE}{SEPARATOR}{count}");
        let figure = |s: &Stat| {
            text_width(ui, &format!("{} ", s.caption(&of.l10n)), &m.mono)
                + m.number_w
                + m.digit
                + m.unit_slot(*s)
        };
        Self {
            meta_w: text_width(ui, &meta, &m.mono),
            figure_ws: of.stats.iter().map(figure).collect(),
            l10n: of.l10n.clone(),
            m,
            groups: of.groups.clone(),
            stats: of.stats.clone(),
        }
    }

    /// The lines of `shape`, `width` wide.
    fn drawn(&self, ui: &Ui, shape: Shape, width: f32) -> Vec<Line> {
        let spread = || spread(&self.m, &self.groups, &self.stats, shape, width);
        match shape {
            Shape::Transposed => self.transposed(ui, &spread()),
            Shape::Columns => self.columns(ui, &spread()),
            Shape::Stacked => self.stacked(ui, width),
            Shape::Lines => self.lines(ui, width),
        }
    }

    /// The narrowest `shape` is whole at.
    fn least(&self, shape: Shape) -> f32 {
        let m = &self.m;
        match shape {
            Shape::Transposed => transposed_width(m, &self.stats),
            Shape::Columns => columns_width(m, &self.groups, &self.stats),
            Shape::Stacked => {
                let caption = m.caption_w.max(m.name_w);
                let number = m.number_w.max(m.span_w);
                caption + m.gap + number + m.digit + m.unit_column(&self.stats)
            }
            Shape::Lines => {
                let widest = self.figure_ws.iter().copied().fold(self.meta_w, f32::max);
                (m.indent + widest).max(m.name_slot)
            }
        }
    }

    /// The caption column of the stacked shape with each group's span and
    /// count on the line of its name: Session's line holds its name, Reset,
    /// then its span.
    fn stacked_inline_caption(&self) -> f32 {
        let m = &self.m;
        let reset_end = m.session_w + 2.0 * m.small + m.reset_w;
        let number = m.number_w.max(m.span_w);
        let clear = reset_end + m.span_w - m.gap - number;
        m.caption_w.max(m.name_w).max(clear)
    }

    /// How wide the stacked shape is with that.
    fn stacked_inline_width(&self) -> f32 {
        let m = &self.m;
        let number = m.number_w.max(m.span_w);
        let unit = m.unit_column(&self.stats).max(m.count_w);
        self.stacked_inline_caption() + m.gap + number + m.digit + unit
    }

    /// The colour of `group`'s figures: dimmed while the visible window
    /// repeats the session's, the cursors' own for theirs, as their lines
    /// and readout are drawn.
    fn figure_color(&self, m: &Metrics, g: &FormattedStatsGroup) -> Color32 {
        match g.group {
            Group::Visible if g.repeats(&self.groups[0]) => m.weak,
            Group::Cursors => m.cursor,
            _ => m.text,
        }
    }

    /// The colour of `group`'s name: the heading's, the cursors' for theirs.
    fn name_color(m: &Metrics, g: &FormattedStatsGroup) -> Color32 {
        Self::name_color_or(m, g, m.heading)
    }

    /// The cursors' colour for anything of their group alone (its name,
    /// span, count, and captions where they head its figures only), so the
    /// group reads as one block in their colour; `other` for the rest.
    fn name_color_or(m: &Metrics, g: &FormattedStatsGroup, other: Color32) -> Color32 {
        match g.group {
            Group::Cursors => m.cursor,
            _ => other,
        }
    }

    /// The colour of a group's span and count: weak, the cursors' for theirs.
    fn meta_color(m: &Metrics, g: &FormattedStatsGroup) -> Color32 {
        Self::name_color_or(m, g, m.weak)
    }

    /// The colour of a caption over or beside several groups: `other`, but
    /// the cursors' for Δ, which only their group has.
    fn caption_color(m: &Metrics, stat: Stat, other: Color32) -> Color32 {
        match stat {
            Stat::Delta => m.cursor,
            _ => other,
        }
    }

    /// `1103 readings over 1m 49s`, what a screen reader says of a group's
    /// span and count.
    fn group_summary(l10n: &Localizer, g: &FormattedStatsGroup) -> String {
        tr!(
            l10n,
            "stats-count.a11y",
            count = g.count,
            span = g.span_text()
        )
        .into_owned()
    }

    /// What a screen reader says of a figure: its number, then its unit's
    /// name.
    fn spoken_figure(l10n: &Localizer, f: &Figure) -> String {
        if f.unit.is_empty() {
            f.number.clone()
        } else {
            let unit = crate::display::spoken_unit(l10n, &f.unit, &f.number);
            format!("{} {unit}", f.number)
        }
    }

    /// A row per group, a column per statistic, the heading and the
    /// statistics' captions over them.
    fn transposed(&self, ui: &Ui, m: &Metrics) -> Vec<Line> {
        let Self {
            l10n,
            groups,
            stats,
            ..
        } = self;
        let mut lines = Vec::new();
        let first = transposed_first(m);
        // Each statistic's number edge, and the middle of its cell, which
        // its caption is centred on.
        let mut edges = Vec::with_capacity(stats.len());
        let mut centres = Vec::with_capacity(stats.len());
        let mut x = first;
        for (i, s) in stats.iter().enumerate() {
            let start = x + m.gap;
            x = start + transposed_number(m, stats, i);
            edges.push(x);
            x += m.digit + m.unit_slot(*s);
            centres.push((start + x) / 2.0);
        }
        let heading = tr!(l10n, "stats-heading");
        let mut row = RowJob::new();
        row.put_left(m, ui, 0.0, &heading, &m.sub, m.heading);
        let mut said = vec![heading.to_string()];
        for ((s, centre), w) in stats.iter().zip(&centres).zip(&m.stat_captions) {
            let caption = s.caption(l10n);
            row.put(
                m,
                centre - w / 2.0,
                &caption,
                *w,
                &m.sub,
                Self::caption_color(m, *s, m.heading),
            );
            said.push(caption.into_owned());
        }
        lines.push(Line::new(row, said.join(", ")));

        let span_edge = m.name_slot + m.small + m.span_w;
        let count_edge = span_edge + m.small + m.count_w;
        for g in groups.iter() {
            let color = self.figure_color(m, g);
            let name = g.group.name(l10n);
            let summary = Self::group_summary(l10n, g);
            let mut row = RowJob::new();
            row.put_left(m, ui, 0.0, &name, &m.main, Self::name_color(m, g));
            if g.group == Group::Session {
                row.reset_slot(m, m.session_w + m.small);
            }
            row.put_right(
                m,
                ui,
                span_edge,
                &g.span_text(),
                &m.sub,
                Self::meta_color(m, g),
            );
            let count = tr!(l10n, "stats-count", count = g.count);
            row.put_right(m, ui, count_edge, &count, &m.sub, Self::meta_color(m, g));
            let mut said = vec![format!("{}, {summary}", g.group.spoken(l10n))];
            for (s, edge) in stats.iter().zip(&edges) {
                let Some(f) = g.figure(*s) else { continue };
                row.put_right(m, ui, *edge, &f.number, &m.mono, color);
                if !f.unit.is_empty() {
                    row.put_left(m, ui, edge + m.digit, &f.unit, &m.mono, color);
                }
                said.push(format!(
                    "{} {}",
                    s.caption(l10n),
                    Self::spoken_figure(l10n, f)
                ));
            }
            lines.push(Line::new(row, said.join(", ")));
        }
        lines
    }

    /// A column per group under its name, span and count, a row per
    /// statistic.
    fn columns(&self, ui: &Ui, m: &Metrics) -> Vec<Line> {
        let Self {
            l10n,
            groups,
            stats,
            ..
        } = self;
        let mut lines = Vec::new();
        let (_, columns, _) = columns_layout(m, groups, stats);
        let edges: Vec<f32> = columns.iter().map(|c| c.number_edge).collect();
        // The heading in the corner, the names on the numbers' edges, Reset
        // after Session's; then the spans and counts: the span ends where
        // the numbers do, the count starts where the units do.
        let heading = tr!(l10n, "stats-heading");
        let mut names = RowJob::new();
        names.put_left(m, ui, 0.0, &heading, &m.sub, m.heading);
        let mut meta = RowJob::new();
        let mut said = Vec::new();
        for (g, column) in groups.iter().zip(&columns) {
            let edge = &column.number_edge;
            let name = g.group.name(l10n);
            let name_w = text_width(ui, &name, &m.sub);
            let whole = match g.group {
                Group::Session => name_w + m.small + m.reset_w,
                _ => name_w,
            };
            let name_at = column.centre - whole / 2.0;
            names.put(m, name_at, &name, name_w, &m.sub, Self::name_color(m, g));
            if g.group == Group::Session {
                names.reset_slot(m, name_at + name_w + m.small);
            }
            meta.put_right(m, ui, *edge, &g.span_text(), &m.sub, Self::meta_color(m, g));
            let count = tr!(l10n, "stats-count", count = g.count);
            meta.put_left(
                m,
                ui,
                edge + m.digit,
                &count,
                &m.sub,
                Self::meta_color(m, g),
            );
            let summary = Self::group_summary(l10n, g);
            said.push(format!("{}, {summary}", g.group.spoken(l10n)));
        }
        let named = format!("{heading}: {}", said.join("; "));
        lines.push(Line::new(names, named));
        lines.push(Line::new(meta, said.join("; ")));
        for s in stats.iter() {
            let caption = s.caption(l10n);
            let mut row = RowJob::new();
            row.put_left(
                m,
                ui,
                0.0,
                &caption,
                &m.main,
                Self::caption_color(m, *s, m.text),
            );
            let mut said = Vec::new();
            for (g, edge) in groups.iter().zip(&edges) {
                let Some(f) = g.figure(*s) else { continue };
                let color = self.figure_color(m, g);
                row.put_right(m, ui, *edge, &f.number, &m.mono, color);
                if !f.unit.is_empty() {
                    row.put_left(m, ui, edge + m.digit, &f.unit, &m.mono, color);
                }
                said.push(format!(
                    "{} {}",
                    g.group.spoken(l10n),
                    Self::spoken_figure(l10n, f)
                ));
            }
            let said = format!("{caption}: {}", said.join(", "));
            lines.push(Line::new(row, said));
        }
        lines
    }

    /// The groups one under another, each under its name, span and count.
    fn stacked(&self, ui: &Ui, width: f32) -> Vec<Line> {
        let Self {
            l10n,
            groups,
            stats,
            m,
            ..
        } = self;
        let mut lines = Vec::new();
        let heading = tr!(l10n, "stats-heading");
        let mut row = RowJob::new();
        row.put_left(m, ui, 0.0, &heading, &m.sub, m.heading);
        lines.push(Line::new(row, heading));
        // The caption column widens if Session's name, Reset and the span
        // ending on the numbers' edge would meet; a count wider than the units
        // would then run past a narrow panel, and the span and count go on a
        // line of their own instead, ending where the units do.
        let own_line = self.stacked_inline_width() > width;
        let caption_col = if own_line {
            m.caption_w.max(m.name_w)
        } else {
            self.stacked_inline_caption()
        };
        let number = m.number_w.max(m.span_w);
        let unit_col = m.unit_column(stats);
        let edge = caption_col + m.gap + number;
        for (i, g) in groups.iter().enumerate() {
            let first = lines.len();
            let color = self.figure_color(m, g);
            let name = g.group.name(l10n);
            let summary = Self::group_summary(l10n, g);
            let mut row = RowJob::new();
            row.put_left(m, ui, 0.0, &name, &m.main, Self::name_color(m, g));
            if g.group == Group::Session {
                row.reset_slot(m, m.session_w + m.small);
            }
            let count = tr!(l10n, "stats-count", count = g.count);
            let meta = Self::meta_color(m, g);
            let said = format!("{}, {summary}", g.group.spoken(l10n));
            if own_line {
                lines.push(Line::new(row, g.group.spoken(l10n)));
                let end = edge + m.digit + unit_col;
                let count_w = text_width(ui, &count, &m.sub);
                let mut row = RowJob::new();
                row.put_right(m, ui, end - count_w - m.small, &g.span_text(), &m.sub, meta);
                row.put_right(m, ui, end, &count, &m.sub, meta);
                lines.push(Line::new(row, summary));
            } else {
                row.put_right(m, ui, edge, &g.span_text(), &m.sub, meta);
                row.put_left(m, ui, edge + m.digit, &count, &m.sub, meta);
                lines.push(Line::new(row, said));
            }
            if i > 0 {
                lines[first].above = m.small * 0.5;
            }
            for s in stats.iter() {
                let Some(f) = g.figure(*s) else { continue };
                let caption = s.caption(l10n);
                let mut row = RowJob::new();
                row.put_left(
                    m,
                    ui,
                    0.0,
                    &caption,
                    &m.main,
                    Self::name_color_or(m, g, m.text),
                );
                row.put_right(m, ui, edge, &f.number, &m.mono, color);
                if !f.unit.is_empty() {
                    row.put_left(m, ui, edge + m.digit, &f.unit, &m.mono, color);
                }
                let said = format!(
                    "{} {caption}: {}",
                    g.group.spoken(l10n),
                    Self::spoken_figure(l10n, f)
                );
                lines.push(Line::new(row, said));
            }
        }
        lines
    }

    /// A wrapped line per group, each figure its caption and value:
    /// the name, then the span and count, dimmed, then the figures as one
    /// run. The lines break where the columns' widths say, not where the
    /// figures of the frame end, so a figure that grows never re-wraps one.
    fn lines(&self, ui: &Ui, width: f32) -> Vec<Line> {
        let Self {
            l10n,
            groups,
            stats,
            m,
            ..
        } = self;
        let mut lines = Vec::new();
        let sep = SEPARATOR;
        let sep_w = text_width(ui, sep, &m.mono);
        let (meta_w, figure_ws) = (self.meta_w, &self.figure_ws);
        let lead = m.name_slot + m.small;
        for g in groups.iter() {
            let color = self.figure_color(m, g);
            let name = g.group.name(l10n);
            let summary = Self::group_summary(l10n, g);
            let count = tr!(l10n, "stats-count", count = g.count);
            let meta = format!("{}{sep}{count}", g.span_text());
            // Line breaks from template widths: the span and count first,
            // then each figure.
            let first_room = width - lead;
            let items: Vec<(Option<Stat>, f32)> = std::iter::once((None, meta_w))
                .chain(
                    stats
                        .iter()
                        .zip(figure_ws)
                        .filter(|(s, _)| g.figure(**s).is_some())
                        .map(|(s, w)| (Some(*s), *w)),
                )
                .collect();
            let room = width - m.indent;
            // A column too narrow for the span and count after the name
            // gives the name a line of its own: the two would run out of
            // the column's edge.
            let broken = if meta_w > first_room {
                let mut lines = break_lines(&items, room, room, sep_w);
                lines.insert(0, Vec::new());
                lines
            } else {
                break_lines(&items, first_room, room, sep_w)
            };
            for (i, line) in broken.iter().enumerate() {
                let mut row = RowJob::new();
                let mut said = Vec::new();
                let mut x = m.indent;
                if i == 0 {
                    row.put_left(m, ui, 0.0, &name, &m.main, Self::name_color(m, g));
                    if g.group == Group::Session {
                        row.reset_slot(m, m.session_w + m.small);
                    }
                    said.push(format!("{}, {summary}", g.group.spoken(l10n)));
                    x = lead;
                }
                let figures: Vec<String> = line
                    .iter()
                    .filter_map(|s| {
                        let s = (*s)?;
                        let f = g.figure(s)?;
                        let caption = s.caption(l10n);
                        said.push(format!("{caption} {}", Self::spoken_figure(l10n, f)));
                        Some(format!("{caption} {}", f.text()))
                    })
                    .collect();
                // The span and count, dimmed, then the figures as one run:
                // the colour changes once, where the run starts.
                if line.first() == Some(&None) {
                    let text = if figures.is_empty() {
                        meta.clone()
                    } else {
                        format!("{meta}{}", sep.trim_end())
                    };
                    row.put_left(m, ui, x, &text, &m.mono, Self::meta_color(m, g));
                    x = row.x + m.space_in(&m.mono);
                }
                if !figures.is_empty() {
                    row.put_left(m, ui, x, &figures.join(sep), &m.mono, color);
                }
                lines.push(Line::new(row, said.join(", ")));
            }
        }
        lines
    }
}

/// The table, in the first of `shapes` its width has room for.
struct Table {
    of: Rc<Figures>,
    shapes: &'static [Shape],
    size: Len,
}

impl Table {
    fn shape(&self, sheet: &Sheet, width: f32) -> Shape {
        let whole = |shape: &&Shape| sheet.least(**shape) <= width;
        let last = self.shapes[self.shapes.len() - 1];
        self.shapes
            .iter()
            .copied()
            .find(|s| whole(&s))
            .unwrap_or(last)
    }
    fn height(&self, ui: &Ui, text: f32, width: f32) -> f32 {
        let sheet = self.of.sheet(ui, text);
        let lines = sheet.drawn(ui, self.shape(&sheet, width), width);
        let gaps = ui.spacing().item_spacing.y * lines.len().saturating_sub(1) as f32;
        let heights = lines.iter().map(|line| line.height(ui, &sheet.m));
        heights.sum::<f32>() + gaps
    }
}

impl Draw for Table {
    fn id(&self) -> Option<Id> {
        Some(id("statistics"))
    }
    fn measure(&self, ui: &Ui) -> Measure {
        if self.size.em > 0.0 {
            // As wide as its narrowest shape: with the size of its text open,
            // which shape it has goes by the place it gets.
            let at = TEXT * 2.0;
            let sheet = self.of.sheet(ui, at);
            let least = self.shapes.iter().map(|s| sheet.least(*s));
            return Measure {
                text: self.size,
                width: least.fold(f32::INFINITY, f32::min) / at,
                folds: true,
                ..Measure::fixed(1.0, 0.0)
            };
        }
        let text = self.size.least;
        let sheet = self.of.sheet(ui, text);
        let least = sheet.least(self.shapes[0]);
        match self.shapes {
            [Shape::Transposed | Shape::Columns] => {
                Measure::fixed(least, self.height(ui, text, least))
            }
            // How many lines the others take depends on their width.
            _ => Measure {
                least: Some(least),
                folds: true,
                ..Measure::fixed(least.max(sheet.stacked_inline_width()), 0.0)
            },
        }
    }
    fn folded(&self, ui: &Ui, text: f32, width: f32) -> f32 {
        let text = if self.size.em > 0.0 {
            text
        } else {
            self.size.least
        };
        self.height(ui, text, width)
    }
    fn draw(&self, app: &mut App, at: Slot<'_>) {
        let sheet = self.of.sheet(at.ui, self.size.at(at.scale));
        let shape = self.shape(&sheet, at.rect.width());
        let width = match shape {
            Shape::Transposed | Shape::Columns => at.rect.width(),
            // With the ui's pixel to spare, so that no line breaks sooner than
            // it was measured to.
            Shape::Stacked | Shape::Lines => at.ui.available_width(),
        };
        for line in sheet.drawn(at.ui, shape, width) {
            line.draw(app, at.ui, &sheet.m);
        }
    }
}

/// The panel's table and what is said under it.
pub(super) struct StatsSection {
    figures: Rc<Figures>,
    gaps: Option<Text>,
    counts: Option<Text>,
    size: Len,
    spacing: f32,
}

impl StatsSection {
    fn table(&self, shapes: &'static [Shape]) -> Node {
        let (of, size) = (self.figures.clone(), self.size);
        piece(Table { of, shapes, size })
    }
    /// `table` with the lines under it.
    fn under(&self, table: Node) -> Node {
        let mut parts = vec![table.into()];
        parts.extend(self.gaps.clone().map(Into::into));
        parts.extend(self.counts.clone().map(Into::into));
        column(parts).gap(pt(self.spacing))
    }
    /// Under the big meter, a line over it.
    pub(super) fn under_reading(&self) -> Node {
        let table = self.under(self.table(UNDER_BIG_METER));
        column(vec![line_across().into(), table.into()]).gap(pt(self.spacing))
    }
}

impl App {
    /// The Statistics section of a column, its shape one of the panels' forms.
    pub(super) fn stats_panel(&mut self, ui: &Ui) -> Node {
        let section = self.stats_section(ui, pt(TEXT));
        let shape = |shape: &'static Shape| {
            let shapes = std::slice::from_ref(shape);
            form(shape.name(), section.table(shapes))
        };
        let shapes = IN_COLUMN.iter().map(shape).collect();
        section.under(choice("statistics", shapes).rank(Rank::Statistics))
    }

    /// The section under the big meter, its shape going by the width.
    pub(super) fn stats_under_reading(&mut self, ui: &Ui) -> StatsSection {
        self.stats_section(ui, UNDER_READING)
    }

    fn stats_section(&mut self, ui: &Ui, size: Len) -> StatsSection {
        let figures = self.stats_figures(ui);
        let integral = figures.groups[0].integral.is_some();
        StatsSection {
            gaps: self.integral_gaps(ui, size).filter(|_| integral),
            counts: self.alarm_counts(size),
            figures: Rc::new(figures),
            size,
            spacing: ui.spacing().item_spacing.y,
        }
    }

    fn stats_figures(&mut self, ui: &Ui) -> Figures {
        let groups = self.stats_groups();
        let since = self.capture.session.started_at();
        self.stats_widths.update(since, &groups);
        let shown = |s: &Stat| groups.iter().any(|g| g.figure(*s).is_some());
        let stats: Vec<Stat> = Stat::ALL.into_iter().filter(shown).collect();
        let tc = self.settings.theme_colors(ui.visuals().dark_mode);
        Figures {
            l10n: self.l10n.clone(),
            groups: groups.into(),
            stats: stats.into(),
            widths: self.stats_widths.clone(),
            heading: tc.heading(),
            cursor: tc.graph_cursor_delta(),
            sheets: RefCell::default(),
        }
    }

    /// The groups the table draws: the session's, the visible window's
    /// while the graph is shown, and the cursors' while their tool is on
    /// there too, in that order, so a group that appears moves none before
    /// it.
    fn stats_groups(&mut self) -> Vec<FormattedStatsGroup> {
        // The unit the figures are read in, not the latest reading's: a word
        // the meter shows instead of a reading, or an overload in another
        // decade ("OL MΩ" between kΩ readings), leaves the series alone, so
        // the figures still belong to the readings before it.
        // Blank without a reading: `clear_session` drops `last_measurement`
        // but `SeriesStats::reset` keeps its series, and the integral's row
        // should vanish with the reading it describes.
        let session = &self.capture.session;
        let unit = match self.last_measurement {
            Some(_) => session.unit().unwrap_or(""),
            None => "",
        };
        let integral = self
            .last_measurement
            .as_ref()
            .and_then(|_| session.integral_display());
        let shown = session.shown();
        let mut groups = vec![FormattedStatsGroup::new(
            Group::Session,
            &session.stats(),
            unit,
            FigureStyle::AsShown(shown),
            integral,
            session.span_secs(),
        )];
        // The visible group reports what the graph draws, which is not the
        // main reading's unit when a sub-value is plotted; there whenever the
        // graph is, so panning over an empty stretch leaves the table as it is.
        if self.settings.shows(Panel::Graph) && self.big_meter_mode == super::BigMeterMode::Off {
            let (visible_stats, visible_raw) = self.graph.visible_figures();
            let visible_unit = self.graph.plotted_unit();
            let visible_integral =
                visible_raw.and_then(|raw| stats::integral_display(raw, visible_unit));
            let style = plotted_style(&self.graph, shown);
            groups.push(FormattedStatsGroup::new(
                Group::Visible,
                &visible_stats,
                visible_unit,
                style,
                visible_integral,
                self.graph.visible_data_span_secs(),
            ));
            groups.extend(cursor_group(&mut self.graph, shown));
        }
        groups
    }

    /// Hand the graph its cursor readout for this frame: ΔT and Δ while
    /// Statistics shows the rest in the cursors' group, every figure while
    /// it is hidden, written as that group writes them.
    pub(super) fn update_cursor_readout(&mut self) {
        let group = cursor_group(&mut self.graph, self.capture.session.shown());
        let full = !self.settings.shows(Panel::Statistics);
        self.graph.cursor_readout = group
            .map(|g| cursor_readout(&self.l10n, &g, full))
            .unwrap_or_default();
    }

    /// `Alarms: 2 high, 0 low` while the **Alarm** row has limits set, a
    /// count for each limit there is. Reset and Clear zero it.
    fn alarm_counts(&self, size: Len) -> Option<Text> {
        let alarm = self.alarm.as_ref()?;
        let limits = alarm.limits();
        let which = match (limits.high, limits.low) {
            (Some(_), Some(_)) => "both",
            (Some(_), None) => "high",
            (None, Some(_)) => "low",
            // An alarm always has a limit.
            (None, None) => return None,
        };
        let counts = tr!(
            self.l10n,
            "stats-alarm-counts",
            limits = which,
            high = alarm.high_count,
            low = alarm.low_count
        );
        let hover = tr!(self.l10n, "stats-alarm-counts.hover");
        let counts = text(counts, size).hover(hover);
        Some(counts.folds())
    }

    /// A warning that intervals too long to integrate were skipped.
    fn integral_gaps(&self, ui: &Ui, size: Len) -> Option<Text> {
        let integrator = &self.capture.session.integrator;
        let count = integrator.skipped_intervals;
        if count == 0 {
            return None;
        }
        let limit = integrator.max_dt_secs().to_string();
        let tc = self.settings.theme_colors(ui.visuals().dark_mode);
        let warning = tr!(self.l10n, "stats-gaps", count = count, limit = &limit);
        let hover = tr!(self.l10n, "stats-gaps.hover", limit = &limit);
        let warning = text(warning, em(size.em * 11.0 / TEXT, 11.0)).hover(hover);
        Some(warning.color(tc.status_warning()).folds())
    }

    /// Start the session's statistics over, and the alarm's counts with them.
    fn reset_session(&mut self) {
        self.capture.session.reset();
        if let Some(alarm) = &mut self.alarm {
            alarm.clear_counts();
        }
    }
}

/// Split `items` (each `None` for the span and count, or a statistic, with
/// its template width) into lines: the first `first_room` wide, the others
/// `room`, `sep` between two items on a line. An item wider than its line
/// takes one of its own.
fn break_lines(
    items: &[(Option<Stat>, f32)],
    first_room: f32,
    room: f32,
    sep: f32,
) -> Vec<Vec<Option<Stat>>> {
    let mut lines: Vec<Vec<Option<Stat>>> = Vec::new();
    let mut line = Vec::new();
    let mut used = 0.0;
    for (item, w) in items {
        let limit = if lines.is_empty() { first_room } else { room };
        let add = if line.is_empty() { *w } else { sep + w };
        if !line.is_empty() && used + add > limit {
            lines.push(std::mem::take(&mut line));
            used = *w;
        } else {
            used += add;
        }
        line.push(*item);
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_support::{headless_frame, test_app};
    use dmm_lib::flags::StatusFlags;
    use dmm_lib::measurement::{MeasuredValue, Measurement};
    use std::time::{Duration, Instant};

    /// The app after `values` volts, 100 ms apart, as the meter showed them
    /// to four decimals: in the session and on the graph alike.
    fn app_with(values: &[f64]) -> App {
        let mut app = test_app();
        push(&mut app, values);
        app
    }

    fn push(app: &mut App, values: &[f64]) {
        push_in(app, values, "DC V", "V");
    }

    /// As [`push`], in `mode` and `unit`.
    fn push_in(app: &mut App, values: &[f64], mode: &'static str, unit: &'static str) {
        let t0 = app
            .last_measurement
            .as_ref()
            .map_or_else(Instant::now, |m| m.timestamp + Duration::from_millis(100));
        for (i, v) in values.iter().enumerate() {
            let mut m =
                Measurement::test_fixture(MeasuredValue::Normal(*v), unit, StatusFlags::default());
            m.mode = mode.into();
            let shown = format!("{v:.4}");
            m.display_raw = Some(shown.clone());
            m.timestamp = t0 + Duration::from_millis(100 * i as u64);
            app.capture.session.push(&m);
            app.graph.push(*v, m.timestamp, mode, unit, Some(&shown));
            app.last_measurement = Some(m);
        }
    }

    /// A line drawn: its text, where it sits, and each glyph's x.
    #[derive(Debug)]
    struct Drawn {
        text: String,
        rect: egui::Rect,
        /// Each glyph's left x and its advance.
        glyphs: Vec<(f32, f32)>,
    }

    impl Drawn {
        /// The x where the first occurrence of `needle` starts and ends.
        fn span_of(&self, needle: &str) -> (f32, f32) {
            let start = self.text.find(needle).expect(needle);
            let first = self.text[..start].chars().count();
            let n = needle.chars().count();
            let left = self.glyphs[first].0;
            let (x, advance) = self.glyphs[first + n - 1];
            (left, x + advance)
        }
    }

    /// The height the column has for the table: all it takes, or so little
    /// that it takes the shape that needs the least.
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Room {
        Plenty,
        Short,
    }

    /// Draw the section in the width `ui` has, and say in which shape.
    fn show_in(app: &mut App, ui: &mut Ui, room: Room) -> Option<Shape> {
        let node = app.stats_panel(ui);
        let mut area = ui.available_rect_before_wrap();
        area.max.y = match room {
            Room::Plenty => f32::INFINITY,
            Room::Short => area.min.y + 1.0,
        };
        let id = ui.scope_id().with("layouts");
        let mut kept = ui.data(|d| d.get_temp(id)).unwrap_or_default();
        let name = crate::layout::show(app, ui, area, &node, &mut kept).form("statistics");
        ui.data_mut(|d| d.insert_temp::<crate::layout::Kept>(id, kept));
        let mut shapes = IN_COLUMN.iter().copied();
        shapes.find(|s| name == Some(s.name()))
    }

    /// Draw the section in a `width` wide column, `frames` times; the shape
    /// and the lines of the last frame.
    fn draw(app: &mut App, room: Room, width: f32, frames: usize) -> (Shape, Vec<Drawn>) {
        let ctx = crate::app::styled_context();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 1200.0));
        let mut shape = None;
        let mut out = None;
        for _ in 0..frames {
            out = Some(headless_frame(&ctx, Some(screen), None, vec![], |ui| {
                let rect =
                    egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(width, 1200.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                    shape = show_in(app, ui, room);
                });
            }));
        }
        let out = out.expect("a frame");
        let mut drawn: Vec<Drawn> = crate::app::test_support::drawn_texts(&out)
            .into_iter()
            .map(|t| {
                let mut glyphs = Vec::new();
                for row in &t.galley.rows {
                    for g in &row.glyphs {
                        glyphs.push((t.pos.x + row.pos.x + g.pos.x, g.advance_width));
                    }
                }
                Drawn {
                    text: t.galley.text().to_string(),
                    rect: t.visual_bounding_rect(),
                    glyphs,
                }
            })
            .collect();
        // Galleys on one line are one line, as a selection copies them:
        // Session's is split around Reset.
        // Reset's icon is a button, not the line's text.
        drawn.retain(|d| d.text != RESET_ICON);
        drawn.sort_by(|a, b| a.rect.top().total_cmp(&b.rect.top()));
        let mut clusters: Vec<Vec<Drawn>> = Vec::new();
        for d in drawn {
            match clusters.last_mut() {
                Some(c) if (c[0].rect.top() - d.rect.top()).abs() < 3.0 => c.push(d),
                _ => clusters.push(vec![d]),
            }
        }
        let lines = clusters
            .into_iter()
            .map(|mut c| {
                c.sort_by(|a, b| a.rect.left().total_cmp(&b.rect.left()));
                let mut parts = c.into_iter();
                let mut line = parts.next().expect("a galley");
                for d in parts {
                    line.text.push(' ');
                    line.glyphs.push((line.rect.right(), 0.0));
                    line.text.push_str(&d.text);
                    line.glyphs.extend(d.glyphs);
                    line.rect = line.rect.union(d.rect);
                }
                line
            })
            .collect();
        (shape.expect("drawn"), lines)
    }

    fn line<'a>(drawn: &'a [Drawn], starts: &str) -> &'a Drawn {
        drawn
            .iter()
            .find(|d| d.text.starts_with(starts))
            .unwrap_or_else(|| panic!("no line starts {starts:?} in {drawn:#?}"))
    }

    /// A sine between 2 and 8 V, as the mock's DC V draws.
    fn sine(n: usize) -> Vec<f64> {
        (0..n).map(|i| 5.0 + 3.0 * (i as f64 / 9.0).sin()).collect()
    }

    /// Each place takes the shape its width allows, and nothing is drawn
    /// past the column's edge in any of them, in English or in French.
    #[test]
    fn the_table_takes_the_shape_its_width_allows() {
        for (place, width, want) in [
            (Room::Short, 766.0, Shape::Transposed),
            (Room::Short, 520.0, Shape::Lines),
            // Lines fold there past the table's height.
            (Room::Short, 300.0, Shape::Columns),
            (Room::Plenty, 1000.0, Shape::Transposed),
            (Room::Plenty, 224.0, Shape::Columns),
            (Room::Plenty, 164.0, Shape::Stacked),
        ] {
            for language in ["en-US", "fr"] {
                let mut app = app_with(&sine(60));
                app.l10n = std::sync::Arc::new(crate::l10n::startup(language));
                let (shape, drawn) = draw(&mut app, place, width, 2);
                if language == "en-US" {
                    assert_eq!(shape, want, "{place:?} at {width}");
                }
                for d in &drawn {
                    assert!(
                        d.rect.right() <= width + 0.5,
                        "{language} {place:?} at {width}: {:?} ends at {}",
                        d.text,
                        d.rect.right()
                    );
                }
            }
        }
    }

    /// Each integral is in its own group's row: the screenshot that started
    /// this had the session's after the visible window's line.
    #[test]
    fn each_integral_is_drawn_with_its_group() {
        let mut app = app_with(&sine(60));
        let (_, drawn) = draw(&mut app, Room::Short, 766.0, 2);
        let session = line(&drawn, "Session");
        let visible = line(&drawn, "Visible");
        assert!(session.text.contains("V\u{b7}s"), "{}", session.text);
        assert!(visible.text.contains("V\u{b7}s"), "{}", visible.text);
        assert!(session.rect.bottom() <= visible.rect.top() + 1.0);
    }

    /// In columns, a row copies as its caption and its figures, a space
    /// apart; each group's numbers end on one edge and its units start on
    /// another, the span ending on the numbers' and the count starting on
    /// the units'.
    #[test]
    fn the_columns_line_up() {
        let mut app = app_with(&[1.0, 12.5, 3.25]);
        let (shape, drawn) = draw(&mut app, Room::Plenty, 240.0, 2);
        assert_eq!(shape, Shape::Columns);
        let min = line(&drawn, "Min");
        assert_eq!(min.text, "Min 1.0000 V 1.0000 V");
        let edge = |d: &Drawn, needle: &str| d.span_of(needle);
        let max = line(&drawn, "Max");
        let (_, min_end) = edge(min, "1.0000");
        let (_, max_end) = edge(max, "12.5000");
        assert!((min_end - max_end).abs() < 0.5, "{min_end} vs {max_end}");
        let (v_min, _) = edge(min, "V");
        let (v_max, _) = edge(max, "V");
        assert!((v_min - v_max).abs() < 0.5, "{v_min} vs {v_max}");
        let meta = drawn
            .iter()
            .find(|d| d.text.contains('#'))
            .expect("the spans and counts");
        let (_, span_end) = edge(meta, " s");
        // Within a pixel: the span and count are in the proportional font,
        // whose glyphs' advances need not add up to the width it measures.
        assert!((span_end - min_end).abs() < 1.0, "{span_end} vs {min_end}");
        let (count_start, _) = edge(meta, "#3");
        assert!(
            (count_start - v_min).abs() < 1.0,
            "{count_start} vs {v_min}"
        );
    }

    /// In a column at its least width the strip keeps inside it: the
    /// span and count go under the group's name where they do not fit
    /// after it.
    #[test]
    fn the_strip_holds_inside_a_narrow_column() {
        for width in [150.0, 180.0, 230.0] {
            // Five minutes of it: a count of four digits.
            let mut app = app_with(&sine(3000));
            let (_, drawn) = draw(&mut app, Room::Short, width, 2);
            for d in &drawn {
                assert!(
                    d.rect.right() <= width + 0.5,
                    "at {width}: {:?} ends at {}",
                    d.text,
                    d.rect.right()
                );
            }
        }
    }

    /// Figures that tick wider and back never change the shape, move a
    /// column or re-wrap a line, at a width either side of where the shape
    /// changes.
    #[test]
    fn ticking_figures_move_nothing() {
        for (place, width) in [
            (Room::Plenty, 224.0),
            (Room::Short, 520.0),
            (Room::Short, 300.0),
        ] {
            let mut app = app_with(&sine(40));
            let (first, before) = draw(&mut app, place, width, 2);
            let layout = |d: &[Drawn]| -> Vec<(f32, f32)> {
                d.iter().map(|d| (d.rect.top(), d.rect.left())).collect()
            };
            for v in [9.99, 10.0, -9.99, 0.001] {
                push(&mut app, &[v]);
                let (shape, after) = draw(&mut app, place, width, 1);
                assert_eq!(shape, first, "{place:?} at {width} after {v}");
                assert_eq!(layout(&after).len(), layout(&before).len(), "{v}");
                for (a, b) in layout(&after).iter().zip(layout(&before)) {
                    assert!((a.0 - b.0).abs() < 0.5, "{place:?} {v}: a line moved");
                }
            }
        }
    }

    /// The room a wide panel leaves is spread between the columns, up to a
    /// limit; a narrow one keeps them tight.
    #[test]
    fn a_wide_panel_spreads_the_columns() {
        let pitch = |width| {
            let mut app = app_with(&[1.0, 12.5, 3.25]);
            let (shape, drawn) = draw(&mut app, Room::Plenty, width, 2);
            assert_eq!(shape, Shape::Columns, "at {width}");
            let min = line(&drawn, "Min");
            let numbers: Vec<f32> = min
                .text
                .match_indices("1.0000")
                .map(|(i, _)| {
                    let first = min.text[..i].chars().count();
                    min.glyphs[first].0
                })
                .collect();
            numbers[1] - numbers[0]
        };
        let (tight, wide) = (pitch(224.0), pitch(384.0));
        // Room to spare at 384: the gap goes to its most, never past it.
        let grown = wide - tight;
        assert!(grown > 10.0, "{tight} then {wide}");
        assert!(grown <= MAX_GAP - MIN_GAP + 0.5, "{tight} then {wide}");
    }

    /// The gap only grows as the panel widens: the room between the
    /// columns once spread past where Reset holds Visible's name off, then
    /// fell back to the least gap.
    #[test]
    fn the_spread_only_grows_with_the_room() {
        let app = test_app();
        let ctx = crate::app::styled_context();
        headless_frame(&ctx, None, None, vec![], |ui| {
            let f = |n: &str, u: &str| Figure {
                number: n.into(),
                unit: u.into(),
            };
            let group = |group| FormattedStatsGroup {
                group,
                min: f("0.00", "mA"),
                max: f("108.51", "mA"),
                avg: f("20.95", "mA"),
                sd: f("35.53", "mA"),
                integral: Some(f("187.24", "\u{b5}Ah")),
                delta: None,
                count: 325,
                span: Some(32.0),
            };
            let groups = [group(Group::Session), group(Group::Visible)];
            let figures = Figures {
                l10n: app.l10n.clone(),
                groups: groups.to_vec().into(),
                stats: Stat::ALL.into(),
                widths: StatsWidths::default(),
                heading: Color32::WHITE,
                cursor: Color32::WHITE,
                sheets: RefCell::default(),
            };
            let m = figures.metrics(ui, 1.0);
            let mut last = 0.0;
            for width in 200..=400 {
                let gap = spread(&m, &groups, &Stat::ALL, Shape::Columns, width as f32).gap;
                assert!(gap >= last, "{last} then {gap} at {width}");
                last = gap;
            }
            assert_eq!(last, MAX_GAP);
        });
    }

    /// A transposed table's captions are centred over their numbers and
    /// units, so a caption wider than them (a translation) has room either
    /// side.
    #[test]
    fn captions_are_centred_over_their_figures() {
        let mut app = app_with(&sine(40));
        let (_, drawn) = draw(&mut app, Room::Short, 766.0, 2);
        let captions = line(&drawn, "Statistics");
        let session = line(&drawn, "Session");
        let (min_l, min_r) = captions.span_of("Min");
        let figure = app.capture.session.stats().min.expect("a minimum");
        let figure = format!("{figure:.4} V");
        let (fig_l, fig_r) = session.span_of(&figure);
        let (a, b) = ((min_l + min_r) / 2.0, (fig_l + fig_r) / 2.0);
        assert!((a - b).abs() < 1.5, "Min at {a}, its figure at {b}");
    }

    /// The wrapped lines open with the group's name, span and count, then
    /// the figures, each its caption and value.
    #[test]
    fn a_narrow_strip_writes_each_group_as_a_line() {
        let mut app = app_with(&sine(40));
        let (shape, drawn) = draw(&mut app, Room::Short, 520.0, 2);
        assert_eq!(shape, Shape::Lines);
        let session = line(&drawn, "Session");
        assert!(
            session.text.contains(" s \u{b7} #40 \u{b7} Min "),
            "{}",
            session.text
        );
    }

    /// The session's span and count lead its row in a transposed table.
    #[test]
    fn a_transposed_row_opens_with_its_span_and_count() {
        let mut app = app_with(&sine(40));
        let (_, drawn) = draw(&mut app, Room::Short, 766.0, 2);
        let session = line(&drawn, "Session");
        assert!(
            session.text.starts_with("Session 3 s #40 "),
            "{}",
            session.text
        );
    }

    /// The columns' widths grow with the figures and start over with them.
    #[test]
    fn the_widths_start_over_with_the_figures() {
        let mut widths = StatsWidths::default();
        let group = |count, number: &str| FormattedStatsGroup {
            group: Group::Session,
            min: Figure {
                number: number.into(),
                unit: "V".into(),
            },
            max: Figure::absent(),
            avg: Figure::absent(),
            sd: Figure::absent(),
            integral: None,
            delta: None,
            count,
            span: None,
        };
        let (first, second) = (Instant::now(), Instant::now() + Duration::from_secs(5));
        widths.update(Some(first), &[group(5, "1234.56789")]);
        assert_eq!(widths.number(), 10);
        widths.update(Some(first), &[group(6, "1.0")]);
        assert_eq!(widths.number(), 10, "a narrower figure moves nothing");
        // Started again, whether the panel saw the count drop or not.
        widths.update(Some(second), &[group(900, "1.0")]);
        assert_eq!(widths.number(), MIN_NUMBER_CHARS, "a reset starts over");
        // Figures of a group no longer drawn leave with it.
        let visible = FormattedStatsGroup {
            group: Group::Visible,
            ..group(900, "1234.56789")
        };
        widths.update(Some(second), &[group(900, "1.0"), visible]);
        assert_eq!(widths.number(), 10);
        widths.update(Some(second), &[group(900, "1.0")]);
        assert_eq!(widths.number(), MIN_NUMBER_CHARS, "the graph hidden");
    }

    /// A count running past its unit slot moves the next column clear, so
    /// that column's span still ends on its numbers' edge rather than being
    /// pushed off it. Ohms, with no integral, keep the unit column narrow; a
    /// window over the whole session and cursors far apart give the visible
    /// and cursors' groups long spans, and the cursors' column follows the
    /// visible one with no Reset between them to hold it off.
    #[test]
    fn a_long_count_keeps_clear_of_the_next_column() {
        let mut app = test_app();
        app.graph.time_window_secs = 3600.0;
        push_in(&mut app, &sine(20_000), "\u{3a9}", "\u{3a9}");
        app.graph.cursors.place_both(10.0, 1990.0);
        // The narrowest the columns take, where nothing is spread.
        let width = (150..400)
            .map(|w| w as f32)
            .find(|w| draw(&mut app, Room::Plenty, *w, 2).0 == Shape::Columns)
            .expect("columns at some width");
        let (_, drawn) = draw(&mut app, Room::Plenty, width, 2);
        let meta = drawn
            .iter()
            .find(|d| d.text.contains("#20000"))
            .expect("the spans and counts");
        let max = line(&drawn, "Max");
        // The cursors' span, the third: "33m 19s #20000 33m 19s #20000 33m 00s #19801".
        let parts: Vec<&str> = meta.text.split(" #").collect();
        let span = parts[2]
            .split_once(' ')
            .map(|(_, span)| span)
            .expect("three spans");
        let (_, span_end) = meta.span_of(span);
        let number = max.text.rsplit(' ').nth(1).expect("a last figure");
        let start = max.text.rfind(number).expect("its number");
        let first = max.text[..start].chars().count();
        let (x, advance) = max.glyphs[first + number.chars().count() - 1];
        let number_end = x + advance;
        assert!(
            (span_end - number_end).abs() < 1.0,
            "{span:?} ends at {span_end}, its numbers at {number_end}: {:?}",
            meta.text
        );
    }

    /// At the narrowest panel, with wide figures and a six-digit count, the
    /// stacked shape gives each span and count a line of their own rather
    /// than running past the panel's edge.
    #[test]
    fn the_stacked_shape_stays_inside_a_narrow_panel() {
        let mut app = test_app();
        app.l10n = std::sync::Arc::new(crate::l10n::startup("fr"));
        let values: Vec<f64> = (0..120_000)
            .map(|i| 399.0 * (f64::from(i) / 9.0).sin())
            .collect();
        push_in(&mut app, &values, "DC mV", "mV");
        let (shape, drawn) = draw(&mut app, Room::Plenty, 164.0, 2);
        assert_eq!(shape, Shape::Stacked);
        assert!(drawn.iter().any(|d| d.text.contains("#120000")));
        for d in &drawn {
            assert!(
                d.rect.right() <= 164.5,
                "{:?} ends at {}",
                d.text,
                d.rect.right()
            );
        }
    }

    /// Spans as the graph's time axis writes them, whole seconds.
    #[test]
    fn spans_read_like_the_time_axis() {
        assert_eq!(span_text(None), crate::NO_DATA);
        assert_eq!(span_text(Some(2.37)), "2 s");
        assert_eq!(span_text(Some(59.9)), "59 s");
        assert_eq!(span_text(Some(109.0)), "1m 49s");
        assert_eq!(span_text(Some(7500.0)), "2h 05m");
    }

    /// NCV levels in view: Min and Max as the whole numbers they are, the
    /// average to one decimal, and no integral for a level.
    #[test]
    fn visible_levels_read_as_whole_numbers() {
        let mut levels = RunningStats::new();
        for l in [0.0, 2.0, 3.0] {
            levels.push(l);
        }
        let vis =
            FormattedStatsGroup::new(Group::Visible, &levels, "", FigureStyle::Level, None, None);
        let figures = [&vis.min, &vis.max, &vis.avg, &vis.sd].map(|f| f.number.clone());
        assert_eq!(figures, ["0", "3", "1.7", "1.5"]);
        // A level has no unit, so the panel finds no integral to show.
        assert_eq!(stats::integral_display(6.0, ""), None);
    }

    /// A session carried from MΩ down to Ω writes each figure in a range
    /// the meter showed, to that range's decimals, and the integral to five
    /// significant digits, as the CLI summary writes them.
    #[test]
    fn session_figures_keep_the_meters_ranges() {
        let mut session = dmm_lib::stats::SeriesStats::new(false);
        for (display, value, unit) in [
            (" 1.2341", 1.2341, "M\u{3a9}"),
            (" 0.2201", 0.2201, "k\u{3a9}"),
            ("219.82", 219.82, "\u{3a9}"),
        ] {
            let mut m = Measurement::test_fixture(
                MeasuredValue::Normal(value),
                unit,
                StatusFlags::default(),
            );
            m.display_raw = Some(display.to_string());
            session.push(&m);
        }
        let as_shown = FigureStyle::AsShown(session.shown());
        let whole = FormattedStatsGroup::new(
            Group::Session,
            &session.stats(),
            "\u{3a9}",
            as_shown,
            Some((0.000_012_34, "mAh")),
            None,
        );
        let text = |f: &Figure| f.text();
        assert_eq!(text(&whole.min), "219.82 \u{3a9}");
        assert_eq!(text(&whole.max), "1.2341 M\u{3a9}");
        assert_eq!(text(&whole.avg), "411.5133 k\u{3a9}");
        assert_eq!(text(&whole.sd), "712.3810 k\u{3a9}");
        assert_eq!(
            whole.integral.as_ref().map(text).as_deref(),
            Some("12.340 nAh")
        );

        // A plotted sub-value in the same base unit isn't what the meter
        // showed in those ranges: five significant digits in its own prefix.
        let sub_value = FormattedStatsGroup::new(
            Group::Visible,
            &session.stats(),
            "\u{3a9}",
            FigureStyle::Significant,
            None,
            None,
        );
        assert_eq!(text(&sub_value.avg), "411.51 k\u{3a9}");
    }

    /// Lines break where the template widths say: an item too wide for any
    /// line takes one of its own, the first line is shorter by Reset.
    #[test]
    fn lines_break_on_template_widths() {
        let items = [
            (None, 50.0),
            (Some(Stat::Min), 40.0),
            (Some(Stat::Max), 40.0),
            (Some(Stat::Mean), 200.0),
        ];
        let lines = break_lines(&items, 100.0, 120.0, 5.0);
        assert_eq!(
            lines,
            vec![
                vec![None, Some(Stat::Min)],
                vec![Some(Stat::Max)],
                vec![Some(Stat::Mean)],
            ]
        );
    }

    /// Reset, beside Session's name in every shape, says what it does on
    /// hover, and a click starts the session's figures over.
    #[test]
    fn reset_explains_itself_and_resets() {
        for (place, width) in [
            (Room::Plenty, 224.0),
            (Room::Plenty, 164.0),
            (Room::Short, 766.0),
            (Room::Short, 520.0),
        ] {
            let mut app = app_with(&sine(40));
            let ctx = crate::app::styled_context();
            ctx.enable_accesskit();
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 1200.0));
            let frame = |app: &mut App, time: f64, events: Vec<egui::Event>| {
                headless_frame(&ctx, Some(screen), Some(time), events, |ui| {
                    let rect =
                        egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 1200.0));
                    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                        show_in(app, ui, place);
                    });
                })
            };
            let out = frame(&mut app, 0.0, vec![]);
            let (nodes, _) = crate::app::test_support::a11y(&out);
            let reset = crate::app::test_support::node_rect(&nodes, |n| n.label() == Some("Reset"))
                .unwrap_or_else(|| panic!("{place:?} at {width}: no Reset"));
            assert!(
                reset.right() <= width,
                "{place:?} at {width}: Reset at {reset:?}"
            );
            let mut tip = false;
            for t in 1..6 {
                let events = if t == 1 {
                    vec![egui::Event::PointerMoved(reset.center())]
                } else {
                    vec![]
                };
                let out = frame(&mut app, f64::from(t), events);
                tip |= crate::app::test_support::drawn_texts(&out)
                    .iter()
                    .any(|t| t.galley.text().starts_with("Reset Min / Max"));
            }
            assert!(tip, "{place:?} at {width}: no hover text on Reset");
            assert!(app.capture.session.stats().count > 0);
            for (t, events) in
                crate::app::test_support::click_frames(reset.center(), egui::PointerButton::Primary)
                    .into_iter()
                    .enumerate()
            {
                frame(&mut app, 10.0 + 0.05 * t as f64, events);
            }
            assert_eq!(
                app.capture.session.stats().count,
                0,
                "{place:?} at {width}: not reset"
            );
        }
    }

    /// The cursors' group, while their tool is on, follows Visible with a
    /// Δ row in the cursors' colour; until both are placed its figures are
    /// dashes and the toolbar says how to place them.
    #[test]
    fn the_cursors_join_the_table_while_their_tool_is_on() {
        let mut app = app_with(&sine(60));
        let (_, drawn) = draw(&mut app, Room::Short, 766.0, 2);
        assert!(drawn.iter().all(|d| !d.text.starts_with("A\u{2013}B")));
        app.graph.cursors.active = true;
        let (_, drawn) = draw(&mut app, Room::Short, 766.0, 2);
        let ab = line(&drawn, "A\u{2013}B");
        assert!(ab.text.contains(crate::NO_DATA), "{}", ab.text);
        assert!(line(&drawn, "Visible").rect.top() < ab.rect.top());
        app.update_cursor_readout();
        assert!(app.graph.cursor_readout.is_empty(), "the hint until placed");

        app.graph.cursors.place_both(1.0, 3.0);
        let (_, drawn) = draw(&mut app, Room::Short, 766.0, 2);
        let captions = line(&drawn, "Statistics");
        assert!(captions.text.contains("\u{394}"), "{}", captions.text);
        assert!(
            line(&drawn, "A\u{2013}B")
                .text
                .starts_with("A\u{2013}B 2.00 s #21 ")
        );
    }

    /// With Statistics shown, the toolbar keeps ΔT and Δ; hidden, it writes
    /// every figure, as the table would, a separator after each but the last.
    #[test]
    fn the_cursor_readout_is_short_beside_the_table() {
        let mut app = app_with(&sine(60));
        app.graph.cursors.active = true;
        app.graph.cursors.place_both(1.0, 3.0);
        app.update_cursor_readout();
        let short = app.graph.cursor_readout.clone();
        assert_eq!(short.len(), 2, "{short:?}");
        assert_eq!(short[0], "\u{394}T 2.00 s \u{b7}");
        assert!(short[1].starts_with("\u{394} "), "{short:?}");
        app.settings.set_shown(Panel::Statistics, false);
        app.update_cursor_readout();
        let full = &app.graph.cursor_readout;
        assert_eq!(full[0], short[0]);
        assert_eq!(
            full[1],
            format!("{} \u{b7}", short[1]),
            "Δ, a separator after it now"
        );
        assert!(full.iter().any(|f| f.starts_with("\u{222b} ")), "{full:?}");
        assert!(full.iter().any(|f| f.starts_with("Mean ")), "{full:?}");
        assert_eq!(full.last().map(String::as_str), Some("#21"));
    }

    /// The readout writes its integral as the panel does: a second at 1 µA
    /// is well under what four decimals of a mAh could show.
    #[test]
    fn the_cursor_readout_writes_the_integral_in_a_readable_prefix() {
        let mut app = test_app();
        push_in(&mut app, &[0.001, 0.001], "DC A", "mA");
        app.graph.cursors.active = true;
        app.graph.cursors.place_both(0.0, 0.1);
        app.settings.set_shown(Panel::Statistics, false);
        app.update_cursor_readout();
        let readout = &app.graph.cursor_readout;
        assert!(
            readout.iter().any(|f| f.starts_with("\u{222b} 27.778 pAh")),
            "{readout:?}"
        );
    }

    /// One skipped gap is one gap.
    #[test]
    fn the_gap_warning_counts_in_the_singular() {
        let l10n = crate::l10n::english();
        assert_eq!(
            tr!(l10n, "stats-gaps", count = 1u64, limit = "2"),
            "\u{26a0} 1 gap >2s skipped"
        );
        assert_eq!(
            tr!(l10n, "stats-gaps", count = 3u64, limit = "2"),
            "\u{26a0} 3 gaps >2s skipped"
        );
    }
}
