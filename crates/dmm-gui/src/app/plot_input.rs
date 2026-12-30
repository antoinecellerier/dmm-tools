//! Reducing one measurement to what the graph should plot: which series is
//! drawn, in which unit, and the other series kept beside it.

use dmm_lib::measurement::{MainLabel, MeasuredValue, Measurement};

use crate::graph::{InFrame, MAIN_SERIES, PastOf};

/// What a frame holds for the plotted series.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Plotted {
    /// A value to plot.
    Point(f64),
    /// Over range: the trace breaks through an over-range band.
    OverRange,
    /// The meter shows a word instead of a reading
    /// ([`MeasuredValue::NoReading`]): the trace breaks through a gap.
    NoReading,
    /// Nothing for the plotted series in this frame, only the sub-values
    /// beside it: the trace is left as it is.
    Absent,
}

/// One measurement reduced to what the graph should plot.
///
/// The graph never sees `dmm_lib` measurement types; this is where the
/// selected series and the ones kept beside it are picked out.
pub(super) struct PlotInput<'a> {
    pub plotted: Plotted,
    /// The plotted series is an NCV level rather than a quantity.
    pub levels: bool,
    /// Unit of the plotted series — the meter's, or the sub-value's own.
    pub unit: &'a str,
    pub display_raw: Option<&'a str>,
    /// Label of the plotted sub-value, or `None` for the main reading.
    pub series: Option<&'a str>,
    /// The frame's other series, as (label, unit, value): drawn beside it, on
    /// its axis or, in another unit, on one of their own.
    pub overlays: Vec<(&'a str, &'a str, Option<f64>)>,
}

/// What a measured value contributes to the plotted series.
fn plotted_value(v: &MeasuredValue) -> Plotted {
    match v {
        MeasuredValue::Normal(v) => Plotted::Point(*v),
        // The bars lit, on an axis of their own: NCV is a mode, so the graph
        // restarts on entering it.
        MeasuredValue::NcvLevel(l) => Plotted::Point(f64::from(*l)),
        MeasuredValue::Overload => Plotted::OverRange,
        MeasuredValue::NoReading(_) => Plotted::NoReading,
        // No number to plot, whatever the graph shows beside it.
        MeasuredValue::Verdict { .. } | MeasuredValue::Absent => Plotted::Absent,
    }
}

/// Whether a value is an NCV level: plotted as the whole number it is, and
/// spoken as that number rather than the meter's display text, which is the
/// bars ("- -").
fn is_level(v: &MeasuredValue) -> bool {
    matches!(v, MeasuredValue::NcvLevel(_))
}

/// What a measured value contributes to a trace drawn beside the plotted
/// series: `Some(Some(v))` for a reading, `Some(None)` for an over-range one
/// or a word the meter shows instead of a reading (a break in that trace),
/// `None` for something with no place on a value axis, such as a verdict, or
/// no value at all.
fn overlay_value(v: &MeasuredValue) -> Option<Option<f64>> {
    match v {
        MeasuredValue::Normal(v) => Some(Some(*v)),
        MeasuredValue::Overload | MeasuredValue::NoReading(_) => Some(None),
        MeasuredValue::NcvLevel(_) | MeasuredValue::Verdict { .. } | MeasuredValue::Absent => None,
    }
}

/// Decide what the graph plots for this measurement, given the toolbar's
/// series selection as (label, unit) and the mode the graph is plotting.
///
/// Every other series goes along with its unit: which of them are drawn is
/// the graph's to say, and the user's. A frequency in Hz beside an
/// AC voltage measures something else entirely, so the graph draws it on an
/// axis of its own, never on the volt axis, and picking it under **Plot:**
/// brings its past along.
pub(super) fn resolve_plot_input<'a>(
    m: &'a Measurement,
    selected: Option<(&'a str, &'a str)>,
    plotted_mode: Option<&str>,
) -> Option<PlotInput<'a>> {
    let of_series = plotted_series(m, selected, plotted_mode)?;
    let overlays: Vec<_> = beside(m, of_series.series).collect();
    if of_series.plotted == Plotted::Absent && overlays.is_empty() {
        return None;
    }
    Some(PlotInput {
        overlays,
        ..of_series
    })
}

