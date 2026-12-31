//! The statistics panel: min/max/mean/σ and the running integral of the
//! session since its last reset and of the readings the graph shows, as one
//! table that takes the shape its width allows.
//!
//! The table is transposed when it fits, one row per group; else it has one
//! column per group; else the groups are stacked. Where the panels need the
//! height, a wrapped line per group is another form,
//! `Min 0.00 mA · Max 108.51 mA · …`.
//!
//! Each shape is a list of its lines. The columns keep the widest figure they
//! have had since the figures started over, so a figure ticking from 9.99 to
//! 10.00 never moves one or changes the shape.

use crate::settings::Panel;
use std::borrow::Cow;

use dmm_lib::stats::{self, RunningStats, ShownDigits};
use dmm_shared::l10n::{Arg, Localizer};
use dmm_shared::tr;
use eframe::egui::{Color32, Ui};

use super::App;
use crate::app::{PANEL_TEXT_SIZE, SMALL_TEXT_SIZE};
use crate::display::UNDER_READING;
use crate::layout::{
    AsNode, Button, Cell, Cx, Len, Line, Node, Piece, Rank, SaidLine, Style, Text, by_width, cells,
    choice, column, em, form, forms, line, line_across, nothing, pt, row, said, table, text, wrap,
};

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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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
struct GroupFigures {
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

impl GroupFigures {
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
fn cursor_group(graph: &mut crate::graph::Graph, shown: &ShownDigits) -> Option<GroupFigures> {
    if !graph.cursors.active {
        return None;
    }
    let measure = graph.cursor_measure();
    let unit = graph.plotted_unit().to_string();
    let style = plotted_style(graph, shown);
    Some(match measure {
        Some(m) => GroupFigures::with_delta(
            Group::Cursors,
            &m.stats,
            &unit,
            style,
            m.integral
                .and_then(|raw| stats::integral_display(raw, &unit)),
            Some(m.dt),
            Some(m.delta),
        ),
        None => GroupFigures::with_delta(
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
fn cursor_readout(l10n: &Localizer, g: &GroupFigures, full: bool) -> Vec<String> {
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
        f.push_str(&format!(" {SEPARATOR}"));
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

/// Between two columns, and in a place wide enough for it, as parts of the
/// text's size.
const GAP: f32 = 2.0 / 3.0;
const WIDE_GAP: f32 = 2.0;
/// Between a group's name, span and count.
const SMALL_GAP: f32 = 0.5;
/// Between a number and its unit: one digit.
const UNIT_GAP: f32 = 0.6;

/// Between two figures on a wrapped line.
const SEPARATOR: &str = "\u{b7}";

/// Reset's icon: an arrow turning back, as an undo is drawn.
const RESET_ICON: &str = "\u{21BA}";

/// What a figure's column has room for from the start, so that it holds still:
/// a sign, five digits and the point.
const NUMBER_ROOM: &str = "0000000";
/// A base unit and a prefix, or an integral's.
const UNIT_ROOM: &str = "mV";
const INTEGRAL_UNIT_ROOM: &str = "mAh";
/// Any span of the first hour.
const SPAN_ROOM: &str = "59m 59s";
/// And a count of four digits.
const COUNT_ROOM: &str = "0000";

/// The part `of` a size.
fn part(size: Len, of: f32) -> Len {
    em(size.em * of, size.least * of)
}

/// The table: what it shows, and the shapes that can take.
struct Table<'a> {
    cx: Cx<'a>,
    groups: Vec<GroupFigures>,
    stats: Vec<Stat>,
    /// The size of its text.
    size: Len,
}

impl Table<'_> {
    /// A row per group, a column per statistic.
    fn transposed(&self) -> Node {
        let captions = self.each_stat(|s| self.small_caption(s).cell().over(2).centred());
        let mut lines = vec![line(
            self.captions_said(),
            cells![self.heading().cell().over(3), captions],
        )];
        lines.extend(self.each_group(|g| {
            let cells = cells![
                self.name(g, self.size),
                self.span(g).cell().ends(),
                self.count(g).cell().ends(),
                self.each_stat(|s| self.figure(g, s)),
            ];
            line(self.group_said(g), cells)
        }));
        let small = part(self.size, SMALL_GAP);
        self.apart(lines, &[small, small], self.stats.len())
    }

    /// A column per group under its name, span and count, a row per statistic.
    fn columns(&self) -> Node {
        let names = self.each_group(|g| self.name(g, self.small()).cell().over(2).centred());
        let meta =
            self.each_group(|g| cells![self.span(g).cell().ends(), self.count(g).cell().loose()]);
        let groups = self.each_group(|g| self.group_named(g)).join("; ");
        let heading = self
            .cx
            .heard(|| format!("{}: {groups}", self.heading_words()));
        let mut lines = vec![
            line(heading, cells![self.heading().cell().loose(), names]),
            line(groups, cells![nothing(), meta]),
        ];
        lines.extend(self.each_stat(|s| {
            let figures = self.each_group(|g| self.figure(g, s));
            line(self.stat_said(s), cells![self.caption(s), figures])
        }));
        self.apart(lines, &[], self.groups.len())
    }

    /// The groups one under another, each under its name, span and count.
    fn stacked(&self) -> Node {
        let name = |g: &GroupFigures| self.name(g, self.size).cell().loose();
        let on_its_line = self.stacked_under(|g| {
            let cells = cells![name(g), self.span(g).cell().ends(), self.count(g)];
            vec![line(self.group_named(g), cells)]
        });
        let under_it = self.stacked_under(|g| {
            let meta = row![self.span(g), self.count(g)].gap(part(self.size, SMALL_GAP));
            vec![
                line(self.group_named(g), cells![name(g)]),
                line("", cells![nothing(), meta.cell().over(2).ends()]),
            ]
        });
        by_width(
            "statistics' spans",
            forms![form("on its line", on_its_line), form("under it", under_it)],
        )
    }

    fn stacked_under(&self, named: impl Fn(&GroupFigures) -> Vec<Line>) -> Node {
        let heading = cells![self.heading().cell().loose()];
        let mut lines = vec![line(self.heading_words(), heading)];
        for (i, g) in self.groups.iter().enumerate() {
            // A little apart from the one before.
            lines.extend((i > 0).then(|| line("", vec![])));
            lines.extend(named(g));
            let has = |s: &&Stat| g.figure(**s).is_some();
            lines.extend(self.stats.iter().filter(has).map(|s| {
                let caption = self.caption(*s).color(self.tint(g, self.text_color()));
                line(self.figure_said(g, *s), cells![caption, self.figure(g, *s)])
            }));
        }
        self.table(lines)
            .column_gaps(self.gaps(GAP, &[], 1), part(self.size, SMALL_GAP))
    }

    /// A wrapped line per group, each figure its caption and value.
    fn lines(&self) -> Node {
        let line = |g: &GroupFigures| {
            let run = |words: String| text(words, self.size).mono().silent();
            let meta = format!("{} {SEPARATOR} {}", g.span_text(), self.count_text(g.count));
            let meta = run(meta).color(self.tint(g, self.cx.weak()));
            let figures = self.each_stat(|s| {
                let words = format!("{} {}", s.caption(self.cx.l10n), g.figure(s)?.text());
                let figure = run(words).color(self.figure_color(g));
                let before = run(SEPARATOR.into()).color(self.cx.weak());
                Some(
                    figure
                        .hold(("statistic in a line", g.group, s))
                        .led_by(before),
                )
            });
            wrap![
                self.name(g, self.size),
                meta.hold(("span in a line", g.group)),
                figures,
            ]
            .gap(part(self.size, UNIT_GAP))
            .line_gap(self.cx.line_gap())
            .hanging(self.size)
            .hold(("statistics' line", g.group))
            .inside(SaidLine::new(
                ("statistics' line", g.group),
                self.group_said(g),
            ))
        };
        column![self.each_group(line)].gap(self.cx.line_gap())
    }

    /// `lines` in columns with their pairs of number and unit far apart, or
    /// close where there is no room for that.
    fn apart(&self, lines: Vec<Line>, before: &[Len], pairs: usize) -> Node {
        let table = self.table(lines);
        let small = part(self.size, SMALL_GAP);
        let with = |gap| {
            table
                .clone()
                .column_gaps(self.gaps(gap, before, pairs), small)
        };
        by_width(
            "statistics' gaps",
            forms![form("wide", with(WIDE_GAP)), form("close", with(GAP))],
        )
    }

    fn table(&self, lines: Vec<Line>) -> Node {
        table("statistics", lines).line_gap(self.cx.line_gap())
    }

    /// The gaps of columns `before` and then `pairs` of number and unit.
    fn gaps(&self, gap: f32, before: &[Len], pairs: usize) -> Vec<Len> {
        let pair = [part(self.size, gap), part(self.size, UNIT_GAP)];
        [before, &pair.repeat(pairs)].concat()
    }

    fn each_group<T>(&self, of: impl Fn(&GroupFigures) -> T) -> Vec<T> {
        self.groups.iter().map(of).collect()
    }
    fn each_stat<T>(&self, of: impl Fn(Stat) -> T) -> Vec<T> {
        self.stats.iter().copied().map(of).collect()
    }

    // --- its cells ---

    fn heading(&self) -> Text {
        self.quiet_text(self.heading_words())
            .color(self.cx.tc.heading())
    }

    /// The name of `g`, Session's with Reset after it.
    fn name(&self, g: &GroupFigures, size: Len) -> Node {
        let name = text(g.group.name(self.cx.l10n), size).silent();
        let name = name.color(self.tint(g, self.cx.tc.heading()));
        let reset = (g.group == Group::Session).then(|| self.reset());
        row![name, reset].gap(part(self.size, SMALL_GAP))
    }

    /// Reset beside Session's name, the figures it starts over: an icon in the
    /// weak colour, so that it reads as a control and not as one of them.
    fn reset(&self) -> Button {
        let said = said!(self.cx, "stats-reset");
        let (name, _) = said!(self.cx, "stats-reset").into_words();
        let icon = Style {
            size: self.size,
            color: Some(self.cx.weak()),
        };
        self.cx
            .button(said.label(RESET_ICON))
            .a11y_label(name)
            .style(icon)
            .small()
            .quiet()
            // Only up to the gaps between the lines: a reach into those would
            // start the statistics over on a tap meant for them.
            .reach(self.cx.control(), self.cx.line_gap().least)
            .does(App::reset_session)
    }

    fn span(&self, g: &GroupFigures) -> Node {
        let shown = |words: String| self.quiet_text(words).at_end();
        shown(g.span_text())
            .color(self.tint(g, self.cx.weak()))
            .with_room_for(shown(SPAN_ROOM.into()))
            .hold(("statistics' span", g.group))
    }

    fn count(&self, g: &GroupFigures) -> Node {
        let count = self.quiet_text(self.count_text(g.count));
        count
            .color(self.tint(g, self.cx.weak()))
            .with_room_for(self.quiet_text(self.count_text(COUNT_ROOM)))
            .hold(("statistics' count", g.group))
    }

    fn caption(&self, s: Stat) -> Text {
        let caption = text(s.caption(self.cx.l10n), self.size).silent();
        caption.color(self.caption_color(s, self.text_color()))
    }

    fn small_caption(&self, s: Stat) -> Text {
        let caption = self.quiet_text(s.caption(self.cx.l10n));
        caption.color(self.caption_color(s, self.cx.tc.heading()))
    }

    /// The number and the unit of a figure, or their columns left empty.
    fn figure(&self, g: &GroupFigures, s: Stat) -> Vec<Cell<Piece>> {
        let Some(figure) = g.figure(s) else {
            return cells![nothing(), nothing()];
        };
        let shown = |words: &str| {
            let color = self.figure_color(g);
            text(words, self.size).mono().color(color).silent()
        };
        let unit_room = match s {
            Stat::Integral => INTEGRAL_UNIT_ROOM,
            _ => UNIT_ROOM,
        };
        let number = shown(&figure.number).at_end();
        let number = number.with_room_for(shown(NUMBER_ROOM));
        let unit = shown(&figure.unit).with_room_for(shown(unit_room));
        cells![
            number.hold(("statistic", g.group, s)).cell().ends(),
            unit.hold(("statistic's unit", g.group, s)),
        ]
    }

    /// The size of what is less than the figures.
    fn small(&self) -> Len {
        const PART: f32 = SMALL_TEXT_SIZE / PANEL_TEXT_SIZE;
        em(self.size.em * PART, SMALL_TEXT_SIZE)
    }
    fn quiet_text(&self, words: impl Into<String>) -> Text {
        text(words, self.small()).silent()
    }

    // --- their colours ---

    fn text_color(&self) -> Color32 {
        self.cx.ui.visuals().text_color()
    }

    /// The colour of a figure of `g`: dimmed while the visible window repeats
    /// the session's.
    fn figure_color(&self, g: &GroupFigures) -> Color32 {
        match g.group {
            Group::Visible if g.repeats(&self.groups[0]) => self.cx.weak(),
            _ => self.tint(g, self.text_color()),
        }
    }

    /// The cursors' colour for all that is their group's alone, as their lines
    /// and readout are drawn; `other` for the rest.
    fn tint(&self, g: &GroupFigures, other: Color32) -> Color32 {
        match g.group {
            Group::Cursors => self.cx.tc.graph_cursor_delta(),
            _ => other,
        }
    }

    /// The same for a caption several groups share: Δ is only the cursors'.
    fn caption_color(&self, s: Stat, other: Color32) -> Color32 {
        match s {
            Stat::Delta => self.cx.tc.graph_cursor_delta(),
            _ => other,
        }
    }

    // --- its words ---

    fn heading_words(&self) -> Cow<'_, str> {
        tr!(self.cx.l10n, "stats-heading")
    }
    fn count_text<'c>(&self, count: impl Into<Arg<'c>>) -> String {
        let count: Arg<'_> = count.into();
        tr!(self.cx.l10n, "stats-count", count = count).into_owned()
    }
    fn spoken_name(&self, g: &GroupFigures) -> Cow<'_, str> {
        g.group.spoken(self.cx.l10n)
    }

    /// `Session, 1103 readings over 1m 49s`.
    fn group_named(&self, g: &GroupFigures) -> String {
        self.cx.heard(|| {
            let (count, span) = (g.count, g.span_text());
            let summary = tr!(self.cx.l10n, "stats-count.a11y", count = count, span = span);
            format!("{}, {summary}", self.spoken_name(g))
        })
    }

    /// That, and all its figures.
    fn group_said(&self, g: &GroupFigures) -> String {
        self.cx.heard(|| {
            let has = |s: &&Stat| g.figure(**s).is_some();
            let figures = self.stats.iter().filter(has);
            let figures = figures.map(|s| self.caption_and_figure(g, *s));
            let said = std::iter::once(self.group_named(g)).chain(figures);
            said.collect::<Vec<_>>().join(", ")
        })
    }

    /// `Min: Session 1.0 volts, Visible 1.0 volts`.
    fn stat_said(&self, s: Stat) -> String {
        self.cx.heard(|| {
            let figures = self.each_group(|g| {
                let figure = self.spoken(g, s)?;
                Some(format!("{} {figure}", self.spoken_name(g)))
            });
            let figures: Vec<_> = figures.into_iter().flatten().collect();
            format!("{}: {}", s.caption(self.cx.l10n), figures.join(", "))
        })
    }

    /// `Session Min 1.0 volts`.
    fn figure_said(&self, g: &GroupFigures, s: Stat) -> String {
        self.cx
            .heard(|| format!("{} {}", self.spoken_name(g), self.caption_and_figure(g, s)))
    }
    /// `Min 1.0 volts`.
    fn caption_and_figure(&self, g: &GroupFigures, s: Stat) -> String {
        let figure = self.spoken(g, s).unwrap_or_default();
        format!("{} {figure}", s.caption(self.cx.l10n))
    }

    /// A figure's number, then its unit's name.
    fn spoken(&self, g: &GroupFigures, s: Stat) -> Option<String> {
        let Figure { number, unit } = g.figure(s)?;
        if unit.is_empty() {
            return Some(number.clone());
        }
        let unit = crate::display::spoken_unit(self.cx.l10n, unit, number);
        Some(format!("{number} {unit}"))
    }

    fn captions_said(&self) -> String {
        self.cx.heard(|| {
            let captions = self.each_stat(|s| s.caption(self.cx.l10n));
            format!("{}, {}", self.heading_words(), captions.join(", "))
        })
    }
}

impl App {
    /// The Statistics section of a column: a wrapped line per group is for
    /// where the height is short.
    pub(super) fn stats_panel(&mut self, ui: &Ui) -> Node {
        let groups = self.stats_groups();
        let table = self.stats_table(ui, groups, pt(PANEL_TEXT_SIZE));
        let shapes = forms![
            form("transposed", table.transposed()),
            form("columns", table.columns()),
            form("stacked", table.stacked()),
            form("lines", table.lines()),
        ];
        self.with_stats_notes(table, choice("statistics", shapes).rank(Rank::Statistics))
    }

