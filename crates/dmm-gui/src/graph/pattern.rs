//! Dashed and dotted main-graph lines whose pattern moves with the data.
//!
//! egui_plot starts a line's dash pattern at its first point. The main plot
//! draws only the visible slice, so in live view that first point moves
//! with every sample that scrolls off the left edge, and the whole pattern
//! crawled along the curve. Here the pattern is still one continuous walk
//! along each segment at egui_plot's dash, gap and dot lengths, but where it
//! starts is carried from fixed points in time: the phase at every anchor —
//! a multiple of [`anchor_layout`]'s spacing in session time — is
//! remembered, and the next frame starts from the leftmost one it still
//! draws. A sideways shift, live or dragged, then moves the pattern rigidly
//! with the line. A change of scale (an auto-ranged Y axis, a zoom) changes
//! the arc length between anchors, so the pattern holds at the leftmost
//! anchor and re-phases right of it, once per change.
//!
//! A horizontal line — the mean, a reference value, a cursor's level — is
//! simpler: its arc length is its run along the time axis, so its pattern
//! is set by session time alone ([`TimedHLine`]) and scrolls with the data
//! instead of standing still at the plot's left edge.
//!
//! The slice the patterned lines are built from reaches back to
//! [`anchor_layout`]'s `draw_min`: the anchor at or left of the view's edge
//! stays on the drawn line, and every thinning bucket after it is whole, so
//! the drawn points — and the arc lengths measured along them — are the
//! same from frame to frame.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::ops::RangeInclusive;

use eframe::egui::{self, Color32, Pos2, Rect, Shape, Stroke, Ui};
use egui_plot::{
    ClosestElem, Cursor, HLine, LabelFormatterFn, Line, LineStyle, PlotBounds, PlotConfig,
    PlotGeometry, PlotItem, PlotItemBase, PlotPoint, PlotTransform, PlotUi,
};

use super::labels::clip_segment;

/// Rough spacing of the anchors, in points: a few times the longest
/// pattern, so a frame has only a handful per line to remember.
const ANCHOR_PT: f64 = 150.0;

/// egui_plot's gap after a dash of length 1: the golden ratio's fraction.
pub(super) const DASH_GAP: f32 = std::f32::consts::GOLDEN_RATIO - 1.0;

/// The anchor spacing in seconds and where the patterned lines' slice
/// starts, for a view starting at `view_min` drawn with thinning buckets of
/// `bucket` seconds, `secs_per_pt` seconds to the point.
///
/// The spacing is a whole number of buckets about [`ANCHOR_PT`] wide, so it
/// steps only when the bucket does. The slice starts a bucket before the
/// anchor at or left of `view_min`: the builders keep one point before it
/// too, alone in its partial bucket, so every bucket thinned from there on
/// is complete.
pub(super) fn anchor_layout(view_min: f64, bucket: f64, secs_per_pt: f64) -> (f64, f64) {
    let bucket_pt = bucket / secs_per_pt;
    let buckets = if bucket_pt.is_finite() && bucket_pt > 0.0 {
        (ANCHOR_PT / bucket_pt).ceil().max(1.0)
    } else {
        1.0
    };
    let anchor = buckets * bucket;
    let draw_min = (view_min / anchor).floor() * anchor - bucket;
    (anchor, draw_min)
}

/// Which patterned line a phase belongs to.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum PatternKey {
    /// A sub-value trace, by label.
    Overlay(String),
    EnvelopeMax,
    EnvelopeMin,
}

/// One line's remembered phases.
#[derive(Default, Debug)]
struct LinePhases {
    /// Pattern position, in points from the start of a period, at each
    /// anchor time (µs from the origin).
    anchors: BTreeMap<i64, f64>,
    /// Drawn since the last [`DashPhases::begin_frame`].
    drawn: bool,
}

/// Where each patterned line's pattern stands at its anchors.
#[derive(Default, Debug)]
pub(super) struct DashPhases {
    lines: HashMap<PatternKey, LinePhases>,
}

fn anchor_key(secs: f64) -> i64 {
    (secs * 1e6).round() as i64
}

impl DashPhases {
    /// Forget what this frame can no longer use: anchors outside
    /// `[from, to]` seconds, and the lines the last frame did not draw.
    pub(super) fn begin_frame(&mut self, from: f64, to: f64) {
        let range = anchor_key(from)..=anchor_key(to);
        self.lines.retain(|_, line| {
            line.anchors.retain(|k, _| range.contains(k));
            std::mem::take(&mut line.drawn)
        });
    }

    #[cfg(test)]
    pub(super) fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    #[cfg(test)]
    pub(super) fn phase_at(&self, key: &PatternKey, secs: f64) -> Option<f64> {
        self.lines.get(key)?.anchors.get(&anchor_key(secs)).copied()
    }

