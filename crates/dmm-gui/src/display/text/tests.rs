use super::*;
use crate::display::tests::aux;

/// The plain placeholder's English.
const NO_READING_TITLE: &str = "No reading";

fn en() -> std::sync::Arc<Localizer> {
    crate::l10n::english()
}

/// A pH label is said as its symbol, not as picohenries; a prefix of a
/// henry still takes its name.
#[test]
fn a_ph_label_is_not_spoken_as_picohenries() {
    let l10n = crate::l10n::english();
    assert_eq!(spoken_unit(&l10n, "pH", "7.01"), "pH");
    assert_ne!(spoken_unit(&l10n, "mH", "7.01"), "mH");
}

#[test]
fn format_display_raw_normal() {
    assert_eq!(format_display_raw("  5.678"), "  5.678");
}

#[test]
fn format_display_raw_negative_with_space() {
    // "- 55.79" should be right-aligned to 7 chars
    assert_eq!(format_display_raw("- 55.79"), "- 55.79");
}

#[test]
fn format_display_raw_short_value() {
    // Short values get padded to 7 chars
    assert_eq!(format_display_raw("OL"), "     OL");
}

#[test]
fn format_display_raw_trailing_spaces_trimmed() {
    // Trailing spaces trimmed before alignment
    // "1.23  " → trim_end → "1.23" (4 chars) → right-align to 7
    assert_eq!(format_display_raw("1.23  "), "   1.23");
}

#[test]
fn format_display_raw_full_width() {
    assert_eq!(format_display_raw("-12.345"), "-12.345");
}

#[test]
fn format_display_raw_empty() {
    assert_eq!(format_display_raw(""), "       ");
}

/// UT8802/UT8803 flag overload through a status bit while still sending
/// ordinary digits in the display field. Rendering those digits shows an
/// out-of-range input as a plausible reading (a bare `0` in Ω mode is
/// indistinguishable from a real short).
#[test]
fn overload_beats_display_raw_digits() {
    let mut m = Measurement::test_fixture(MeasuredValue::Overload, "Ω", StatusFlags::default());
    m.display_raw = Some("    0".to_string());
    assert_eq!(format_value_display(&m).trim(), "OL");
}

#[test]
fn ncv_level_beats_display_raw_digits() {
    let mut m = Measurement::test_fixture(MeasuredValue::NcvLevel(3), "", StatusFlags::default());
    m.display_raw = Some("  1.234".to_string());
    assert_eq!(format_value_display(&m).trim(), "NCV 3");
}

/// Normal readings must still take the meter's own digits — that is what
/// holds the on-screen width steady between frames.
#[test]
fn normal_still_prefers_display_raw() {
    let m = Measurement::test_fixture(MeasuredValue::Normal(5.678), "V", StatusFlags::default());
    assert_eq!(format_value_display(&m), "  5.678");
}

/// The visible reading and the spoken label must agree — this pair was
/// what made the bug user-visible in the first place.
#[test]
fn overload_reads_the_same_visibly_and_aloud() {
    let mut m = Measurement::test_fixture(MeasuredValue::Overload, "Ω", StatusFlags::default());
    m.display_raw = Some("    0".to_string());
    assert_eq!(format_value_display(&m).trim(), "OL");
    assert!(
        live_region_label(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE)
            .starts_with("overload")
    );
}

/// A word the meter shows instead of a reading sits where the digits do,
/// right-aligned like OL, and is never shown or spoken as an overload.
#[test]
fn a_no_reading_shows_its_word_not_ol() {
    let mut m =
        Measurement::test_fixture(MeasuredValue::NoReading("Auto"), "", StatusFlags::default());
    m.mode = "Auto".into();
    m.display_raw = Some("   Auto".to_string());
    assert_eq!(format_value_display(&m), "   Auto");
    assert_eq!(
        live_region_label(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE),
        "no reading (Auto)"
    );
    let mut in_a_mode = m.clone();
    in_a_mode.mode = "DC V".into();
    assert_eq!(
        live_region_label(
            &en(),
            Some(&in_a_mode),
            ReadingState::PLAIN,
            NO_READING_TITLE
        ),
        "no reading (Auto), DC volts"
    );

    let mut over = m.clone();
    over.value = MeasuredValue::Overload;
    assert_ne!(
        live_region_fingerprint(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE),
        live_region_fingerprint(&en(), Some(&over), ReadingState::PLAIN, NO_READING_TITLE)
    );
    let mut dashes = m.clone();
    dashes.value = MeasuredValue::NoReading("----");
    assert_ne!(
        live_region_fingerprint(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE),
        live_region_fingerprint(&en(), Some(&dashes), ReadingState::PLAIN, NO_READING_TITLE)
    );
}

