//! What the plot says to a screen reader: the label that sums it up, and
//! what a jump landed on, said as it lands.

use dmm_lib::text::TextKind;
use dmm_shared::l10n::Localizer;
use dmm_shared::tr;
use eframe::egui::{self, Ui};

use super::axes;
use super::jump::{Glow, Target};
use super::{GapKind, Graph};

impl Graph {
    /// Set an AccessKit label on the plot that summarizes current state so
    /// screen readers have a text alternative to the pixels. Throttled: the
    /// label is only re-formatted when the underlying state changes.
    pub(super) fn update_plot_a11y_label(
        &mut self,
        ui: &Ui,
        l10n: &Localizer,
        plot_id: egui::Id,
        y_min: f64,
        y_max: f64,
        markers_in_view: usize,
    ) {
        use std::hash::{Hash, Hasher};
        let last_value = self.history.back().map(|p| p.value);
        let spoken_histogram = self.histogram.as_ref().map_or("", |b| b.spoken.as_str());
        // Only the traces actually drawn are spoken: a sub-value the user
        // switched off is not on screen, so announcing it would describe a
        // graph that isn't there.
        // Each with its unit when it is on a right axis of its own.
        let shown_labels: Vec<(&str, Option<&str>)> = self
            .shown_overlays()
            .map(|(_, o)| {
                let own_axis = o.unit != self.current_unit;
                (o.label.as_str(), own_axis.then_some(o.unit.as_str()))
            })
            .collect();
        let sig = {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            self.time_window_secs.to_bits().hash(&mut h);
            // Quantize y bounds before hashing. Otherwise sub-pixel jitter
            // from animated auto-fit (and last-bit f64 noise from plot
            // transforms) busts the cache every frame, defeating the
            // throttle and forcing a fresh format! per render.
            quantize_for_hash(y_min).hash(&mut h);
            quantize_for_hash(y_max).hash(&mut h);
            self.history.len().hash(&mut h);
            // The words are the language's.
            l10n.language().id.hash(&mut h);
            self.live.hash(&mut h);
            last_value.map(f64::to_bits).hash(&mut h);
            self.current_unit.hash(&mut h);
            // Which series is plotted, and what is drawn beside it, are both
            // spoken below — so both have to bust the cache.
            self.current_series.as_deref().unwrap_or("").hash(&mut h);
            self.main_label.hash(&mut h);
            shown_labels.hash(&mut h);
            // What an empty plot says, in place of a last reading.
            self.empty_spoken(l10n).hash(&mut h);
            // Mode + display_raw drive the spoken last-reading; if either
            // changes (e.g. mode switch during paused playback) the label
            // must follow.
            self.current_mode.as_deref().unwrap_or("").hash(&mut h);
            self.last_display_raw.as_deref().unwrap_or("").hash(&mut h);
            // The over-range state is announced below, so it has to bust the
            // cache — otherwise the band appears with no spoken counterpart.
            self.breaks.kind.is_some().hash(&mut h);
            markers_in_view.hash(&mut h);
            spoken_histogram.hash(&mut h);
            h.finish()
        };
        if sig != self.a11y_label_sig {
            let also = if shown_labels.is_empty() {
                String::new()
            } else {
                let named: Vec<String> = shown_labels
                    .iter()
                    .map(|&(label, unit)| {
                        let label = self.series_text(l10n, label);
                        match unit {
                            Some(unit) => tr!(
                                l10n,
                                "graph-plot-a11y-also-axis",
                                series = label,
                                unit = crate::display::spoken_unit(l10n, unit, "")
                            )
                            .into_owned(),
                            None => label.into_owned(),
                        }
                    })
                    .collect();
                let separator = tr!(l10n, "graph-plot-a11y-also-separator");
                tr!(
                    l10n,
                    "graph-plot-a11y-also",
                    series = named.join(&*separator)
                )
                .into_owned()
            };
            self.a11y_label_sig = sig;
            let unit = if self.current_unit.is_empty() {
                ""
            } else {
                &self.current_unit
            };
            let state = tr!(
                l10n,
                "graph-plot-a11y-state",
                state = if self.live { "live" } else { "paused" }
            );
            // Prefer the meter's own raw display string for the spoken
            // reading — it already encodes range/scale (e.g. "  1.234"
            // for a 22 V range vs " 12.34" for a 220 V range), so AT
            // users hear what sighted users see. Fall back to the f64
            // value only if the protocol doesn't provide display_raw.
            let reading = match (self.last_display_raw.as_deref(), last_value) {
                // Over range is the present state, so it outranks the last
                // plotted value — which is stale by definition while the
                // meter has nothing to measure. The band is otherwise a
                // purely visual cue.
                _ if self.breaks.overloaded() => tr!(l10n, "graph-plot-a11y-over-range"),
                // Units by name, as the reading says them.
                (Some(raw), _) => tr!(
                    l10n,
                    "graph-plot-a11y-reading",
                    value = crate::display::spoken_amount(l10n, raw.trim(), unit)
                ),
                (None, Some(v)) => {
                    let value = format!("{v:.prec$}", prec = self.decimals(true));
                    let value = crate::display::spoken_amount(l10n, &value, unit);
                    tr!(l10n, "graph-plot-a11y-reading", value = value)
                }
                (None, None) => self
                    .empty_spoken(l10n)
                    .unwrap_or_else(|| tr!(l10n, "graph-plot-a11y-no-data")),
            };
            // The plot draws several traces at once for a multi-display
            // meter, and which one the axis belongs to is otherwise purely
            // visual — the sample on its **Plot:** chip.
            let series = match (self.current_series.as_deref(), self.main_label) {
                (Some(series), _) => Some(l10n.label(TextKind::Aux, series)),
                (None, Some(label)) => Some(l10n.main_label(label)),
                (None, None) => None,
            };
            let title = match series {
                Some(series) => tr!(l10n, "graph-plot-a11y-title-series", series = series),
                None => tr!(l10n, "graph-plot-a11y-title"),
            };
            let markers = match markers_in_view {
                0 => String::new(),
                n => tr!(l10n, "graph-plot-a11y-markers", count = n).into_owned(),
            };
            // Whole seconds, as the window is written: `{:.0}`'s rounding.
            let seconds = format!("{:.0}", self.time_window_secs)
                .parse::<i64>()
                .unwrap_or(0);
            let window = tr!(l10n, "graph-plot-a11y-window", seconds = seconds);
            // In the prefix the axis is written in.
            let prefix = axes::axis_prefix(unit, y_min, y_max);
            let (y_min, _) = axes::in_prefix(prefix.as_ref(), unit, y_min);
            let (y_max, axis_unit) = axes::in_prefix(prefix.as_ref(), unit, y_max);
            let y_axis = tr!(
                l10n,
                "graph-plot-a11y-y-axis",
                min = format!("{y_min:.3}"),
                max = crate::display::spoken_amount(l10n, &format!("{y_max:.3}"), axis_unit)
            );
            let samples = tr!(l10n, "graph-plot-a11y-samples", count = self.history.len());
            let sentences = [
                &*title,
                &*window,
                &*y_axis,
                &*samples,
                &also,
                &markers,
                spoken_histogram,
                &*state,
                &*reading,
            ];
            let separator = tr!(l10n, "graph-plot-a11y-separator");
            self.a11y_label = sentences
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(&*separator);
        }
        crate::a11y::set_accessible_label(ui, plot_id, &self.a11y_label);
    }
}

