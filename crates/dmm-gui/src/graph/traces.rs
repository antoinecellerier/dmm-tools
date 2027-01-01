//! What the main plot draws of the readings in view, kept from one frame to
//! the next: each line cut into segments where it breaks, and thinned to the
//! points worth drawing.
//!
//! Working it out is a pass over every reading in view for each line, its
//! thinning, the Y range and the crossings: tens of milliseconds over a
//! day's file looked at whole. Most frames draw the same readings as the one
//! before — the pointer moves, a tooltip shows, the meter is paused — so it
//! is worked out again only when a reading came or left, or the view moved.

use std::time::Instant;

use super::plotted::OverlaySeries;
use super::{GapKind, Graph};

/// What [`Traces`] are worked out from: the readings kept, the view, and the
/// settings that choose what is drawn of them.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct TracesKey {
    /// [`Graph::revision`]: the readings kept, and all that goes with them.
    pub(super) revision: u64,
    pub(super) view: (f64, f64),
    /// The span of session time each drawn line keeps a few points of.
    pub(super) bucket: f64,
    /// Where the patterned lines start, left of the view (`pattern.rs`).
    pub(super) draw_min: f64,
    /// The sub-value traces drawn, by index: those switched on whose unit
    /// has an axis.
    pub(super) shown: Vec<usize>,
    /// The Y range is the user's, not the readings'.
    pub(super) fixed_y: bool,
    /// The envelope's window in seconds, while it is shown.
    pub(super) envelope: Option<f64>,
    /// The values whose crossings are marked.
    pub(super) thresholds: Vec<f64>,
}

/// The drawn traces, and the figures read off the same readings.
///
/// Lines come twice: their readings, which the hover answers from, and the
/// few of them worth drawing (`thin_for_drawing`).
#[derive(Debug, PartialEq)]
pub(super) struct Traces {
    pub(super) key: TracesKey,
    /// The plotted series' segments over the view, and the gaps between them.
    pub(super) segments: Vec<Vec<[f64; 2]>>,
    pub(super) gaps: Vec<(f64, f64, GapKind)>,
    /// The segments as drawn: thinned, and as steps for levels.
    pub(super) drawn: Vec<Vec<[f64; 2]>>,
    pub(super) overlays: Vec<DrawnOverlay>,
    /// The min/max envelope's two edges as drawn, its minima then its
    /// maxima, when it is shown.
    pub(super) envelope: Option<Envelope>,
    /// Where the data crosses the reference lines.
    pub(super) crossings: Vec<[f64; 2]>,
    /// The Y range that frames the readings in view; `None` with none there,
    /// or under a fixed range.
    pub(super) auto_y: Option<(f64, f64)>,
    /// What each right axis has to frame: [`Graph::fitted_targets`].
    pub(super) targets: Vec<(String, (f64, f64))>,
}

/// The min/max envelope's two edges: its minima, then its maxima.
type Envelope = (Vec<[f64; 2]>, Vec<[f64; 2]>);

/// Segments (contiguous runs of [time, value] points) paired with the gaps
/// between them: (start_time, end_time, why).
pub(super) type SegmentsAndGaps = (Vec<Vec<[f64; 2]>>, Vec<(f64, f64, GapKind)>);

/// One sub-value trace ready to draw: (overlay index, name, segments).
///
/// The index — not a colour — because it is what both the trace and the
/// sample on its chip derive their colour and line style from, so the two
/// cannot drift.
pub(super) type OverlayTrace = (usize, String, Vec<Vec<[f64; 2]>>);

/// One sub-value trace: its readings, and its segments as drawn.
#[derive(Debug, PartialEq)]
pub(super) struct DrawnOverlay {
    pub(super) trace: OverlayTrace,
    pub(super) thinned: Vec<Vec<[f64; 2]>>,
}

impl Graph {
    /// Note that the readings kept, or anything told of them, changed: what
    /// [`Traces`] hold is worked out again. Called by every method that
    /// takes a reading in, drops one or re-expresses them.
    pub(super) fn touch(&mut self) {
        self.revision += 1;
    }