    /// The phase one segment of `key` starts at, and the phases at its
    /// anchors remembered for the next frame.
    ///
    /// `times` are the segment's points' session times, `screen` the same
    /// points on screen, both in time order; `period` is the pattern's
    /// length in points. `starts_here` says the segment's first point is
    /// where it really begins, which then sits on a whole dash or dot.
    /// Otherwise the leftmost remembered anchor on the segment sets the
    /// phase, or, with none (a jump), the segment's first point does.
    pub(super) fn carry(
        &mut self,
        key: &PatternKey,
        times: &[f64],
        screen: &[Pos2],
        anchor_secs: f64,
        period: f64,
        starts_here: bool,
    ) -> f64 {
        let line = self.lines.entry(key.clone()).or_default();
        line.drawn = true;
        let (Some(&first), Some(&last)) = (times.first(), times.last()) else {
            return 0.0;
        };
        let usable = screen.iter().all(|p| p.is_finite())
            && anchor_secs > 0.0
            && period > 0.0
            && first.is_finite()
            && last.is_finite();
        if !usable {
            return 0.0;
        }
        let arc = ArcLength::new(times, screen);
        let span = anchor_key(first)..=anchor_key(last);
        let reference = if starts_here {
            None
        } else {
            line.anchors
                .range(span.clone())
                .next()
                .map(|(&k, &phase)| (k, phase))
        };
        // Anchors of an earlier spacing, before a zoom or a resize, hold
        // phases the new grid no longer updates: drop them, or one would
        // later take over as the reference with a stale phase.
        let stale: Vec<i64> = line
            .anchors
            .range(span)
            .map(|(&k, _)| k)
            .filter(|&k| reference.is_none_or(|(r, _)| r != k))
            .collect();
        for k in stale {
            line.anchors.remove(&k);
        }
        let phase0 = match reference {
            Some((k, phase)) => (phase - arc.at(k as f64 / 1e6)).rem_euclid(period),
            None => 0.0,
        };
        let (k_first, k_last) = (
            (first / anchor_secs).ceil() as i64,
            (last / anchor_secs).floor() as i64,
        );
        for k in k_first..=k_last {
            let key = anchor_key(k as f64 * anchor_secs);
            if reference.is_some_and(|(r, _)| r == key) {
                continue;
            }
            let phase = (phase0 + arc.at(key as f64 / 1e6)).rem_euclid(period);
            if phase.is_finite() {
                line.anchors.insert(key, phase);
            }
        }
        phase0
    }
}

/// Arc length along a polyline on screen, measured from its first point, at
/// a session time.
struct ArcLength<'a> {
    times: &'a [f64],
    screen: &'a [Pos2],
    /// Arc length at each point.
    sums: Vec<f64>,
}

impl<'a> ArcLength<'a> {
    fn new(times: &'a [f64], screen: &'a [Pos2]) -> Self {
        let mut sums = Vec::with_capacity(screen.len());
        let mut sum = 0.0;
        sums.push(0.0);
        for pair in screen.windows(2) {
            sum += f64::from((pair[1] - pair[0]).length());
            sums.push(sum);
        }
        Self {
            times,
            screen,
            sums,
        }
    }