#[test]
fn live_region_label_includes_active_flags() {
    let m = Measurement::test_fixture(
        MeasuredValue::Normal(1.234),
        "V",
        StatusFlags {
            hold: true,
            auto_range: true,
            ..Default::default()
        },
    );
    let label = live_region_label(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE);
    assert!(label.contains("5.678 volts"), "got {label:?}");
    assert!(label.contains("DC volts"), "got {label:?}");
    assert!(label.contains("auto range"), "got {label:?}");
    assert!(label.contains("hold"), "got {label:?}");
}

/// The meter's high-voltage indicator is a safety signal — a screen
/// reader user must hear it, and hear it before the routine flags.
#[test]
fn live_region_label_announces_high_voltage_first() {
    let m = Measurement::test_fixture(
        MeasuredValue::Normal(400.0),
        "V",
        StatusFlags {
            hv_warning: true,
            auto_range: true,
            ..Default::default()
        },
    );
    let label = live_region_label(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE);
    let hv = label.find("high voltage").expect("HV must be announced");
    let auto = label
        .find("auto range")
        .expect("auto range still announced");
    assert!(hv < auto, "HV must come first, got {label:?}");
}

/// The big meter puts the connection issue where the reading goes, so the
/// live region has to speak it: a screen-reader user would otherwise hear
/// "No reading" and never learn that the meter had stopped answering.
#[test]
fn the_placeholder_label_carries_the_connection_issue() {
    assert_eq!(
        live_region_label(&en(), None, ReadingState::PLAIN, "No response from meter"),
        "No response from meter"
    );
    assert_eq!(
        live_region_label(&en(), None, ReadingState::PLAIN, NO_READING_TITLE),
        NO_READING_TITLE
    );
    assert_ne!(
        live_region_fingerprint(&en(), None, ReadingState::PLAIN, "No response from meter"),
        live_region_fingerprint(&en(), None, ReadingState::PLAIN, NO_READING_TITLE),
        "one placeholder replacing another has to be re-announced"
    );
}

#[test]
fn live_region_label_no_flags_when_inactive() {
    let m = Measurement::test_fixture(MeasuredValue::Normal(0.0), "V", StatusFlags::default());
    let label = live_region_label(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE);
    // StatusFlags::default() is all-false, so no flag phrases should
    // appear in the spoken label.
    assert!(!label.contains("hold"), "got {label:?}");
    assert!(!label.contains("relative"), "got {label:?}");
    assert!(!label.contains("auto range"), "got {label:?}");
}

#[test]
fn live_region_fingerprint_changes_on_flag_toggle() {
    let mut m = Measurement::test_fixture(MeasuredValue::Normal(1.0), "V", StatusFlags::default());
    let fp1 = live_region_fingerprint(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE);
    m.flags.hold = true;
    let fp2 = live_region_fingerprint(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE);
    assert_ne!(fp1, fp2, "toggling HOLD must change the fingerprint");
    m.flags.hold = false;
    m.flags.rel = true;
    let fp3 = live_region_fingerprint(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE);
    assert_ne!(fp1, fp3, "toggling REL must change the fingerprint");
    assert_ne!(fp2, fp3, "REL and HOLD must produce distinct fingerprints");
}