    /// The traces of `key`: the last frame's while nothing they are worked
    /// out from has changed. Taken out of the graph; the caller puts them
    /// back in [`Graph::traces`] once the frame is drawn.
    pub(super) fn take_traces(&mut self, key: TracesKey) -> Traces {
        match self.traces.take() {
            Some(kept) if kept.key == key => {
                // Every test that draws two frames checks that nothing
                // changed the readings without a `touch`; not in release,
                // which the tests that time a frame run in.
                #[cfg(all(test, debug_assertions))]
                {
                    let now = self.build_traces(key);
                    if kept != now {
                        // As text, where a NaN equals itself.
                        let (kept, now) = (format!("{kept:?}"), format!("{now:?}"));
                        assert_eq!(kept, now, "a kept trace is stale");
                    }
                }
                kept
            }
            _ => self.build_traces(key),
        }
    }

    pub(super) fn build_traces(&self, key: TracesKey) -> Traces {
        let (view_min, view_max) = key.view;
        let thin = |points: &[[f64; 2]]| thin_for_drawing(points, key.bucket);
        // The visible slice only, plus one point on each side so line
        // segments at the view edges render correctly and aren't clipped to
        // nothing.
        let (start, end) = self.visible_index_range(view_min, view_max);
        let (segments, gaps) = self
            .build_segments_for_range(start.saturating_sub(1), (end + 1).min(self.history.len()));
        let drawn = segments
            .iter()
            .map(|s| {
                if self.levels {
                    stepped(&thin(s))
                } else {
                    thin(s)
                }
            })
            .collect();
        let overlays = self
            .visible_overlay_traces(key.draw_min, view_max)
            .into_iter()
            .map(|trace| DrawnOverlay {
                thinned: trace.2.iter().map(|s| thin(s)).collect(),
                trace,
            })
            .collect();
        Traces {
            drawn,
            overlays,
            envelope: key
                .envelope
                .map(|window| self.build_envelope(key.draw_min, view_max, window))
                .filter(|(min, _)| !min.is_empty())
                .map(|(min, max)| (thin(&min), thin(&max))),
            crossings: if key.thresholds.is_empty() {
                Vec::new()
            } else {
                self.find_crossings(&key.thresholds, view_min, view_max)
            },
            auto_y: if key.fixed_y {
                None
            } else {
                self.y_range_for_view_auto(view_min, view_max, true)
            },
            targets: self.fitted_targets(&self.drawn_units(), view_min, view_max),
            segments,
            gaps,
            key,
        }
    }

    /// The sub-value traces actually drawn over `[x_min, x_max]`.
    ///
    /// Leaves out the ones the user switched off, and the ones with no points
    /// in this window.
    pub(super) fn visible_overlay_traces(&self, x_min: f64, x_max: f64) -> Vec<OverlayTrace> {
        self.shown_overlays()
            .filter_map(|(k, o)| {
                let segments = self.build_overlay_segments_for_range(o, x_min, x_max);
                (!segments.is_empty()).then(|| (k, o.label.clone(), segments))
            })
            .collect()
    }

    /// Build segment and gap data for a slice of history, suitable for
    /// passing to egui_plot. Only the points in `[start, end)` are visited.
    pub(super) fn build_segments_for_range(&self, start: usize, end: usize) -> SegmentsAndGaps {
        let mut segments: Vec<Vec<[f64; 2]>> = Vec::new();
        let mut gaps: Vec<(f64, f64, GapKind)> = Vec::new();
        // Room for an unbroken trace, as most are: growing to half a million
        // points copies them several times over.
        let mut current_segment: Vec<[f64; 2]> = Vec::with_capacity(end.saturating_sub(start));
        // Only the trace's first point looks back past the slice: to the
        // over-range reading it opened on, if it did.
        let mut prev_time: Option<Instant> = if start == 0 {
            self.time_before(0)
        } else {
            None
        };

        for i in start..end {
            let point = &self.history[i];
            let t = self.elapsed_secs(point.time);

            if let Some(prev) = prev_time
                && let Some(kind) = self.breaks_before(prev, point)
            {
                // Through the same helper the minimap's level appends with,
                // so the plot's bands and the strip's cannot come to describe
                // one interruption differently.
                gaps.extend(self.gap_entries(prev, point, kind).into_iter().flatten());
                if !current_segment.is_empty() {
                    segments.push(std::mem::take(&mut current_segment));
                }
            }

            current_segment.push([t, point.value]);
            prev_time = Some(point.time);
        }

        if !current_segment.is_empty() {
            segments.push(current_segment);
        }

        (segments, gaps)
    }