    fn at(&self, t: f64) -> f64 {
        let i = self.times.partition_point(|&x| x <= t).max(1) - 1;
        let Some(&next) = self.times.get(i + 1) else {
            return self.sums[i];
        };
        let span = next - self.times[i];
        let frac = if span > 0.0 {
            ((t - self.times[i]) / span).clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.sums[i] + frac * f64::from((self.screen[i + 1] - self.screen[i]).length())
    }
}

/// A pattern's period in points; `None` for a solid line.
pub(super) fn period(style: LineStyle) -> Option<f64> {
    match style {
        LineStyle::Solid => None,
        LineStyle::Dashed { length } => Some(f64::from(length * (1.0 + DASH_GAP))),
        LineStyle::Dotted { spacing } => Some(f64::from(spacing)),
    }
}

/// `phase` brought into `[0, period)`.
fn wrap(phase: f64, period: f64) -> f64 {
    let phase = phase.rem_euclid(period);
    // `rem_euclid` can round a tiny negative up to the period itself.
    if phase.is_nan() || phase >= period {
        0.0
    } else {
        phase
    }
}

/// Draw `points` in `style` with the pattern `phase0` points into its
/// period at the first point, as egui_plot draws it from phase 0: a dash
/// as one segment per stretch between points, a dot as a disc as wide as
/// the stroke, a lone point as a disc half as wide. Only the part of a
/// stretch inside `clip` is walked; the rest just advances the pattern, so
/// a stretch running far off the plot — the slice reaching left of it, a
/// spike above a fixed Y range — costs no more than the clip's size.
pub(super) fn walk_pattern(
    points: &[Pos2],
    phase0: f64,
    style: LineStyle,
    mut stroke: Stroke,
    highlight: bool,
    clip: Rect,
    out: &mut Vec<Shape>,
) {
    let Some(period) = period(style) else {
        return;
    };
    // A point off at infinity, as a Y range of "inf" puts it, would never be
    // walked past; egui draws nothing of such a line either.
    if points.iter().any(|p| !p.is_finite()) {
        return;
    }
    if let [only] = points {
        let mut radius = stroke.width / 2.0;
        if highlight {
            radius *= std::f32::consts::SQRT_2;
        }
        out.push(Shape::circle_filled(*only, radius, stroke.color));
        return;
    }
    let mut phase = wrap(phase0, period);
    // A repeated point has nowhere to place a dash end or a dot.
    let stretches = points
        .windows(2)
        .map(|pair| (pair[0], pair[1]))
        .filter(|(a, b)| a != b);
    // A stretch's length, and the point `pos` along it. In f64: a stretch
    // can run millions of points off the plot, where f32 would misplace what
    // shows by a point or more.
    let stretch_len =
        |a: Pos2, b: Pos2| (f64::from(b.x) - f64::from(a.x)).hypot(f64::from(b.y) - f64::from(a.y));
    let at = |a: Pos2, b: Pos2, pos: f64, len: f64| {
        let along = |from: f32, to: f32| {
            let from = f64::from(from);
            (from + (f64::from(to) - from) * pos / len) as f32
        };
        Pos2::new(along(a.x, b.x), along(a.y, b.y))
    };
    match style {
        LineStyle::Dashed { length } => {
            if highlight {
                stroke.width *= 2.0;
            }
            let dash = f64::from(length);
            let mut dash_from = (phase < dash).then(|| points.first().copied()).flatten();
            for (a, b) in stretches {
                let len = stretch_len(a, b);
                let Some((t0, t1)) = clip_segment(a, b, clip) else {
                    phase = wrap(phase + len, period);
                    dash_from = (phase < dash).then_some(b);
                    continue;
                };
                // Where the part inside the clip starts and ends along it.
                let (start, end) = (len * t0, len * t1);
                if start > 0.0 {
                    // A dash under way here begins at the clip's edge, which
                    // lies outside the plot.
                    phase = wrap(phase + start, period);
                    dash_from = (phase < dash).then(|| at(a, b, start, len));
                }
                let mut pos = start;
                loop {
                    let to_event = if phase < dash {
                        dash - phase
                    } else {
                        period - phase
                    };
                    if pos + to_event > end {
                        phase += end - pos;
                        break;
                    }
                    pos += to_event;
                    let here = at(a, b, pos, len);
                    if phase < dash {
                        if let Some(from) = dash_from.take() {
                            out.push(Shape::line_segment([from, here], stroke));
                        }
                        phase = dash;
                    } else {
                        dash_from = Some(here);
                        phase = 0.0;
                    }
                }
                let exit = if end < len { at(a, b, end, len) } else { b };
                if let Some(from) = dash_from
                    && from != exit
                {
                    out.push(Shape::line_segment([from, exit], stroke));
                }
                if end < len {
                    phase = wrap(phase + (len - end), period);
                    dash_from = (phase < dash).then_some(b);
                } else if dash_from.is_some() {
                    dash_from = Some(b);
                }
            }
        }
        LineStyle::Dotted { .. } => {
            let mut radius = stroke.width;
            if highlight {
                radius *= std::f32::consts::SQRT_2;
            }
            if phase == 0.0
                && let Some(&first) = points.first()
            {
                out.push(Shape::circle_filled(first, radius, stroke.color));
            }
            for (a, b) in stretches {
                let len = stretch_len(a, b);
                let Some((t0, t1)) = clip_segment(a, b, clip) else {
                    phase = wrap(phase + len, period);
                    continue;
                };
                // Where the part inside the clip starts and ends along it.
                let (start, end) = (len * t0, len * t1);
                if start > 0.0 {
                    phase = wrap(phase + start, period);
                }
                let mut pos = start;
                loop {
                    let to_event = period - phase;
                    if pos + to_event > end {
                        phase += end - pos;
                        break;
                    }
                    pos += to_event;
                    out.push(Shape::circle_filled(
                        at(a, b, pos, len),
                        radius,
                        stroke.color,
                    ));
                    phase = 0.0;
                }
                if end < len {
                    phase = wrap(phase + (len - end), period);
                }
            }
        }
        LineStyle::Solid => {}
    }
}

/// Where a line in `stroke` can show: the plot's frame, widened by the
/// largest dash or dot a highlighted line draws.
fn clip_for(transform: &PlotTransform, stroke: Stroke) -> Rect {
    transform.frame().expand(2.0 * stroke.width)
}

/// A solid egui_plot line drawn one segment at a time, without joins.
///
/// epaint mitres the joins of a path, and where a path's segments are
/// shorter than the stroke is wide — a meter's staircase of repeated readings
/// over a long window — the mitred corners cross and fold the stroke onto
/// itself, so stretches of the line draw as a hairline. Separate segments
/// keep their width, and a dot the stroke's width at each join rounds the
/// corner their square ends would notch.
///
/// Everything but the drawing is the wrapped [`Line`]'s, as for
/// [`PatternedLine`].
pub(super) struct SegmentedLine<'a> {
    line: Line<'a>,
    stroke: Stroke,
}

impl<'a> SegmentedLine<'a> {
    pub(super) fn new(line: Line<'a>, color: Color32) -> Self {
        Self {
            line: line.color(color),
            // egui_plot's default line width.
            stroke: Stroke::new(1.5, color),
        }
    }
}

impl PlotItem for SegmentedLine<'_> {
    fn shapes(&self, _ui: &Ui, transform: &PlotTransform, shapes: &mut Vec<Shape>) {
        let PlotGeometry::Points(points) = PlotItem::geometry(&self.line) else {
            return;
        };
        let mut stroke = self.stroke;
        if PlotItem::highlighted(&self.line) {
            stroke.width *= 2.0;
        }
        let clip = clip_for(transform, stroke);
        // A point in the middle of a straight run adds neither a segment nor
        // a corner: a meter's repeated readings draw long flat runs of them.
        let mut screen: Vec<Pos2> = Vec::with_capacity(points.len());
        for p in points.iter().map(|p| transform.position_from_point(p)) {
            if let [.., a, b] = screen[..]
                && runs_straight_on(a, b, p)
            {
                screen.pop();
            }
            screen.push(p);
        }
        if let [only] = screen[..] {
            shapes.push(Shape::circle_filled(only, stroke.width / 2.0, stroke.color));
        }
        for pair in screen.windows(2) {
            if clip.intersects(Rect::from_two_pos(pair[0], pair[1])) {
                shapes.push(Shape::line_segment([pair[0], pair[1]], stroke));
            }
        }
        for &join in screen.iter().skip(1).take(screen.len().saturating_sub(2)) {
            if clip.contains(join) {
                shapes.push(Shape::circle_filled(join, stroke.width / 2.0, stroke.color));
            }
        }
    }

    fn initialize(&mut self, x_range: RangeInclusive<f64>) {
        PlotItem::initialize(&mut self.line, x_range);
    }

    fn color(&self) -> Color32 {
        self.stroke.color
    }

    fn geometry(&self) -> PlotGeometry<'_> {
        PlotItem::geometry(&self.line)
    }

    fn bounds(&self) -> PlotBounds {
        PlotItem::bounds(&self.line)
    }

    fn base(&self) -> &PlotItemBase {
        PlotItem::base(&self.line)
    }

    fn base_mut(&mut self) -> &mut PlotItemBase {
        PlotItem::base_mut(&mut self.line)
    }

    fn find_closest(&self, point: Pos2, transform: &PlotTransform) -> Option<ClosestElem> {
        PlotItem::find_closest(&self.line, point, transform)
    }

    fn on_hover(
        &self,
        plot_area_response: &egui::Response,
        elem: ClosestElem,
        shapes: &mut Vec<Shape>,
        cursors: &mut Vec<Cursor>,
        plot: &PlotConfig<'_>,
        label_formatter: Option<&LabelFormatterFn<'_>>,
    ) {
        PlotItem::on_hover(
            &self.line,
            plot_area_response,
            elem,
            shapes,
            cursors,
            plot,
            label_formatter,
        );
    }
}