#[test]
fn flags_bits_distinct_per_flag() {
    // Each flag must occupy a distinct bit so toggling any one of them
    // changes the packed u32. Catches accidental bit collisions.
    let names = [
        (
            "hold",
            StatusFlags {
                hold: true,
                ..Default::default()
            },
        ),
        (
            "rel",
            StatusFlags {
                rel: true,
                ..Default::default()
            },
        ),
        (
            "min",
            StatusFlags {
                min: true,
                ..Default::default()
            },
        ),
        (
            "max",
            StatusFlags {
                max: true,
                ..Default::default()
            },
        ),
        (
            "auto_range",
            StatusFlags {
                auto_range: true,
                ..Default::default()
            },
        ),
        (
            "low_battery",
            StatusFlags {
                low_battery: true,
                ..Default::default()
            },
        ),
        (
            "hv_warning",
            StatusFlags {
                hv_warning: true,
                ..Default::default()
            },
        ),
        (
            "dc",
            StatusFlags {
                dc: true,
                ..Default::default()
            },
        ),
        (
            "peak_max",
            StatusFlags {
                peak_max: true,
                ..Default::default()
            },
        ),
        (
            "peak_min",
            StatusFlags {
                peak_min: true,
                ..Default::default()
            },
        ),
        (
            "lead_error",
            StatusFlags {
                lead_error: true,
                ..Default::default()
            },
        ),
        (
            "comp",
            StatusFlags {
                comp: true,
                ..Default::default()
            },
        ),
        (
            "record",
            StatusFlags {
                record: true,
                ..Default::default()
            },
        ),
        (
            "avg",
            StatusFlags {
                avg: true,
                ..Default::default()
            },
        ),
        (
            "loz",
            StatusFlags {
                loz: true,
                ..Default::default()
            },
        ),
        (
            "at_load",
            StatusFlags {
                at_load: true,
                ..Default::default()
            },
        ),
        (
            "void",
            StatusFlags {
                void: true,
                ..Default::default()
            },
        ),
    ];
    let mut seen = std::collections::HashSet::new();
    for (name, flags) in &names {
        let bits = flags_bits(flags);
        assert!(
            bits.count_ones() == 1,
            "{name} should set exactly one bit, got {bits:#b}"
        );
        assert!(seen.insert(bits), "{name} collides with another flag bit");
    }
}

#[test]
fn badge_order_starts_with_hv_and_covers_every_flag_once() {
    let order: Vec<Flag> = badge_order().collect();
    assert_eq!(
        order.first(),
        Some(&Flag::HvWarning),
        "the hazard badge must lead the row"
    );
    assert_eq!(order.len(), StatusFlags::COUNT);

    let mut seen = std::collections::HashSet::new();
    for flag in &order {
        assert!(seen.insert(*flag), "{flag:?} appears twice in badge_order");
    }
}

/// The badge row and the spoken label are built from the same iterator, so
/// anything with a badge must have a phrase and vice versa — the drift
/// that had screen readers announcing peak flags the row never painted.
#[test]
fn every_labelled_flag_is_spoken() {
    for flag in Flag::ALL {
        assert_eq!(
            spoken(&en(), flag).is_some(),
            flag.label().is_some(),
            "{flag:?} must be either both labelled and spoken, or neither"
        );
    }
}

#[test]
fn spoken_phrase_lists_peak_flags_the_badges_show() {
    let flags = StatusFlags {
        peak_max: true,
        peak_min: true,
        ..Default::default()
    };
    let en = en();
    let phrase = flag_phrases(&en, &flags).collect::<Vec<_>>().join(", ");
    assert!(phrase.contains("peak maximum"), "got {phrase:?}");
    assert!(phrase.contains("peak minimum"), "got {phrase:?}");

    let badges: Vec<&str> = badge_order()
        .filter(|f| flags.get(*f))
        .filter_map(Flag::label)
        .collect();
    assert_eq!(badges, ["P-MAX", "P-MIN"]);
}

/// A UT181A in V AC + Hz shows the frequency and period next to the
/// voltage; a screen reader user has to hear them too, and hear them
/// where they are drawn — after the mode, before the flags.
#[test]
fn live_region_label_lists_sub_values() {
    let mut m = Measurement::test_fixture(
        MeasuredValue::Normal(239.22),
        "VAC",
        StatusFlags {
            auto_range: true,
            ..Default::default()
        },
    );
    m.display_raw = Some(" 239.22".to_string());
    m.aux_values = vec![
        aux("Frequency", "50.01", "Hz"),
        aux("Period", "20.00", "ms"),
    ];

    let label = live_region_label(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE);
    assert!(label.contains("Frequency 50.01 hertz"), "got {label:?}");
    assert!(label.contains("Period 20.00 milliseconds"), "got {label:?}");
    let mode = label.find("DC volts").expect("mode still announced");
    let freq = label.find("Frequency").expect("sub-value announced");
    let auto = label.find("auto range").expect("flags still announced");
    assert!(mode < freq && freq < auto, "got {label:?}");
}