/// What the line `of` has in `m`, a reading kept since it came: what
/// [`resolve_plot_input`] would hand the graph of it beside the series
/// plotted. The outer `None` is a frame the graph takes no sub-values from:
/// one it skips, one whose plotted series is a word instead of a reading, or
/// one with nothing but an over-range plotted series.
pub(super) fn line_in<'a>(m: &'a Measurement, of: &'a PastOf) -> Option<InFrame<'a>> {
    let selected = of.plotted.as_deref().map(|label| (label, ""));
    let of_series = plotted_series(m, selected, Some(&of.mode))?;
    let mut others = beside(m, of_series.series).peekable();
    let taken = match of_series.plotted {
        Plotted::Point(_) => true,
        Plotted::OverRange | Plotted::Absent => others.peek().is_some(),
        Plotted::NoReading => false,
    };
    taken.then(|| {
        let found = others.find(|(label, ..)| *label == of.label);
        found.map(|(_, unit, v)| (unit, v))
    })
}

/// The plotted series in this measurement, as [`resolve_plot_input`] decides
/// it, without the series beside it.
fn plotted_series<'a>(
    m: &'a Measurement,
    selected: Option<(&'a str, &'a str)>,
    plotted_mode: Option<&str>,
) -> Option<PlotInput<'a>> {
    let main_unit: &str = &m.unit;
    let (plotted, levels, unit, display_raw, series) = match selected {
        Some((sel, sel_unit)) => match m.aux_values.iter().find(|a| a.label.as_ref() == sel) {
            Some(aux) => (
                plotted_value(&aux.value),
                is_level(&aux.value),
                aux.unit_or(main_unit),
                aux.display_raw.as_deref().filter(|_| !is_level(&aux.value)),
                // Borrowed from the aux, the one borrow that is surely
                // `'a`; `sel` is the same label.
                Some(aux.label.as_ref()),
            ),
            // A frame of the plotted mode without the selected sub-value
            // still has what is drawn beside it: a UT61E+ DC frame while its
            // AC component is plotted, or a UT181A frame short of T2. Nothing
            // for the plotted series, then, and the trace is left alone.
            None if plotted_mode == Some(m.mode.as_ref()) => {
                (Plotted::Absent, false, sel_unit, None, Some(sel))
            }
            // Another mode's frame is skipped rather than plotted: plotting
            // the main reading would hand `push_sample` a `series` of `None`,
            // which it reads as a change of plotted series and answers by
            // clearing the history, the cursors and the pinned Y range — and
            // then again once the graph gives the selection up for good, a
            // moment later, and the main reading is plotted.
            None => return None,
        },
        None => (
            plotted_value(&m.value),
            is_level(&m.value),
            main_unit,
            m.display_raw.as_deref().filter(|_| !is_level(&m.value)),
            None,
        ),
    };
    Some(PlotInput {
        plotted,
        levels,
        unit,
        display_raw,
        series,
        overlays: Vec::new(),
    })
}

/// The series of this measurement other than the plotted one, `series`.
fn beside<'a>(
    m: &'a Measurement,
    series: Option<&'a str>,
) -> impl Iterator<Item = (&'a str, &'a str, Option<f64>)> {
    let main_unit: &str = &m.unit;
    let subs = m
        .aux_values
        .iter()
        .filter(move |aux| Some(aux.label.as_ref()) != series)
        .filter_map(move |aux| {
            overlay_value(&aux.value).map(|v| (aux.label.as_ref(), aux.unit_or(main_unit), v))
        });
    // Plotting a sub-value: the meter's own reading is the natural companion
    // — choosing T2 should still show T1 next to it, and choosing Frequency
    // keeps the voltage beside it, on a right axis.
    let main = series.and_then(|_| overlay_value(&m.value)).map(|v| {
        let label = m.main_label.map_or(MAIN_SERIES, MainLabel::as_str);
        (label, main_unit, v)
    });
    subs.chain(main)
}

#[cfg(test)]
mod tests {
    use super::*;

    use dmm_lib::flags::StatusFlags;
    use dmm_lib::measurement::AuxValue;
    use dmm_lib::transform::{RAW_LABEL, Transform};

    fn aux(label: &'static str, unit: &'static str, value: MeasuredValue) -> AuxValue {
        AuxValue {
            label: label.into(),
            value,
            unit: unit.into(),
            display_raw: None,
            elapsed_secs: None,
        }
    }

    /// Resolve with `sel` offered in the frame's own unit, the graph plotting
    /// the frame's mode.
    fn resolve<'a>(m: &'a Measurement, sel: Option<&'a str>) -> Option<PlotInput<'a>> {
        resolve_plot_input(m, sel.map(|s| (s, m.unit.as_ref())), Some(m.mode.as_ref()))
    }