/// `points`, in time order, without those in the middle of a flat run, such
/// as a meter's repeated readings draw. epaint rounds the ends of a flat
/// segment to whole pixels, so a dash in pieces shorter than one, as over a
/// long window, would lose most of them.
///
/// Flat to the bit: what passes for straight in a sloping run depends on its
/// first point, which moves as the view does, and the pattern with it.
fn join_flat_runs(points: &[Pos2]) -> Vec<Pos2> {
    let mut joined: Vec<Pos2> = Vec::with_capacity(points.len());
    for &p in points {
        if let [.., a, b] = joined[..]
            && a.y == b.y
            && b.y == p.y
        {
            joined.pop();
        }
        joined.push(p);
    }
    joined
}

/// Whether `c` carries on from `a` through `b` in the same direction, so `b`
/// is no corner. Doubling back is a corner, however straight.
fn runs_straight_on(a: Pos2, b: Pos2, c: Pos2) -> bool {
    let (ab, bc) = (b - a, c - b);
    let cross = ab.x * bc.y - ab.y * bc.x;
    cross.abs() <= 1e-3 * ab.length() * bc.length() && ab.dot(bc) > 0.0
}

/// An egui_plot line drawn with a pattern carried by [`DashPhases`].
///
/// Everything but the drawing — hover, the crosshair's snapping, bounds —
/// is the wrapped [`Line`]'s, built as for a solid line.
struct PatternedLine<'a> {
    line: Line<'a>,
    stroke: Stroke,
    style: LineStyle,
    key: PatternKey,
    anchor_secs: f64,
    starts_here: bool,
    phases: &'a RefCell<DashPhases>,
}

/// What the main plot's lines need to carry their patterns this frame:
/// the anchor spacing from [`anchor_layout`] and the phase table.
#[derive(Clone, Copy)]
pub(super) struct Patterns<'a> {
    pub(super) anchor_secs: f64,
    pub(super) phases: &'a RefCell<DashPhases>,
}

impl<'a> Patterns<'a> {
    /// Add `line`, drawn in `color`, to the plot: as it is when `style` is
    /// solid, else carrying its pattern under `key`. See
    /// [`DashPhases::carry`] for `starts_here`.
    pub(super) fn line(
        &self,
        plot_ui: &mut PlotUi<'a>,
        line: Line<'a>,
        color: Color32,
        style: LineStyle,
        key: PatternKey,
        starts_here: bool,
    ) {
        // `PlotUi::add` would keep an empty line, which `PlotUi::line` drops.
        if matches!(PlotItem::geometry(&line), PlotGeometry::Points(p) if p.is_empty()) {
            return;
        }
        if style == LineStyle::Solid {
            plot_ui.add(SegmentedLine::new(line, color));
            return;
        }
        let line = line.color(color);
        plot_ui.add(PatternedLine {
            line,
            // egui_plot's default line width.
            stroke: Stroke::new(1.5, color),
            style,
            key,
            anchor_secs: self.anchor_secs,
            starts_here,
            phases: self.phases,
        });
    }
}

impl PlotItem for PatternedLine<'_> {
    fn shapes(&self, _ui: &Ui, transform: &PlotTransform, shapes: &mut Vec<Shape>) {
        let PlotGeometry::Points(points) = PlotItem::geometry(&self.line) else {
            return;
        };
        let Some(period) = period(self.style) else {
            return;
        };
        let screen: Vec<Pos2> = points
            .iter()
            .map(|p| transform.position_from_point(p))
            .collect();
        let times: Vec<f64> = points.iter().map(|p| p.x).collect();
        let phase0 = self.phases.borrow_mut().carry(
            &self.key,
            &times,
            &screen,
            self.anchor_secs,
            period,
            self.starts_here,
        );
        walk_pattern(
            &join_flat_runs(&screen),
            phase0,
            self.style,
            self.stroke,
            PlotItem::highlighted(&self.line),
            clip_for(transform, self.stroke),
            shapes,
        );
    }

    fn initialize(&mut self, x_range: RangeInclusive<f64>) {
        PlotItem::initialize(&mut self.line, x_range);
    }

    fn color(&self) -> Color32 {
        self.stroke.color
    }

    fn geometry(&self) -> PlotGeometry<'_> {
        PlotItem::geometry(&self.line)
    }

    fn bounds(&self) -> PlotBounds {
        PlotItem::bounds(&self.line)
    }

    fn base(&self) -> &PlotItemBase {
        PlotItem::base(&self.line)
    }

    fn base_mut(&mut self) -> &mut PlotItemBase {
        PlotItem::base_mut(&mut self.line)
    }

    fn find_closest(&self, point: Pos2, transform: &PlotTransform) -> Option<ClosestElem> {
        PlotItem::find_closest(&self.line, point, transform)
    }

    fn on_hover(
        &self,
        plot_area_response: &egui::Response,
        elem: ClosestElem,
        shapes: &mut Vec<Shape>,
        cursors: &mut Vec<Cursor>,
        plot: &PlotConfig<'_>,
        label_formatter: Option<&LabelFormatterFn<'_>>,
    ) {
        PlotItem::on_hover(
            &self.line,
            plot_area_response,
            elem,
            shapes,
            cursors,
            plot,
            label_formatter,
        );
    }
}