/// A frame carrying only the AC component of an AC+DC reading: blank
/// digits at the usual width, and a spoken label that opens on the mode
/// rather than on a lone unit, with no word for a `Raw` that has nothing.
/// The UT61E+ names its AC+DC V reading DC beside the AC row; a screen
/// reader hears the name where it is drawn, ahead of the digits.
#[test]
fn a_named_reading_is_spoken_with_its_name() {
    let mut m =
        Measurement::test_fixture(MeasuredValue::Normal(1.6112), "V", StatusFlags::default());
    m.mode = "AC+DC V".into();
    m.display_raw = Some(" 1.6112".to_string());
    m.main_label = Some(dmm_lib::measurement::MainLabel::Dc);
    m.aux_values = vec![aux("AC", " 0.0123", "")];
    let label = live_region_label(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE);
    assert_eq!(label, "DC 1.6112 volts, AC+DC volts, AC 0.0123 volts");
}

#[test]
fn a_frame_without_a_main_reading_shows_blank_digits() {
    let mut m = Measurement::test_fixture(MeasuredValue::Absent, "V", StatusFlags::default());
    m.mode = "AC+DC V".into();
    m.display_raw = None;
    let mut raw = aux("Raw", "", "V");
    raw.value = MeasuredValue::Absent;
    raw.display_raw = None;
    m.aux_values = vec![aux("AC", " 0.0123", ""), raw];

    assert_eq!(format_value_display(&m), "       ");
    let label = live_region_label(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE);
    assert_eq!(label, "AC+DC volts, AC 0.0123 volts");

    // As the decoder sends it, named DC on both kinds of frame: with no
    // DC value there is nothing for the name to name.
    m.main_label = Some(dmm_lib::measurement::MainLabel::Dc);
    let label = live_region_label(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE);
    assert_eq!(label, "AC+DC volts, AC 0.0123 volts");
}

/// A MIN/MAX extreme is only half a reading without the moment it was
/// caught — the visible row says "@12s", so the spoken one has to say it
/// too. Singular for one second, since "at 1 seconds" is jarring read
/// aloud.
#[test]
fn live_region_label_speaks_extreme_capture_time() {
    let mut m =
        Measurement::test_fixture(MeasuredValue::Normal(4.9871), "V", StatusFlags::default());
    let mut max = aux("Max", "5.9010", "");
    max.elapsed_secs = Some(Elapsed::At(12));
    let mut min = aux("Min", "4.1200", "");
    min.elapsed_secs = Some(Elapsed::At(1));
    let plain = aux("Avg", "4.5000", "");
    m.aux_values = vec![max, min, plain];

    let label = live_region_label(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE);
    assert!(
        label.contains("Max 5.9010 volts at 12 seconds"),
        "got {label:?}"
    );
    assert!(
        label.contains("Min 4.1200 volts at 1 second,"),
        "got {label:?}"
    );
    // A sub-value without a timestamp must not grow a phantom one.
    assert!(label.ends_with("Avg 4.5000 volts"), "got {label:?}");
}

/// A moment is said "at" and a span "over", in the units drawn, each
/// with its own plural; under a minute a moment is said as in seconds.
#[test]
fn a_time_is_spoken_as_the_moment_or_the_span_it_is() {
    let en = en();
    let said = |time| spoken_labelled(&en, "Max".into(), "5 volts".into(), Some(time));
    for (time, want) in [
        (Elapsed::At(1), "at 1 second"),
        (Elapsed::At(59), "at 59 seconds"),
        (Elapsed::At(125), "at 2 minutes 5 seconds"),
        (Elapsed::At(60), "at 1 minute"),
        (Elapsed::At(120), "at 2 minutes"),
        (Elapsed::At(3659), "at 1 hour"),
        (Elapsed::At(61), "at 1 minute 1 second"),
        (Elapsed::At(3661), "at 1 hour 1 minute"),
        (Elapsed::At(7800), "at 2 hours 10 minutes"),
        (Elapsed::Over(1), "over 1 second"),
        (Elapsed::Over(12), "over 12 seconds"),
        (Elapsed::Over(2917), "over 48 minutes 37 seconds"),
        (Elapsed::Over(3780), "over 1 hour 3 minutes"),
        (Elapsed::Over(60), "over 1 minute"),
        (Elapsed::Over(120), "over 2 minutes"),
        (Elapsed::Over(7200), "over 2 hours"),
    ] {
        assert_eq!(said(time), format!("Max 5 volts {want}"));
    }
}