    fn meter(value: f64, unit: &'static str, aux_values: Vec<AuxValue>) -> Measurement {
        let mut m =
            Measurement::test_fixture(MeasuredValue::Normal(value), unit, StatusFlags::default());
        m.aux_values = aux_values;
        m
    }

    /// A UT181A in V AC + Hz sends the frequency and the period beside the
    /// voltage. Neither measures volts, so neither belongs on the volt axis —
    /// they go along in their own units, for the graph's right axes.
    #[test]
    fn different_unit_sub_values_go_along_in_their_units() {
        let m = meter(
            239.22,
            "VAC",
            vec![
                aux("Frequency", "Hz", MeasuredValue::Normal(50.01)),
                aux("Period", "ms", MeasuredValue::Normal(20.0)),
                aux("Max", "VAC", MeasuredValue::Normal(240.5)),
            ],
        );
        let plot = resolve(&m, None).expect("main reading is plottable");
        assert_eq!(plot.plotted, Plotted::Point(239.22));
        assert_eq!(plot.unit, "VAC");
        assert_eq!(plot.series, None);
        assert_eq!(
            plot.overlays,
            vec![
                ("Frequency", "Hz", Some(50.01)),
                ("Period", "ms", Some(20.0)),
                ("Max", "VAC", Some(240.5)),
            ]
        );
    }

    /// Protocols leave the unit empty when a sub-value shares the main
    /// reading's — a relative reference or a MIN/MAX sample always measures
    /// the same quantity as the value it tracks.
    #[test]
    fn an_empty_aux_unit_resolves_to_the_main_unit_and_is_overlaid() {
        let m = meter(
            4.9871,
            "V",
            vec![aux("Max", "", MeasuredValue::Normal(5.0123))],
        );
        let plot = resolve(&m, None).expect("plottable");
        assert_eq!(plot.overlays, vec![("Max", "V", Some(5.0123))]);
    }

    /// Selecting a sub-value in a different unit moves the left axis to it.
    /// Nothing else on the frame shares that unit; the voltage and the period
    /// go along for the right axes.
    #[test]
    fn a_selected_different_unit_sub_value_is_plotted_alone() {
        let m = meter(
            239.22,
            "VAC",
            vec![
                aux("Frequency", "Hz", MeasuredValue::Normal(50.01)),
                aux("Period", "ms", MeasuredValue::Normal(20.0)),
            ],
        );
        let plot = resolve(&m, Some("Frequency")).expect("plottable");
        assert_eq!(plot.plotted, Plotted::Point(50.01));
        assert_eq!(plot.unit, "Hz");
        assert_eq!(plot.series, Some("Frequency"));
        assert_eq!(
            plot.overlays,
            vec![("Period", "ms", Some(20.0)), ("Main", "VAC", Some(239.22))]
        );
    }

    /// Plotting T2 must still show T1 — the reading the meter calls its main
    /// one measures the same quantity.
    #[test]
    fn a_selected_same_unit_sub_value_keeps_the_main_reading_beside_it() {
        let m = meter(
            23.5,
            "\u{00B0}C",
            vec![aux("T2", "\u{00B0}C", MeasuredValue::Normal(24.1))],
        );
        let plot = resolve(&m, Some("T2")).expect("plottable");
        assert_eq!(plot.plotted, Plotted::Point(24.1));
        assert_eq!(plot.series, Some("T2"));
        assert_eq!(plot.overlays, vec![("Main", "\u{00B0}C", Some(23.5))]);
    }

    /// Every series goes to the graph, however many the meter sends: any of
    /// them may be one the user chose to draw. The main reading is the last.
    #[test]
    fn every_series_goes_along() {
        let labels = ["A1", "A2", "A3", "A4", "A5", "A6"];
        let aux_values = labels.map(|label| aux(label, "V", MeasuredValue::Normal(1.0)));
        let m = meter(4.9, "V", aux_values.to_vec());
        let along = |selected| -> Vec<&str> {
            let plot = resolve(&m, selected).expect("plottable");
            plot.overlays.iter().map(|(label, ..)| *label).collect()
        };
        assert_eq!(along(None), labels);
        assert_eq!(along(Some("A2")), ["A1", "A3", "A4", "A5", "A6", "Main"]);
    }