/// A horizontal line across the plot whose pattern is tied to session time:
/// at every point it stands where a pattern begun at time zero would, so it
/// scrolls with the data instead of standing still at the plot's left edge.
///
/// Everything but the drawing is the wrapped [`HLine`]'s.
pub(super) struct TimedHLine {
    line: HLine,
    y: f64,
    stroke: Stroke,
    style: LineStyle,
}

impl TimedHLine {
    pub(super) fn new(y: f64, color: Color32, style: LineStyle) -> Self {
        Self {
            line: HLine::new("", y).color(color),
            y,
            // egui_plot's default `HLine` width.
            stroke: Stroke::new(1.0, color),
            style,
        }
    }

    /// Draw the line `width` points wide.
    pub(super) fn width(mut self, width: f32) -> Self {
        self.line = self.line.width(width);
        self.stroke.width = width;
        self
    }
}

impl PlotItem for TimedHLine {
    fn shapes(&self, ui: &Ui, transform: &PlotTransform, shapes: &mut Vec<Shape>) {
        let Some(period) = period(self.style) else {
            PlotItem::shapes(&self.line, ui, transform, shapes);
            return;
        };
        let bounds = transform.bounds();
        let (left, right) = (bounds.min()[0], bounds.max()[0]);
        let px_per_s = f64::from(transform.frame().width()) / (right - left);
        let points = [
            transform.position_from_point(&PlotPoint::new(left, self.y)),
            transform.position_from_point(&PlotPoint::new(right, self.y)),
        ];
        walk_pattern(
            &points,
            (left * px_per_s).rem_euclid(period),
            self.style,
            self.stroke,
            PlotItem::highlighted(&self.line),
            clip_for(transform, self.stroke),
            shapes,
        );
    }

    fn initialize(&mut self, x_range: RangeInclusive<f64>) {
        PlotItem::initialize(&mut self.line, x_range);
    }

    fn color(&self) -> Color32 {
        self.stroke.color
    }