    /// The section under the big meter, which gives it the height it takes.
    pub(super) fn stats_under_reading(&mut self, ui: &Ui) -> Node {
        let groups = self.stats_groups();
        let table = self.stats_table(ui, groups, UNDER_READING);
        let shapes = forms![
            form("transposed", table.transposed()),
            form("columns", table.columns()),
            form("stacked", table.stacked()),
        ];
        let gap = table.cx.line_gap();
        let section = self.with_stats_notes(table, by_width("statistics", shapes));
        column![line_across(), section].gap(gap)
    }

    fn stats_table<'a>(&'a self, ui: &'a Ui, groups: Vec<GroupFigures>, size: Len) -> Table<'a> {
        let shown = |s: &Stat| groups.iter().any(|g| g.figure(*s).is_some());
        Table {
            cx: self.cx(ui),
            stats: Stat::ALL.into_iter().filter(shown).collect(),
            groups,
            size,
        }
    }

    /// `shown` of `table`, with what is said under it. The room its figures
    /// have needed is theirs until they start over, on Reset, Clear and a new
    /// series, or until a group comes or goes.
    fn with_stats_notes(&self, table: Table<'_>, shown: Node) -> Node {
        let Table { cx, size, .. } = table;
        let integral = table.groups[0].integral.is_some();
        let gaps = self.integral_gaps(&cx, size).filter(|_| integral);
        let since = self.capture.session.started_at();
        column![
            shown.epoch((since, table.each_group(|g| g.group))),
            gaps,
            self.alarm_counts(size),
        ]
        .gap(cx.line_gap())
    }