/// Values on one timer give their span once, on the first, drawn and
/// spoken alike, wherever the others stand; a moment is each value's
/// own, and a missing value has no time to give.
#[test]
fn a_span_several_values_share_is_given_once() {
    let timed = |label, time| {
        let mut a = aux(label, "1.0", "Wh");
        a.elapsed_secs = Some(time);
        a
    };
    let mut m = Measurement::test_fixture(MeasuredValue::Normal(5.0), "W", StatusFlags::default());
    m.aux_values = vec![
        timed("Energy", Elapsed::Over(70)),
        aux("PF", "0.98", ""),
        timed("Apparent energy", Elapsed::Over(70)),
        timed("Average", Elapsed::Over(71)),
        timed("Max", Elapsed::At(70)),
        timed("Min", Elapsed::At(70)),
    ];
    let times = |m: &Measurement| -> Vec<Option<Elapsed>> {
        aux_with_times(m).map(|(_, time)| time).collect()
    };
    let (over, at) = (Some(Elapsed::Over(70)), Some(Elapsed::At(70)));
    assert_eq!(
        times(&m),
        [over, None, None, Some(Elapsed::Over(71)), at, at]
    );
    let label = live_region_label(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE);
    assert_eq!(label.matches("over 1 minute 10 seconds").count(), 1);

    // The first gone quiet, the next one gives it.
    m.aux_values[0].value = MeasuredValue::Absent;
    assert_eq!(times(&m)[..3], [None, None, over]);
    let label = live_region_label(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE);
    assert!(!label.contains("Energy"), "a missing value is not spoken");
    assert!(
        label.contains("Apparent energy 1.0 watt-hours over 1 minute 10 seconds"),
        "{label:?}"
    );
}

/// The unit falls back to the main reading's when the sub-value doesn't
/// carry its own (MIN/MAX), and an overloaded sub-value is spoken as a
/// word rather than as the letters "O L".
#[test]
fn live_region_label_speaks_aux_fallback_unit_and_overload() {
    let mut m =
        Measurement::test_fixture(MeasuredValue::Normal(4.9871), "V", StatusFlags::default());
    let mut max = aux("Max", "5.0123", "");
    max.elapsed_secs = Some(Elapsed::At(12));
    let mut min = aux("Min", "0", "");
    min.value = MeasuredValue::Overload;
    m.aux_values = vec![max, min];

    let label = live_region_label(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE);
    assert!(label.contains("Max 5.0123 volts"), "got {label:?}");
    assert!(label.ends_with(", Min overload"), "got {label:?}");
}

/// A word in place of a sub-value's number takes no unit, and a unit in
/// its name is said by name; a number's name keeps its symbol, as the
/// unit follows. In French too, whose names and words are its own.
#[test]
fn a_unit_is_said_once_with_a_sub_value() {
    let fr = Localizer::new(
        dmm_shared::l10n::find("fr").expect("French ships"),
        &crate::l10n::resources(),
        &dmm_shared::l10n::Options::default(),
    );
    for (value, label, unit, in_english, in_french) in [
        (
            MeasuredValue::Normal(1.39),
            "DC V",
            "V",
            "DC V 1.39 volts",
            "DC V 1.39 volt",
        ),
        (
            MeasuredValue::Overload,
            "DC V",
            "V",
            "DC volts overload",
            "DC volts surcharge",
        ),
        (
            MeasuredValue::Overload,
            "Frequency",
            "Hz",
            "Frequency overload",
            "Fréquence surcharge",
        ),
        (
            MeasuredValue::NoReading("----"),
            "AC mV",
            "mV",
            "AC millivolts no reading (----)",
            "AC millivolts pas de mesure (----)",
        ),
    ] {
        let mut a = aux(label, "1.39", unit);
        a.value = value;
        assert_eq!(spoken_aux(&en(), &a, "W", None), in_english);
        assert_eq!(spoken_aux(&fr, &a, "W", None), in_french);
    }
}