    fn geometry(&self) -> PlotGeometry<'_> {
        PlotItem::geometry(&self.line)
    }

    fn bounds(&self) -> PlotBounds {
        PlotItem::bounds(&self.line)
    }

    fn base(&self) -> &PlotItemBase {
        PlotItem::base(&self.line)
    }

    fn base_mut(&mut self) -> &mut PlotItemBase {
        PlotItem::base_mut(&mut self.line)
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    // ── Dash patterns that move with the data ───────────────────────────────────

    /// The dashes `walk_pattern` draws along the x axis, as (from, to) in x,
    /// joining the pieces it cuts at each point.
    fn dash_spans(shapes: &[egui::Shape]) -> Vec<(f32, f32)> {
        let mut spans: Vec<(f32, f32)> = Vec::new();
        for shape in shapes {
            let egui::Shape::LineSegment { points, .. } = shape else {
                panic!("a dash is a segment: {shape:?}");
            };
            match spans.last_mut() {
                Some(last) if (last.1 - points[0].x).abs() < 1e-4 => last.1 = points[1].x,
                _ => spans.push((points[0].x, points[1].x)),
            }
        }
        spans
    }

    fn dot_xs(shapes: &[egui::Shape]) -> Vec<f32> {
        shapes
            .iter()
            .map(|shape| match shape {
                egui::Shape::Circle(c) => c.center.x,
                _ => panic!("a dot is a disc: {shape:?}"),
            })
            .collect()
    }

    /// Dashes keep egui_plot's lengths across the points a line bends at, and
    /// a phase into the dash draws what is left of it first.
    #[test]
    fn walk_pattern_keeps_dash_and_gap_lengths() {
        let line = [
            egui::pos2(0.0, 0.0),
            egui::pos2(37.0, 0.0),
            egui::pos2(100.0, 0.0),
        ];
        let stroke = egui::Stroke::new(1.5, egui::Color32::RED);
        let style = egui_plot::LineStyle::Dashed { length: 10.0 };
        let gap = 10.0 * DASH_GAP;
        let mut out = Vec::new();
        walk_pattern(
            &line,
            0.0,
            style,
            stroke,
            false,
            egui::Rect::EVERYTHING,
            &mut out,
        );
        let spans = dash_spans(&out);
        for (i, &(from, to)) in spans.iter().enumerate() {
            let start = i as f32 * (10.0 + gap);
            assert!(
                (from - start).abs() < 1e-3,
                "dash {i} at {from}, not {start}"
            );
            if to < 100.0 {
                assert!((to - from - 10.0).abs() < 1e-3, "dash {i}: {from}..{to}");
            }
        }
        assert_eq!(spans.len(), 7, "{spans:?}");

        let mut out = Vec::new();
        walk_pattern(
            &line,
            4.0,
            style,
            stroke,
            false,
            egui::Rect::EVERYTHING,
            &mut out,
        );
        let spans = dash_spans(&out);
        assert!((spans[0].0 - 0.0).abs() < 1e-3 && (spans[0].1 - 6.0).abs() < 1e-3);
        assert!((spans[1].0 - (6.0 + gap)).abs() < 1e-3, "{spans:?}");
    }

    /// Readings closer than a pixel on a flat line draw its dashes whole,
    /// each as one segment: in pieces they would be rounded away.
    #[test]
    fn a_flat_run_of_close_readings_keeps_its_dashes_whole() {
        let points: Vec<Pos2> = (0..=300).map(|i| Pos2::new(i as f32 * 0.3, 10.0)).collect();
        let line = join_flat_runs(&points);
        assert_eq!(line, [Pos2::new(0.0, 10.0), Pos2::new(90.0, 10.0)]);
        let style = LineStyle::Dashed { length: 10.0 };
        let mut out = Vec::new();
        let clip = Rect::from_min_max(Pos2::ZERO, Pos2::new(90.0, 20.0));
        let stroke = Stroke::new(1.5, Color32::WHITE);
        walk_pattern(&line, 0.0, style, stroke, false, clip, &mut out);
        let spans = dash_spans(&out);
        assert_eq!(spans.len(), 6, "{spans:?}");
        for (from, to) in &spans[..5] {
            assert!((to - from - 10.0).abs() < 0.01, "{spans:?}");
        }
        let step = [(0.0, 0.0), (1.0, 0.0), (1.0, 5.0), (2.0, 5.0)];
        let step = step.map(|(x, y)| Pos2::new(x, y));
        assert_eq!(join_flat_runs(&step), step, "a corner stays");
    }

    #[test]
    fn walk_pattern_places_dots_on_the_phase() {
        let line = [
            egui::pos2(0.0, 0.0),
            egui::pos2(12.0, 0.0),
            egui::pos2(30.0, 0.0),
        ];
        let stroke = egui::Stroke::new(1.5, egui::Color32::RED);
        let style = egui_plot::LineStyle::Dotted { spacing: 10.0 };
        let mut out = Vec::new();
        walk_pattern(
            &line,
            0.0,
            style,
            stroke,
            false,
            egui::Rect::EVERYTHING,
            &mut out,
        );
        assert_eq!(dot_xs(&out), [0.0, 10.0, 20.0, 30.0]);
        let mut out = Vec::new();
        walk_pattern(
            &line,
            7.0,
            style,
            stroke,
            false,
            egui::Rect::EVERYTHING,
            &mut out,
        );
        assert_eq!(dot_xs(&out), [3.0, 13.0, 23.0]);
        // A lone point, and none, draw without panicking.
        let mut out = Vec::new();
        walk_pattern(
            &line[..1],
            3.0,
            style,
            stroke,
            false,
            egui::Rect::EVERYTHING,
            &mut out,
        );
        walk_pattern(
            &[],
            3.0,
            style,
            stroke,
            false,
            egui::Rect::EVERYTHING,
            &mut out,
        );
        assert_eq!(out.len(), 1);
    }

    /// A stretch outside the clip only advances the pattern: what the clip
    /// shows is drawn as the full walk draws it. A repeated point, which a gap
    /// ending exactly on the period would divide by, draws nothing amiss.
    #[test]
    fn walk_pattern_skips_what_the_clip_hides() {
        let mut line: Vec<egui::Pos2> = (0..=20)
            .map(|i| egui::pos2(i as f32 * 10.0, (i % 3) as f32))
            .collect();
        line.insert(5, line[4]);
        let stroke = egui::Stroke::new(1.5, egui::Color32::RED);
        let clip = egui::Rect::from_min_max(egui::pos2(100.0, -10.0), egui::pos2(200.0, 10.0));
        for style in [
            egui_plot::LineStyle::Dashed { length: 10.0 },
            egui_plot::LineStyle::Dotted { spacing: 10.0 },
        ] {
            let (mut full, mut clipped) = (Vec::new(), Vec::new());
            walk_pattern(
                &line,
                3.0,
                style,
                stroke,
                false,
                egui::Rect::EVERYTHING,
                &mut full,
            );
            walk_pattern(&line, 3.0, style, stroke, false, clip, &mut clipped);
            // Past the stroke's cap: a dash ending on the clip's edge only
            // touches it.
            let shown =
                |shape: &egui::Shape| shape.visual_bounding_rect().max.x > 100.0 + stroke.width;
            let near = |a: &egui::Shape, b: &egui::Shape| {
                let (a, b) = (a.visual_bounding_rect(), b.visual_bounding_rect());
                (a.min - b.min).length() < 1e-3 && (a.max - b.max).length() < 1e-3
            };
            assert!(
                clipped.iter().all(|c| full.iter().any(|f| near(c, f))),
                "{style:?}"
            );
            assert!(
                full.iter()
                    .filter(|f| shown(f))
                    .all(|f| clipped.iter().any(|c| near(c, f))),
                "{style:?}"
            );
            assert!(clipped.len() < full.len(), "{style:?}");
        }
    }

    /// A stretch running millions of points off the clip, as an envelope's
    /// edge does under a spike just scrolled out of view, draws only what
    /// the clip shows.
    #[test]
    fn walk_pattern_walks_only_the_clipped_part_of_a_long_stretch() {
        let stroke = egui::Stroke::new(1.5, egui::Color32::RED);
        let clip = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(100.0, 400.0));
        for style in [
            egui_plot::LineStyle::Dashed { length: 5.0 },
            egui_plot::LineStyle::Dotted { spacing: 4.0 },
        ] {
            let period = period(style).unwrap();
            let bound = (f64::from(clip.height()) / period) as usize + 2;
            for line in [
                [egui::pos2(50.0, 200.0), egui::pos2(50.0, -1e7)],
                [egui::pos2(50.0, 1e7), egui::pos2(50.0, 200.0)],
                [egui::pos2(50.0, -1e7), egui::pos2(50.0, 1e7)],
            ] {
                let mut out = Vec::new();
                walk_pattern(&line, 1.0, style, stroke, false, clip, &mut out);
                assert!(
                    !out.is_empty() && out.len() <= bound,
                    "{style:?} {line:?}: {} shapes",
                    out.len()
                );
            }
        }
    }

    /// Where a stretch far past f32's whole points ends inside the clip, its
    /// dash ends and dots sit on the line at the pattern's phase.
    #[test]
    fn walk_pattern_places_a_far_stretch_s_pattern_exactly() {
        let stroke = egui::Stroke::new(1.5, egui::Color32::RED);
        let clip = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(100.0, 400.0));
        let (near, far) = (egui::pos2(50.25, 200.5), egui::pos2(50.75, -3.0e7));
        let phase0 = 1.3;
        for style in [
            egui_plot::LineStyle::Dashed { length: 5.0 },
            egui_plot::LineStyle::Dotted { spacing: 4.0 },
        ] {
            let period = period(style).unwrap();
            // A pattern event — a dash's start or end, a dot — lies on one of
            // these phases.
            let events: &[f64] = match style {
                egui_plot::LineStyle::Dashed { length } => &[0.0, f64::from(length)],
                _ => &[0.0],
            };
            for [a, b] in [[far, near], [near, far]] {
                let mut out = Vec::new();
                walk_pattern(&[a, b], phase0, style, stroke, false, clip, &mut out);
                let (ax, ay) = (f64::from(a.x), f64::from(a.y));
                let (dx, dy) = (f64::from(b.x) - ax, f64::from(b.y) - ay);
                let len = dx.hypot(dy);
                let points: Vec<egui::Pos2> = out
                    .iter()
                    .flat_map(|shape| match shape {
                        egui::Shape::LineSegment { points, .. } => points.to_vec(),
                        egui::Shape::Circle(c) => vec![c.center],
                        _ => panic!("{shape:?}"),
                    })
                    // Not the clip's edge or the near end, where a dash is cut.
                    .filter(|p| *p != near && p.y.abs() > 1e-2 && (p.y - 400.0).abs() > 1e-2)
                    .collect();
                assert!(points.len() > 20, "{style:?} {a:?}: {}", points.len());
                for p in points {
                    let (px, py) = (f64::from(p.x) - ax, f64::from(p.y) - ay);
                    let off_line = (px * dy - py * dx).abs() / len;
                    let phase = wrap(phase0 + (px * dx + py * dy) / len, period);
                    let off_phase = events
                        .iter()
                        .map(|e| (phase - e).abs().min(period - (phase - e).abs()))
                        .fold(f64::INFINITY, f64::min);
                    assert!(
                        off_line < 0.05 && off_phase < 0.05,
                        "{style:?} {a:?}: {p:?} {off_line} off the line, {off_phase} off the phase"
                    );
                }
            }
        }
    }

    /// Cutting a stretch at the clip leaves what shows, and the pattern
    /// carried on to the next stretch, as the whole walk has them.
    #[test]
    fn walk_pattern_keeps_the_phase_across_a_clipped_stretch() {
        // Down through the clip, back up through it, then along inside it.
        let line = [
            egui::pos2(50.0, -3017.3),
            egui::pos2(50.0, 2989.6),
            egui::pos2(70.0, -4003.1),
            egui::pos2(70.0, 50.0),
            egui::pos2(95.0, 60.0),
        ];
        let stroke = egui::Stroke::new(1.5, egui::Color32::RED);
        let clip = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(100.0, 100.0));
        let inside = clip.shrink(4.0);
        for style in [
            egui_plot::LineStyle::Dashed { length: 5.0 },
            egui_plot::LineStyle::Dotted { spacing: 4.0 },
        ] {
            let (mut full, mut clipped) = (Vec::new(), Vec::new());
            walk_pattern(
                &line,
                2.5,
                style,
                stroke,
                false,
                egui::Rect::EVERYTHING,
                &mut full,
            );
            walk_pattern(&line, 2.5, style, stroke, false, clip, &mut clipped);
            let shown = |shapes: &[egui::Shape]| -> Vec<egui::Rect> {
                shapes
                    .iter()
                    .map(egui::Shape::visual_bounding_rect)
                    .filter(|r| inside.contains_rect(*r))
                    .collect()
            };
            let (full, clipped) = (shown(&full), shown(&clipped));
            assert!(full.len() > 20, "{style:?}: {}", full.len());
            assert_eq!(full.len(), clipped.len(), "{style:?}");
            for (f, c) in full.iter().zip(&clipped) {
                assert!(
                    (f.min - c.min).length() < 1e-2 && (f.max - c.max).length() < 1e-2,
                    "{style:?}: {f:?} vs {c:?}"
                );
            }
        }
    }

    /// The anchors are whole buckets about 150 pt apart, and the slice starts a
    /// bucket before the one at or left of the view's edge.
    #[test]
    fn anchor_layout_reaches_past_the_anchor() {
        let (bucket, secs_per_pt) = (0.004, 0.01);
        let (anchor, draw_min) = anchor_layout(23.456, bucket, secs_per_pt);
        let buckets = anchor / bucket;
        assert!((buckets - buckets.round()).abs() < 1e-9, "{anchor}");
        assert!((150.0..151.0).contains(&(anchor / secs_per_pt)), "{anchor}");
        let k = (23.456 / anchor).floor();
        assert!((draw_min - (k * anchor - bucket)).abs() < 1e-12);
        assert!(draw_min < 23.456 - bucket && draw_min > 23.456 - anchor - bucket);
    }

    /// A straight polyline through `times` at `px_per_s`, rising `slope` px
    /// per second, shifted left by `offset` px.
    pub(in crate::graph) fn ramp(
        times: &[f64],
        px_per_s: f32,
        slope: f32,
        offset: f32,
    ) -> Vec<egui::Pos2> {
        times
            .iter()
            .map(|&t| egui::pos2(t as f32 * px_per_s - offset, t as f32 * slope))
            .collect()
    }

    /// With nothing remembered the pattern starts on the first point; the
    /// anchors on the line are remembered from it, and a later frame showing
    /// less of the line's start carries on from them.
    #[test]
    fn carry_starts_at_the_first_point_then_follows_its_anchors() {
        let key = PatternKey::Overlay("T1".into());
        let mut phases = DashPhases::default();
        let times: Vec<f64> = (0..=40).map(|i| f64::from(i) * 0.25).collect();
        let screen = ramp(&times, 30.0, 0.0, 0.0);
        let phase0 = phases.carry(&key, &times, &screen, 2.0, 16.0, false);
        assert_eq!(phase0, 0.0);
        // 60 px of line to the anchor at 2 s: 60 mod 16.
        let at2 = phases.phase_at(&key, 2.0).expect("remembered");
        assert!((at2 - 12.0).abs() < 1e-6, "{at2}");

        // The same line, 0.75 s later along: its first point is 22.5 px past
        // where the pattern began.
        let later = &times[3..];
        let phase0 = phases.carry(&key, later, &screen[3..], 2.0, 16.0, false);
        assert!(
            (phase0 - 22.5_f64.rem_euclid(16.0)).abs() < 1e-4,
            "{phase0}"
        );

        // A real segment start takes no notice of what is remembered.
        let phase0 = phases.carry(&key, later, &screen[3..], 2.0, 16.0, true);
        assert_eq!(phase0, 0.0);
    }

    /// A change of scale holds the pattern at the leftmost anchor; a frame run
    /// twice, as egui does when asked to discard one, leaves the table as it
    /// was; a line with no finite position remembers nothing.
    #[test]
    fn carry_holds_the_leftmost_anchor_and_is_idempotent() {
        let key = PatternKey::EnvelopeMax;
        let mut phases = DashPhases::default();
        let times: Vec<f64> = (0..=40).map(|i| 0.5 + f64::from(i) * 0.25).collect();
        let flat = ramp(&times, 30.0, 0.0, 0.0);
        phases.carry(&key, &times, &flat, 2.0, 16.0, false);
        let (at2, at4) = (phases.phase_at(&key, 2.0), phases.phase_at(&key, 4.0));

        let steep = ramp(&times, 30.0, 40.0, 0.0);
        let first = phases.carry(&key, &times, &steep, 2.0, 16.0, false);
        assert_eq!(
            phases.phase_at(&key, 2.0),
            at2,
            "held at the leftmost anchor"
        );
        assert_ne!(phases.phase_at(&key, 4.0), at4, "re-phased right of it");
        let again = phases.carry(&key, &times, &steep, 2.0, 16.0, false);
        assert_eq!(first, again);
        assert_eq!(phases.phase_at(&key, 4.0).map(f64::to_bits), {
            phases.carry(&key, &times, &steep, 2.0, 16.0, false);
            phases.phase_at(&key, 4.0).map(f64::to_bits)
        });

        let other = PatternKey::EnvelopeMin;
        let mut lost = steep.clone();
        lost[5].y = f32::NAN;
        assert_eq!(phases.carry(&other, &times, &lost, 2.0, 16.0, false), 0.0);
        assert_eq!(phases.phase_at(&other, 2.0), None);
    }

    /// A new anchor spacing, after a zoom or a resize, takes the old one's
    /// anchors on the segment with it, all but the reference it starts from:
    /// none is left to take over later with a phase from the old scale.
    #[test]
    fn carry_drops_the_anchors_of_an_old_spacing() {
        let key = PatternKey::EnvelopeMax;
        let mut phases = DashPhases::default();
        let times: Vec<f64> = (0..=40).map(|i| 0.5 + f64::from(i) * 0.25).collect();
        phases.carry(
            &key,
            &times,
            &ramp(&times, 30.0, 0.0, 0.0),
            2.0,
            16.0,
            false,
        );
        let at2 = phases.phase_at(&key, 2.0);
        phases.carry(
            &key,
            &times,
            &ramp(&times, 20.0, 0.0, 0.0),
            3.0,
            16.0,
            false,
        );
        assert_eq!(phases.phase_at(&key, 2.0), at2, "the reference stays");
        for gone in [4.0, 8.0, 10.0] {
            assert_eq!(phases.phase_at(&key, gone), None, "{gone}");
        }
        for kept in [3.0, 6.0, 9.0] {
            assert!(phases.phase_at(&key, kept).is_some(), "{kept}");
        }
    }
}
