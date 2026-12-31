//! Where the plotted series is interrupted and why: the interruption it is
//! in between its last point and its next, which the next point records as
//! the break before it, and what the recorded ones draw.

use std::time::Instant;

use super::Graph;
use super::plotted::DataPoint;

/// Why the trace is interrupted over a stretch of time.
///
/// The distinction is user-visible: an overload is the meter reporting a
/// condition, while a data gap is the absence of any report at all. They are
/// drawn differently — see `MainFrame::draw_behind_trace` and
/// `MainFrame::draw_over_trace` in `main_plot.rs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GapKind {
    /// No samples arrived: disconnect, pause, or a sample interval longer
    /// than the gap threshold.
    NoData,
    /// The meter reported over-range. Carries no plottable value, but is a
    /// measurement, not a dropout.
    Overload,
}

/// Whether the plotted series is interrupted since its last point, and why,
/// plus the over-range readings counted since the trace began. Restarting
/// the trace starts this over: an open break belongs to the trace that
/// ended. The new one's first point breaks only from an over-range reading
/// the trace opened on (`Graph::push_break`).
#[derive(Debug, Default)]
pub(super) struct Breaks {
    /// A non-plottable sample arrived since the last plotted point, so the
    /// next one starts a new segment. Time-based gap detection can't see
    /// this: an over-range excursion shorter than the threshold leaves no
    /// time hole.
    pub(super) kind: Option<GapKind>,
    /// A genuine dropout happened during the open interruption: the link
    /// went down, or acquisition was stopped. Distinct from the meter simply
    /// not sending — see `Graph::push_data_loss`.
    pub(super) data_loss: bool,
    /// The newest overload sample's time: where the over-range band ends.
    pub(super) last_overload: Option<Instant>,
    /// The newest sample's time, an overload or a word shown instead of a
    /// reading.
    ///
    /// These carry a timestamp like any other; they just have no plottable
    /// value. Keeping the newest one lets the live view follow the present
    /// while the meter sends them, instead of freezing at the last plotted
    /// point.
    pub(super) heard_until: Option<Instant>,
    /// The first overload sample's time, in a break that began with a word
    /// shown instead of a reading: where the band starts.
    pub(super) band_from: Option<Instant>,
    /// Over-range readings since the trace began — not since the break
    /// opened — for the next point's `overloads_before`.
    pub(super) overloads: u64,
}

impl Breaks {
    /// Whether the series is over range now.
    pub(super) fn overloaded(&self) -> bool {
        self.kind == Some(GapKind::Overload)
    }

    /// Break before the next point for want of data, unless it breaks
    /// already.
    pub(super) fn gap(&mut self) {
        if self.kind.is_none() {
            self.kind = Some(GapKind::NoData);
        }
    }

    /// An overload sample arrived at `t`: see `Graph::push_break`.
    pub(super) fn overload(&mut self, t: Instant) {
        // Updated on every overload sample, not just the first: they close
        // the band and advance the live view for as long as the meter stays
        // over range.
        self.last_overload = Some(t);
        self.heard_until = Some(t);
        self.overloads += 1;
        match self.kind {
            None => self.kind = Some(GapKind::Overload),
            // In a gap for want of data only `mark_data_loss` marks a loss
            // (`no_reading` does only while over range), so without one this
            // gap is the word's.
            Some(GapKind::NoData) if !self.data_loss => {
                self.kind = Some(GapKind::Overload);
                self.band_from = Some(t);
            }
            Some(_) => {}
        }
    }

    /// Drop the interruption in progress, keeping the over-range count: a
    /// trace with no point yet opens on an overload, and a word or a lost
    /// link before it has nothing to break from.
    pub(super) fn forget_interruption(&mut self) {
        self.kind = None;
        self.data_loss = false;
        self.band_from = None;
    }

    /// A word shown instead of a reading arrived at `t`: see
    /// `Graph::push_no_reading`.
    pub(super) fn no_reading(&mut self, t: Instant) {
        self.heard_until = Some(t);
        if self.overloaded() {
            self.data_loss = true;
            return;
        }
        self.kind = Some(GapKind::NoData);
    }

    /// Data was genuinely lost: see `Graph::push_data_loss`.
    pub(super) fn mark_data_loss(&mut self) {
        self.data_loss = true;
        self.gap();
    }

    /// The plotted point at `time`, carrying the break it ends, which closes.
    pub(super) fn point(&mut self, time: Instant, value: f64) -> DataPoint {
        let band_from = self.band_from.take();
        let last_overload = self.last_overload.take();
        self.heard_until = None;
        DataPoint {
            time,
            value,
            break_before: self.kind.take(),
            break_last_sample: band_from.or(last_overload),
            break_had_data_loss: std::mem::take(&mut self.data_loss),
            break_band_late: band_from.is_some(),
            overloads_before: self.overloads,
        }
    }
}

impl Graph {
    /// What the history's point `i` follows on from: the point before it,
    /// or, before the trace's first, the over-range reading it opened on.
    /// The one rule the plot, the minimap's level and its appends share.
    pub(super) fn time_before(&self, i: usize) -> Option<Instant> {
        match i.checked_sub(1) {
            Some(prev) => self.history.get(prev).map(|p| p.time),
            None => self.lead_in,
        }
    }

    /// Why the line breaks between `prev` and `point`, or `None` if it
    /// doesn't. A recorded break wins over the silence test: an overload
    /// that lasted less than the gap threshold is still an overload, not a
    /// dropout.
    pub(super) fn breaks_before(&self, prev: Instant, point: &DataPoint) -> Option<GapKind> {
        if let Some(kind) = point.break_before {
            return Some(kind);
        }
        self.silent_between(prev, point.time)
            .then_some(GapKind::NoData)
    }

    /// The band(s) one interruption draws, between `prev` and `point`.
    ///
    /// An interruption can be two things end to end: a stretch the meter
    /// reported on, then a stretch it didn't. Losing the link mid-overload is
    /// exactly that, and folding the silence into the band would claim the
    /// meter was over range for a period it never reported at all.
    ///
    /// Shared by the main graph's segment builder and the minimap level's
    /// per-sample append, so the two cannot come to different conclusions
    /// about the same interruption.
    pub(super) fn gap_entries(
        &self,
        prev: Instant,
        point: &DataPoint,
        kind: GapKind,
    ) -> [Option<(f64, f64, GapKind)>; 2] {
        let start = self.elapsed_secs(prev);
        let end = self.elapsed_secs(point.time);
        match (kind, point.break_last_sample) {
            // A word shown instead of a reading, then over range.
            (GapKind::Overload, Some(first)) if point.break_band_late => {
                let band_from = self.elapsed_secs(first);
                [
                    Some((start, band_from, GapKind::NoData)),
                    Some((band_from, end, GapKind::Overload)),
                ]
            }
            (GapKind::Overload, Some(last)) if point.break_had_data_loss => {
                let heard_until = self.elapsed_secs(last);
                [
                    Some((start, heard_until, GapKind::Overload)),
                    Some((heard_until, end, GapKind::NoData)),
                ]
            }
            _ => [Some((start, end, kind)), None],
        }
    }
}
