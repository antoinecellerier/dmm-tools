//! What the main plot draws of the readings in view, kept from one frame to
//! the next.
//!
//! Working it out is a pass over every reading in view for each line, its
//! thinning, the Y range and the crossings: tens of milliseconds over a
//! day's file looked at whole. Most frames draw the same readings as the one
//! before — the pointer moves, a tooltip shows, the meter is paused — so it
//! is worked out again only when a reading came or left, or the view moved.

use super::render::{OverlayTrace, stepped, thin_for_drawing};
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
                // changed the readings without a `touch`. As text, where a
                // NaN equals itself; not in release, which the tests that
                // time a frame run in.
                #[cfg(all(test, debug_assertions))]
                assert_eq!(
                    format!("{kept:?}"),
                    format!("{:?}", self.build_traces(key)),
                    "a kept trace is stale"
                );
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
}