    /// A frame of the plotted mode that omits the selected sub-value is not
    /// plotted as the main reading — the graph reads a change of series as a
    /// restart and would throw the trace away over one short frame — but its
    /// main reading still feeds the "Main" trace beside the plotted one: a
    /// UT61E+ DC frame while its AC component is plotted.
    #[test]
    fn a_frame_without_the_selected_sub_value_feeds_only_main() {
        let m = meter(1.6112, "V", vec![]);
        let plot = resolve(&m, Some("AC")).expect("Main is still drawn");
        assert_eq!(plot.plotted, Plotted::Absent);
        assert_eq!(plot.series, Some("AC"));
        assert_eq!(plot.unit, "V");
        assert_eq!(plot.overlays, vec![("Main", "V", Some(1.6112))]);

        // With nothing in the plotted unit beside it, the reading is still
        // kept, to switch back to.
        let plot = resolve_plot_input(&m, Some(("Frequency", "Hz")), Some("DC V"))
            .expect("Main is still kept");
        assert_eq!(plot.plotted, Plotted::Absent);
        assert_eq!(plot.unit, "Hz");
        assert_eq!(plot.overlays, vec![("Main", "V", Some(1.6112))]);
    }

    /// Beside a plotted AC component, the UT61E+'s AC+DC V reading is drawn
    /// under its own name, the one its chips give it.
    #[test]
    fn a_named_main_reading_is_drawn_under_its_name() {
        let mut m = meter(1.6112, "V", vec![]);
        m.main_label = Some(MainLabel::Dc);
        let plot = resolve(&m, Some("AC")).expect("DC is drawn");
        assert_eq!(plot.overlays, vec![("DC", "V", Some(1.6112))]);
    }

    /// Another mode's frame without the selection is skipped: the graph gives
    /// the selection up a moment later and restarts on the main reading then,
    /// once, rather than on this frame and again then.
    #[test]
    fn another_modes_frame_without_the_selected_sub_value_plots_nothing() {
        let m = meter(4.9, "V", vec![]);
        assert!(resolve_plot_input(&m, Some(("T2", "V")), Some("Temp")).is_none());
    }

    /// An AC+DC V frame carrying only the AC component: nothing for the main
    /// reading, the component beside it — and a transform's `Raw`, which has
    /// nothing either, not drawn at all.
    #[test]
    fn a_frame_without_a_main_reading_plots_only_its_overlays() {
        let mut m = meter(0.0, "V", vec![aux("AC", "", MeasuredValue::Normal(0.0123))]);
        m.value = MeasuredValue::Absent;
        let plot = resolve(&m, None).expect("the AC trace is drawn");
        assert_eq!(plot.plotted, Plotted::Absent);
        assert_eq!(plot.series, None);
        assert_eq!(plot.overlays, vec![("AC", "V", Some(0.0123))]);

        m.aux_values
            .push(aux(RAW_LABEL, "V", MeasuredValue::Absent));
        let plot = resolve(&m, None).expect("the AC trace is drawn");
        assert_eq!(plot.overlays, vec![("AC", "V", Some(0.0123))]);

        m.aux_values.clear();
        assert!(resolve(&m, None).is_none(), "nothing to draw");
    }

    /// With the AC component plotted, its frame is a point like any other.
    #[test]
    fn a_selected_component_of_a_frame_without_a_main_reading_is_plotted() {
        let mut m = meter(0.0, "V", vec![aux("AC", "", MeasuredValue::Normal(0.0123))]);
        m.value = MeasuredValue::Absent;
        let plot = resolve(&m, Some("AC")).expect("plottable");
        assert_eq!(plot.plotted, Plotted::Point(0.0123));
        assert_eq!(plot.series, Some("AC"));
        assert!(plot.overlays.is_empty(), "got {:?}", plot.overlays);
    }

    /// Once the graph has given the selection up, the main reading is plotted
    /// again — and the restart that comes with it is the intended answer to
    /// the meter having left the mode.
    #[test]
    fn a_dropped_selection_plots_the_main_reading() {
        let m = meter(4.9, "V", vec![]);
        let plot = resolve(&m, None).expect("plottable");
        assert_eq!(plot.plotted, Plotted::Point(4.9));
        assert_eq!(plot.series, None);
    }