    /// The groups the table draws: the session's, the visible window's
    /// while the graph is shown, and the cursors' while their tool is on
    /// there too, in that order, so a group that appears moves none before
    /// it.
    fn stats_groups(&mut self) -> Vec<GroupFigures> {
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
        let mut groups = vec![GroupFigures::new(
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
            groups.push(GroupFigures::new(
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
    fn integral_gaps(&self, cx: &Cx<'_>, size: Len) -> Option<Text> {
        let integrator = &self.capture.session.integrator;
        let count = integrator.skipped_intervals;
        if count == 0 {
            return None;
        }
        let limit = integrator.max_dt_secs().to_string();
        let warning = tr!(self.l10n, "stats-gaps", count = count, limit = &limit);
        let hover = tr!(self.l10n, "stats-gaps.hover", limit = &limit);
        let warning = text(
            warning,
            em(size.em * SMALL_TEXT_SIZE / PANEL_TEXT_SIZE, SMALL_TEXT_SIZE),
        )
        .hover(hover);
        Some(warning.color(cx.tc.status_warning()).folds())
    }

    /// Start the session's statistics over, and the alarm's counts with them.
    fn reset_session(&mut self) {
        self.capture.session.reset();
        if let Some(alarm) = &mut self.alarm {
            alarm.clear_counts();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_support::{headless_frame, test_app};
    use dmm_lib::flags::StatusFlags;
    use dmm_lib::measurement::{MeasuredValue, Measurement};
    use eframe::egui;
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
    fn show_in(app: &mut App, ui: &mut Ui, room: Room) -> Option<&'static str> {
        let node = app.stats_panel(ui);
        let mut area = ui.available_rect_before_wrap();
        area.max.y = match room {
            Room::Plenty => f32::INFINITY,
            Room::Short => area.min.y + 1.0,
        };
        crate::layout::show(app, ui, area, ui.scope_id(), &node).form("statistics")
    }

    /// Draw the section in a `width` wide column, `frames` times; the shape
    /// and the lines of the last frame.
    fn draw(app: &mut App, room: Room, width: f32, frames: usize) -> (&'static str, Vec<Drawn>) {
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
                    rect: t.galley.rect.translate(t.pos.to_vec2()),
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
            (Room::Plenty, 766.0, "transposed"),
            (Room::Short, 520.0, "lines"),
            (Room::Short, 300.0, "lines"),
            // Lines fold there past the table's height.
            (Room::Short, 224.0, "columns"),
            (Room::Plenty, 1000.0, "transposed"),
            (Room::Plenty, 224.0, "columns"),
            (Room::Plenty, 164.0, "stacked"),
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
        let (_, drawn) = draw(&mut app, Room::Plenty, 766.0, 2);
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
        assert_eq!(shape, "columns");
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

    /// Dragged over, two rows copy as they read.
    #[test]
    fn a_selection_copies_the_rows_as_lines() {
        let mut app = app_with(&[1.0, 12.5, 3.25]);
        let ctx = crate::app::styled_context();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(240.0, 1200.0));
        let mut time = 0.0;
        let mut frame = |events| {
            time += 0.1;
            headless_frame(&ctx, Some(screen), Some(time), events, |ui| {
                show_in(&mut app, ui, Room::Plenty);
            })
        };
        frame(vec![]);
        let out = frame(vec![]);
        let texts = crate::app::test_support::drawn_texts(&out);
        let at = |words: &str| {
            let mut all = texts.iter().filter(|t| t.galley.text() == words);
            all.next_back().expect(words).visual_bounding_rect()
        };
        let (from, to) = (at("Min").left_center(), at("12.5000").right_center());
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(vec![egui::Event::PointerMoved(from)]);
        frame(vec![button(from, true)]);
        frame(vec![egui::Event::PointerMoved(to + egui::vec2(2.0, 0.0))]);
        frame(vec![button(to, false)]);
        let out = frame(vec![egui::Event::Copy]);
        let copied = out.platform_output.commands.iter().find_map(|c| match c {
            egui::OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        });
        let rows = "Min 1.0000 V 1.0000 V\nMax 12.5000 V 12.5000";
        assert_eq!(copied.as_deref(), Some(rows));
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

    /// The columns stand further apart in a panel with room for that.
    #[test]
    fn a_wide_panel_sets_the_columns_further_apart() {
        let pitch = |width| {
            let mut app = app_with(&[1.0, 12.5, 3.25]);
            let (shape, drawn) = draw(&mut app, Room::Plenty, width, 2);
            assert_eq!(shape, "columns", "at {width}");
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
        let grown = wide - tight;
        assert!(grown > 10.0, "{tight} then {wide}");
        assert!(
            grown <= (WIDE_GAP - GAP) * PANEL_TEXT_SIZE + 0.5,
            "{tight} then {wide}"
        );
    }

    /// A transposed table's captions are centred over their numbers and
    /// units, so a caption wider than them (a translation) has room either
    /// side.
    #[test]
    fn captions_are_centred_over_their_figures() {
        let mut app = app_with(&sine(40));
        let (_, drawn) = draw(&mut app, Room::Plenty, 766.0, 2);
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
        assert_eq!(shape, "lines");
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
        let (_, drawn) = draw(&mut app, Room::Plenty, 766.0, 2);
        let session = line(&drawn, "Session");
        assert!(
            session.text.starts_with("Session 3 s #40 "),
            "{}",
            session.text
        );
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
            .find(|w| draw(&mut app, Room::Plenty, *w, 2).0 == "columns")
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
        assert_eq!(shape, "stacked");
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
        let vis = GroupFigures::new(Group::Visible, &levels, "", FigureStyle::Level, None, None);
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
        let whole = GroupFigures::new(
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
        let sub_value = GroupFigures::new(
            Group::Visible,
            &session.stats(),
            "\u{3a9}",
            FigureStyle::Significant,
            None,
            None,
        );
        assert_eq!(text(&sub_value.avg), "411.51 k\u{3a9}");
    }

    /// Reset, beside Session's name in every shape, says what it does on
    /// hover, and a click starts the session's figures over.
    #[test]
    fn reset_explains_itself_and_resets() {
        for (place, width) in [
            (Room::Plenty, 224.0),
            (Room::Plenty, 164.0),
            (Room::Plenty, 766.0),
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
        let (_, drawn) = draw(&mut app, Room::Plenty, 766.0, 2);
        assert!(drawn.iter().all(|d| !d.text.starts_with("A\u{2013}B")));
        app.graph.cursors.active = true;
        let (_, drawn) = draw(&mut app, Room::Plenty, 766.0, 2);
        let ab = line(&drawn, "A\u{2013}B");
        assert!(ab.text.contains(crate::NO_DATA), "{}", ab.text);
        assert!(line(&drawn, "Visible").rect.top() < ab.rect.top());
        app.update_cursor_readout();
        assert!(app.graph.cursor_readout.is_empty(), "the hint until placed");

        app.graph.cursors.place_both(1.0, 3.0);
        let (_, drawn) = draw(&mut app, Room::Plenty, 766.0, 2);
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