/// Quantize a `f64` to ~3 decimal digits before hashing so animated plot
/// transforms (which produce sub-pixel jitter on the y bounds) don't
/// invalidate label caches every frame. Returns an `i64` so the result is
/// `Hash`-stable and not affected by `f64::NaN` weirdness.
pub(super) fn quantize_for_hash(v: f64) -> i64 {
    if v.is_nan() {
        i64::MIN
    } else {
        (v * 1000.0).round() as i64
    }
}

/// Say what a jump landed on to a screen reader, which the emphasis on the
/// plot does not reach: a live label at the plot's corner, there while the
/// emphasis shows. A node that appears is said once.
pub(super) fn speak_landing(
    ui: &Ui,
    l10n: &Localizer,
    body: egui::Rect,
    glow: Glow,
    in_view: &[(f64, &crate::markers::Marker)],
) {
    let text = match glow.target {
        Target::Marker(number) => {
            let note = in_view
                .iter()
                .find(|(_, marker)| marker.number == number)
                .map_or("", |(_, marker)| marker.note.as_str());
            if note.is_empty() {
                tr!(l10n, "graph-landed-marker", number = number)
            } else {
                tr!(
                    l10n,
                    "graph-landed-marker-note",
                    number = number,
                    note = note
                )
            }
        }
        Target::Gap(GapKind::NoData) => tr!(l10n, "graph-landed-gap"),
        Target::Gap(GapKind::Overload) => tr!(l10n, "graph-landed-overload"),
        Target::Crossing { rising: true, .. } => tr!(l10n, "graph-landed-trigger-rising"),
        Target::Crossing { rising: false, .. } => tr!(l10n, "graph-landed-trigger-falling"),
        Target::Cursor(cursor) => tr!(l10n, "graph-landed-cursor", cursor = cursor.name()),
    };
    // A node per landing: two triggers or gaps in a row read the same, and
    // a live region whose text does not change says nothing the second
    // time.
    let id = ui.scope_id().with(("graph_landing", glow.t.to_bits()));
    let rect = egui::Rect::from_min_size(body.min, egui::Vec2::splat(1.0));
    ui.interact(rect, id, egui::Sense::hover());
    ui.ctx().accesskit_node_builder(id, |node| {
        node.set_role(egui::accesskit::Role::Label);
        node.set_value(&*text);
        node.set_live(egui::accesskit::Live::Polite);
    });
}