    /// An over-range sub-value is still a measurement — it breaks its own
    /// trace without removing it from the plot.
    #[test]
    fn an_overloaded_sub_value_overlays_as_a_break() {
        let m = meter(4.9871, "V", vec![aux("Max", "", MeasuredValue::Overload)]);
        let plot = resolve(&m, None).expect("plottable");
        assert_eq!(plot.overlays, vec![("Max", "V", None)]);
    }

    /// The COMP result is no number: no trace, and no chip to show one.
    #[test]
    fn a_verdict_draws_no_trace() {
        let verdict = MeasuredValue::Verdict { pass: false };
        let m = meter(0.0033, "V", vec![aux("COMP INNER", "", verdict)]);
        assert!(resolve(&m, None).expect("plottable").overlays.is_empty());
    }

    /// An over-range *plotted* series yields no point at all; the App turns
    /// this into a break in the trace.
    #[test]
    fn an_overloaded_selected_series_has_no_value() {
        let m = meter(4.9871, "V", vec![aux("Max", "", MeasuredValue::Overload)]);
        let plot = resolve(&m, Some("Max")).expect("still a series");
        assert_eq!(plot.plotted, Plotted::OverRange);
        assert_eq!(plot.series, Some("Max"));
    }

    /// A software scale with no relabel leaves both readings in the same
    /// unit, so plotting the meter's own `Raw` value still shows the scaled
    /// reading beside it.
    #[test]
    fn a_same_unit_raw_sub_value_keeps_the_scaled_reading_beside_it() {
        let mut m = meter(5.678, "V", vec![]);
        Transform::linear(0.1, 0.0, None).apply(&mut m);
        assert_eq!(m.unit, "V");

        let plot = resolve(&m, Some(RAW_LABEL)).expect("plottable");
        assert_eq!(plot.series, Some(RAW_LABEL));
        assert_eq!(plot.plotted, Plotted::Point(5.678));
        assert_eq!(plot.overlays.len(), 1, "got {:?}", plot.overlays);
        assert_eq!(plot.overlays[0].0, "Main");
        let main = plot.overlays[0].2.expect("the scaled reading is plottable");
        assert!((main - 0.5678).abs() < 1e-9, "got {main}");
    }

    /// A 10 mV/A clamp relabelled to amps: `Raw` is still millivolts, so it
    /// goes along in mV, never to be drawn on the amp axis — but it stays
    /// selectable, and the amps go along the same way once it is plotted.
    #[test]
    fn a_relabelled_raw_sub_value_goes_along_in_its_own_unit() {
        let mut m = meter(123.4, "mV", vec![]);
        Transform::linear(100.0, 0.0, Some("A".to_string())).apply(&mut m);
        assert_eq!(m.unit, "A");

        let plot = resolve(&m, None).expect("plottable");
        assert_eq!(plot.unit, "A");
        assert_eq!(plot.overlays, vec![(RAW_LABEL, "mV", Some(123.4))]);

        let raw = resolve(&m, Some(RAW_LABEL)).expect("Raw is a series");
        assert_eq!(raw.series, Some(RAW_LABEL));
        assert_eq!(raw.unit, "mV");
        assert_eq!(raw.plotted, Plotted::Point(123.4));
        let units: Vec<_> = raw.overlays.iter().map(|&(l, u, _)| (l, u)).collect();
        assert_eq!(units, vec![("Main", "A")]);
    }

    /// "Auto" with the probes lifted breaks the trace like an overload,
    /// rather than being skipped and drawn straight through.
    #[test]
    fn a_no_reading_word_is_a_gap() {
        let mut m =
            Measurement::test_fixture(MeasuredValue::NoReading("Auto"), "", StatusFlags::default());
        m.mode = "Auto".into();
        let plot = resolve(&m, None).expect("a break is still plotted");
        assert_eq!(
            plot.plotted,
            Plotted::NoReading,
            "drawn as a gap, not an over-range band"
        );
    }

    /// An NCV reading plots its level, as a level: the graph writes it as
    /// the whole number it is, and speaks it rather than the bars' text.
    #[test]
    fn an_ncv_reading_plots_its_level() {
        let mut m =
            Measurement::test_fixture(MeasuredValue::NcvLevel(3), "", StatusFlags::default());
        m.display_raw = Some("---".into());
        let plot = resolve(&m, None).expect("plottable");
        assert_eq!(plot.plotted, Plotted::Point(3.0));
        assert!(plot.levels);
        assert_eq!(plot.display_raw, None);

        let volts = meter(4.9, "V", vec![]);
        assert!(!resolve(&volts, None).expect("plottable").levels);
    }
}