/// Degree symbols are spelled out only in the spoken string — screen
/// readers differ on whether they voice "°" at all, and "24.1 C" is not
/// a temperature. The main reading and its sub-values get the same
/// treatment, so a dual-thermocouple reading is voiced consistently.
/// Units are said by name, prefix and plural included, kilohm and
/// megohm as English writes them; a unit with no name keeps its symbol,
/// and a mode's name has its unit words said too.
#[test]
fn units_are_spoken_by_name() {
    let en = en();
    for (unit, value, said) in [
        ("V", "1", "volt"),
        ("V", "1.000", "volts"),
        ("mV", "-0.52", "millivolts"),
        ("\u{00B5}A", "12.3", "microamperes"),
        ("uA", "12.3", "microamperes"),
        ("\u{03A9}", "1", "ohm"),
        ("k\u{03A9}", "2.200", "kilohms"),
        ("M\u{03A9}", "1", "megohm"),
        ("G\u{03A9}", "1.5", "gigaohms"),
        ("kHz", "1.000", "kilohertz"),
        ("nF", "470", "nanofarads"),
        ("nS", "5.0", "nanosiemens"),
        ("mVA", "1.5", "millivolt-amperes"),
        ("mH", "1", "millihenry"),
        ("var", "1", "var"),
        ("mvar", "29.85", "millivars"),
        ("Wh", "23.665", "watt-hours"),
        ("kWh", "1", "kilowatt-hour"),
        ("mVAh", "31.994", "millivolt-ampere-hours"),
        ("ms", "16.657", "milliseconds"),
        ("%", "50.0", "percent"),
        ("V", "overload", "volts"),
        ("dBm", "-10.0", "dBm"),
        ("VAC", "230", "VAC"),
        ("k%", "1", "k%"),
        ("", "1", ""),
    ] {
        assert_eq!(spoken_unit(&en, unit, value), said, "{value} {unit}");
    }
    assert_eq!(
        spoken_name(&en, "AC V Hz", "AC V Hz".into()),
        "AC volts hertz"
    );
    assert_eq!(spoken_name(&en, "Diode", "Diode".into()), "Diode");
    // Only words that are units in the English are named: a translated
    // label's "A" that the English does not have stays a word.
    assert_eq!(spoken_name(&en, "DC V", "A DC V".into()), "A DC volts");
    assert_eq!(spoken_name(&en, "DC A", "CC A".into()), "CC amperes");
}

/// Only a number before % is a percentage a language may say the other
/// way round; a word such as "overload" keeps its place.
#[test]
fn only_a_number_makes_a_percentage() {
    assert_eq!(amount_kind("50.0", "%"), "percent");
    assert_eq!(amount_kind(" -1.5", "%"), "percent");
    assert_eq!(amount_kind("overload", "%"), "other");
    assert_eq!(amount_kind("50.0", "V"), "other");
    let en = en();
    assert_eq!(spoken_amount(&en, "50.0", "%"), "50.0 percent");
    assert_eq!(spoken_amount(&en, "1.000", "mV"), "1.000 millivolts");
    assert_eq!(spoken_amount(&en, "1.000", ""), "1.000");
}

/// French takes its plural by its own rules — singular below 2, as in
/// "1.5 milliampère" — and joins every prefix whole: kiloohm, mégaohm.
#[test]
fn units_are_spoken_by_name_in_french() {
    let fr = Localizer::new(
        dmm_shared::l10n::find("fr").expect("French ships"),
        &crate::l10n::resources(),
        &dmm_shared::l10n::Options::default(),
    );
    for (unit, value, said) in [
        ("mA", "1.5", "milliampère"),
        ("mA", "2.0", "milliampères"),
        ("V", "-0.52", "volt"),
        ("k\u{03A9}", "2.200", "kiloohms"),
        ("M\u{03A9}", "1", "mégaohm"),
        ("MHz", "1.000", "mégahertz"),
        ("mVA", "3", "millivoltampères"),
        ("ms", "16.657", "millisecondes"),
        ("%", "50.0", "pour cent"),
    ] {
        assert_eq!(spoken_unit(&fr, unit, value), said, "{value} {unit}");
    }
    assert_eq!(
        spoken_name(&fr, "AC V Hz", "AC V Hz".into()),
        "AC volts hertz"
    );
}

/// Chinese says percent before the number, 百分之五十, and every other
/// unit after it.
#[test]
fn chinese_says_percent_first() {
    let zh = Localizer::new(
        dmm_shared::l10n::find("zh-CN").expect("Chinese ships"),
        &crate::l10n::resources(),
        &dmm_shared::l10n::Options::default(),
    );
    assert_eq!(spoken_amount(&zh, "50.0", "%"), "百分之 50.0");
    assert_eq!(spoken_amount(&zh, "1.5", "mA"), "1.5 毫安");
    assert_eq!(spoken_amount(&zh, "超量程", "%"), "超量程 百分比");
}