    /// Build the drawable segments of one overlay whose points fall within
    /// `[x_min, x_max]`, plus one point either side so a line reaching the
    /// edge of the view is not clipped to nothing.
    ///
    /// Deliberately separate from `build_segments_for_range` rather than
    /// generalising it: that one also derives the gap ranges the bands and
    /// dropout markers are drawn from, and its data-loss split is subtle and
    /// tested. Overlays draw no bands and no markers. Their points keep their
    /// own times, so they break on their own: at a point with no value (over
    /// range, or a lost link) and across a silence longer than the gap
    /// threshold, as the plotted series does. Where the plotted series is over
    /// range says nothing about a sub-value beside it.
    fn build_overlay_segments_for_range(
        &self,
        o: &OverlaySeries,
        x_min: f64,
        x_max: f64,
    ) -> Vec<Vec<[f64; 2]>> {
        let (start, end) = self.time_index_range(&o.points, |p| p.time, x_min, x_max);
        let start = start.saturating_sub(1);
        let end = (end + 1).min(o.points.len());
        let mut segments: Vec<Vec<[f64; 2]>> = Vec::new();
        let mut current: Vec<[f64; 2]> = Vec::with_capacity(end.saturating_sub(start));
        let mut prev_time: Option<Instant> = None;

        for &point in o.points.range(start..end) {
            if let Some(prev) = prev_time
                && self.silent_between(prev, point.time)
                && !current.is_empty()
            {
                segments.push(std::mem::take(&mut current));
            }
            prev_time = Some(point.time);

            match point.value {
                Some(v) => current.push([self.elapsed_secs(point.time), v]),
                None if !current.is_empty() => segments.push(std::mem::take(&mut current)),
                None => {}
            }
        }

        if !current.is_empty() {
            segments.push(current);
        }
        segments
    }

    /// Full-history segments, through the same builder the minimap caches.
    #[cfg(test)]
    pub(super) fn all_segments(&self) -> Vec<Vec<[f64; 2]>> {
        self.build_segments_for_range(0, self.history.len()).0
    }

    /// Gap ranges across the whole history, through the same builder the main
    /// graph renders from — so these tests exercise the path that actually
    /// draws the gap markers.
    #[cfg(test)]
    pub(crate) fn visible_gaps(&self) -> Vec<(f64, f64, GapKind)> {
        self.build_segments_for_range(0, self.history.len()).1
    }

    /// Full-history segments of one overlay, through the same builder the
    /// main graph renders from.
    #[cfg(test)]
    pub(super) fn overlay_segments(&self, label: &str) -> Vec<Vec<[f64; 2]>> {
        self.build_overlay_segments_for_range(self.overlay(label), f64::NEG_INFINITY, f64::INFINITY)
    }
}

/// The points of one line worth drawing: each `bucket_secs` span of session
/// time keeps its first, lowest, highest and last point, in time order.
///
/// A zoomed-out window holds tens of samples per pixel, and past a few all
/// that shows is how far the line reaches in each column, so the points
/// drawn follow the plot's width rather than the window's. A span holding
/// one sample keeps it, so a sparse window draws exactly as before.
///
/// Buckets are cut from the graph origin, as the minimap's are, never from
/// the view's edge: in live view that edge moves with every sample, and
/// screen-column buckets would change members each frame and flicker.
///
/// Input is in time order, as the segment builders produce it.
pub(super) fn thin_for_drawing(points: &[[f64; 2]], bucket_secs: f64) -> Vec<[f64; 2]> {
    let bucket = |x: f64| (x / bucket_secs).floor();
    let mut out = Vec::new();
    let mut i = 0;
    while i < points.len() {
        let key = bucket(points[i][0]);
        let first = i;
        let (mut lo, mut hi) = (i, i);
        while i < points.len() && bucket(points[i][0]) == key {
            if points[i][1] < points[lo][1] {
                lo = i;
            }
            if points[i][1] > points[hi][1] {
                hi = i;
            }
            i += 1;
        }
        let mut kept = [first, lo, hi, i - 1];
        kept.sort_unstable();
        let mut last = None;
        for k in kept {
            if last != Some(k) {
                out.push(points[k]);
                last = Some(k);
            }
        }
    }
    out
}

/// A trace of levels drawn as steps: each level held until the next reading,
/// then a riser. A slope between two readings would draw levels in between
/// that the meter never showed.
pub(super) fn stepped(points: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut out: Vec<[f64; 2]> = Vec::with_capacity(points.len() * 2);
    for p in points {
        if let Some(&[_, held]) = out.last()
            && held != p[1]
        {
            out.push([p[0], held]);
        }
        out.push(*p);
    }
    out
}