#[test]
fn live_region_label_spells_out_degrees() {
    let mut m = Measurement::test_fixture(
        MeasuredValue::Normal(23.5),
        "\u{00B0}C",
        StatusFlags::default(),
    );
    m.display_raw = Some("   23.5".to_string());
    m.aux_values = vec![aux("T2", "24.10", "\u{00B0}C")];
    let label = live_region_label(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE);
    assert!(label.starts_with("23.5 degrees C"), "got {label:?}");
    assert!(label.contains("T2 24.10 degrees C"), "got {label:?}");
    assert!(
        !label.contains('\u{00B0}'),
        "the symbol must not survive into the spoken label, got {label:?}"
    );
}

/// Single-display meters must be announced exactly as before sub-values
/// existed.
#[test]
fn live_region_label_unchanged_without_sub_values() {
    let m = Measurement::test_fixture(
        MeasuredValue::Normal(1.234),
        "V",
        StatusFlags {
            hold: true,
            ..Default::default()
        },
    );
    assert!(m.aux_values.is_empty());
    assert_eq!(
        live_region_label(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE),
        "5.678 volts, DC volts, hold"
    );
}

/// A MIN/MAX extreme can move while the live reading is unchanged, so
/// the cached announcement has to be invalidated by the sub-values too.
#[test]
fn live_region_fingerprint_changes_on_sub_value_change() {
    let mut m = Measurement::test_fixture(MeasuredValue::Normal(1.0), "V", StatusFlags::default());
    let bare = live_region_fingerprint(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE);

    m.aux_values = vec![aux("Max", "5.0123", "")];
    let with_aux = live_region_fingerprint(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE);
    assert_ne!(bare, with_aux, "a sub-value appearing must be noticed");

    m.aux_values[0] = aux("Max", "5.0456", "");
    let moved = live_region_fingerprint(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE);
    assert_ne!(with_aux, moved, "a sub-value changing must be noticed");

    m.aux_values[0].elapsed_secs = Some(Elapsed::At(12));
    let stamped = live_region_fingerprint(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE);
    assert_ne!(moved, stamped, "the @Ns column changing must be noticed");

    m.aux_values[0].label = "Min".into();
    assert_ne!(
        stamped,
        live_region_fingerprint(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE),
        "a relabelled sub-value must be noticed"
    );
}

/// The SCALE badge is visual; the spoken label is how an AT user learns
/// the reading has been through a software transform.
#[test]
fn the_live_region_label_says_when_the_reading_is_software_scaled() {
    let m = Measurement::test_fixture(MeasuredValue::Normal(12.34), "A", StatusFlags::default());
    let plain = live_region_label(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE);
    assert!(!plain.contains("software scaled"), "{plain:?}");
    let scaled = live_region_label(&en(), Some(&m), ReadingState::SCALED, NO_READING_TITLE);
    assert!(scaled.ends_with(", software scaled"), "{scaled:?}");
    assert!(scaled.starts_with(&plain), "{scaled:?} vs {plain:?}");
}

/// The cached announcement is only rebuilt when the fingerprint moves,
/// so toggling the transform has to move it.
#[test]
fn the_live_region_fingerprint_tracks_the_scaled_bit() {
    let m = Measurement::test_fixture(MeasuredValue::Normal(12.34), "A", StatusFlags::default());
    assert_ne!(
        live_region_fingerprint(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE),
        live_region_fingerprint(&en(), Some(&m), ReadingState::SCALED, NO_READING_TITLE)
    );
}

/// The HI LIMIT badge is visual too, so a breach is spoken, and moves
/// the fingerprint so the announcement is rebuilt.
#[test]
fn the_live_region_says_when_the_reading_is_past_a_limit() {
    let m = Measurement::test_fixture(MeasuredValue::Normal(12.34), "A", StatusFlags::default());
    let above = ReadingState {
        scaled: false,
        alarm_set: true,
        alarm: Some(Zone::Above),
        ..ReadingState::PLAIN
    };
    let label = live_region_label(&en(), Some(&m), above, NO_READING_TITLE);
    assert!(label.ends_with(", above the high limit"), "{label:?}");
    assert_ne!(
        live_region_fingerprint(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE),
        live_region_fingerprint(&en(), Some(&m), above, NO_READING_TITLE)
    );
}

/// The spoken English, whole, for readings of each kind: the phrases,
/// their order, the separator and the unit names all come from
/// `reading.ftl`.
#[test]
fn the_spoken_english_is_unchanged() {
    let en = en();
    let say = |m: &Measurement, state| live_region_label(&en, Some(m), state, NO_READING_TITLE);

    let held = Measurement::test_fixture(
        MeasuredValue::Normal(1.234),
        "V",
        StatusFlags {
            hold: true,
            ..Default::default()
        },
    );
    assert_eq!(
        say(&held, ReadingState::PLAIN),
        "5.678 volts, DC volts, hold"
    );

    let over = Measurement::test_fixture(
        MeasuredValue::Overload,
        "\u{03A9}",
        StatusFlags {
            auto_range: true,
            ..Default::default()
        },
    );
    assert_eq!(
        say(&over, ReadingState::PLAIN),
        "overload ohms, DC volts, auto range"
    );

    let mut extremes = Measurement::test_fixture(
        MeasuredValue::Normal(23.5),
        "\u{00B0}C",
        StatusFlags {
            max: true,
            ..Default::default()
        },
    );
    extremes.display_raw = Some("   23.5".to_string());
    let mut max = aux("Max", "24.10", "");
    max.elapsed_secs = Some(Elapsed::At(1));
    let mut min = aux("Min", "0", "");
    min.value = MeasuredValue::Overload;
    min.elapsed_secs = Some(Elapsed::At(12));
    extremes.aux_values = vec![max, min, aux("T2", " 22.00", "\u{00B0}F")];
    let breached = ReadingState {
        scaled: true,
        alarm_set: true,
        alarm: Some(Zone::Above),
        ..ReadingState::PLAIN
    };
    assert_eq!(
        say(&extremes, breached),
        "23.5 degrees C, DC volts, Max 24.10 degrees C at 1 second, \
         Min overload at 12 seconds, T2 22.00 degrees F, maximum, \
         software scaled, above the high limit"
    );

    let mut ncv = Measurement::test_fixture(
        MeasuredValue::NcvLevel(3),
        "",
        StatusFlags {
            hv_warning: true,
            low_battery: true,
            ..Default::default()
        },
    );
    ncv.mode = "NCV".into();
    assert_eq!(
        say(&ncv, ReadingState::PLAIN),
        "NCV level 3, NCV, high voltage warning, low battery"
    );

    let below = ReadingState {
        scaled: false,
        alarm_set: true,
        alarm: Some(Zone::Below),
        ..ReadingState::PLAIN
    };
    let dashes = Measurement::test_fixture(
        MeasuredValue::NoReading("----"),
        "V",
        StatusFlags::default(),
    );
    assert_eq!(
        say(&dashes, below),
        "no reading (----), DC volts, below the low limit"
    );

    assert_eq!(
        live_region_label(&en, None, ReadingState::PLAIN, &tr!(en, "reading-none")),
        "No reading"
    );
}

/// The cached announcement is rebuilt when the language changes, as its
/// words do.
#[test]
fn the_live_region_fingerprint_tracks_the_language() {
    static OTHER: dmm_shared::l10n::Language = dmm_shared::l10n::Language {
        id: "fr",
        native_name: "Fran\u{00E7}ais",
        reviewed: false,
    };
    let other = Localizer::new(
        &OTHER,
        &crate::l10n::resources(),
        &dmm_shared::l10n::Options::default(),
    );
    let m = Measurement::test_fixture(MeasuredValue::Normal(1.0), "V", StatusFlags::default());
    for measurement in [Some(&m), None] {
        assert_ne!(
            live_region_fingerprint(&en(), measurement, ReadingState::PLAIN, NO_READING_TITLE),
            live_region_fingerprint(&other, measurement, ReadingState::PLAIN, NO_READING_TITLE),
        );
    }
}

#[test]
fn format_display_raw_consistent_width() {
    // All outputs should be at least 7 chars wide
    let inputs = [" 0.0000", "  5.678", "-12.345", "    OL ", "- 55.79"];
    for input in &inputs {
        let output = format_display_raw(input);
        assert!(
            output.len() >= 7,
            "format_display_raw({input:?}) = {output:?} should be >= 7 chars"
        );
    }
}
