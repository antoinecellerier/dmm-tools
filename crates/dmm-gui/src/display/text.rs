//! The reading as text: the digits drawn at a stable width, and the one-line
//! description a screen reader announces, with the fingerprint that says when
//! it has to be rebuilt.

use super::{DASHES, ReadingState};
use dmm_lib::alarm::Zone;
use dmm_lib::flags::{Flag, StatusFlags};
use dmm_lib::measurement::{AuxValue, Elapsed, MeasuredValue, Measurement, overload_str};
use dmm_lib::text::TextKind;
use dmm_shared::l10n::{Arg, Localizer};
use dmm_shared::tr;
use std::borrow::Cow;
use std::hash::{Hash, Hasher};

/// Format the meter's raw 7-char display string for stable rendering.
///
/// Right-aligns to the meter's own 7-character display width, so the reading
/// keeps a constant width as digits and the minus sign come and go — the
/// jitter `.claude/rules/gui.md` is guarding against with "display value
/// strings use `display_raw` for stable width".
///
/// Ordinary spaces suffice: every caller draws this with
/// `FontId::monospace`, where a space is already digit-width. (This comment
/// previously claimed a figure-space (U+2007) substitution, which the body
/// has never done and which would only matter in a proportional font.)
fn format_display_raw(raw: &str) -> String {
    let trimmed = raw.trim_end();
    format!("{trimmed:>7}")
}

/// Format the measurement value as a display string.
/// Uses the meter's raw 7-char display when available (UT61E+ protocol),
/// otherwise formats the numeric value for float-based protocols.
///
/// The parsed `MeasuredValue` decides first: several protocols flag overload
/// through a status bit while still sending ordinary digits in the display
/// field (UT8802 frame byte 6 bit 6, UT8803 frame byte 14 bit 2). Preferring
/// `display_raw` there would render an out-of-range reading as a plausible
/// number. `display_raw` still wins for normal readings, which is what keeps
/// the on-screen width steady.
pub(super) fn format_value_display(m: &Measurement) -> String {
    match &m.value {
        MeasuredValue::Normal(v) => match m.display_raw.as_deref() {
            Some(raw) => format_display_raw(raw),
            None => format!("{v:>7}"),
        },
        MeasuredValue::Overload => format!("{:>7}", overload_str(m.display_raw.as_deref())),
        MeasuredValue::NcvLevel(l) => format!("NCV {l}"),
        // Where the digits would be, like OL: never "OL", which would claim
        // an overload the meter is not showing.
        MeasuredValue::NoReading(word) => format!("{word:>7}"),
        // No main reading in this frame: blank digits at the usual width,
        // its sub-values in the rows below. A verdict is always one of those.
        MeasuredValue::Verdict { .. } | MeasuredValue::Absent => format!("{:>7}", ""),
    }
}

/// Format a measurement as a spoken-friendly one-line description for screen
/// readers. Used as the live-region label on the primary reading. Uses the
/// same value formatting as the visible display so AT users hear exactly
/// what sighted users see.
///
/// The label is a list of phrases, each one whole message, joined by the
/// language's separator: the value, the mode, the sub-values, the flags, then
/// the app's own state.
///
/// `no_reading` is what the placeholder says when there is no measurement —
/// `reading-none`, or the connection issue the big meter puts in the readout
/// instead, so AT hears the problem and not a bare "No reading". It is
/// ignored when a measurement is given.
pub(super) fn live_region_label(
    l10n: &Localizer,
    measurement: Option<&Measurement>,
    state: ReadingState,
    no_reading: &str,
) -> String {
    let Some(m) = measurement else {
        return no_reading.to_string();
    };
    let mut phrases: Vec<Cow<'_, str>> = Vec::with_capacity(8);
    let value = match &m.value {
        MeasuredValue::Overload => tr!(l10n, "reading-spoken-overload"),
        MeasuredValue::NcvLevel(l) => tr!(l10n, "reading-spoken-ncv", level = *l),
        MeasuredValue::NoReading(word) => spoken_no_reading(l10n, word),
        MeasuredValue::Normal(_) => Cow::Owned(format_value_display(m).trim().to_string()),
        // Nothing to say before the mode: the sub-values carry it.
        MeasuredValue::Verdict { .. } | MeasuredValue::Absent => Cow::Borrowed(""),
    };
    if !value.is_empty() {
        let value = match &m.value {
            // Dashes are of no unit, and the mode names what is measured.
            MeasuredValue::NoReading(_) => value.into_owned(),
            _ => spoken_amount(l10n, &value, &m.unit),
        };
        // Spoken where it is drawn, ahead of the digits — and, as there,
        // not for a frame without its main reading.
        phrases.push(match m.main_label.filter(|_| m.has_main_reading()) {
            Some(label) => tr!(
                l10n,
                "reading-spoken-labelled",
                label = l10n.main_label(label),
                value = value
            ),
            None => Cow::Owned(value),
        });
    }
    // "Auto" with no function lit is both the word and the mode; saying it
    // twice reads as two things.
    let mode_is_the_word = matches!(m.value, MeasuredValue::NoReading(word) if word == m.mode);
    if !m.mode.is_empty() && !mode_is_the_word {
        phrases.push(spoken_name(
            l10n,
            &m.mode,
            l10n.label(TextKind::Mode, &m.mode),
        ));
    }
    // Sub-values sit between the mode and the flags. Whether the rows are
    // drawn under the reading or beside it depends on the window, so the
    // spoken order follows neither; it stays put while the layout moves.
    // Without them a UT181A user in MIN/MAX hears only the live value and
    // never the extremes the meter is actually displaying.
    for (aux, time) in aux_with_times(m) {
        if matches!(aux.value, MeasuredValue::Absent) {
            continue;
        }
        phrases.push(spoken_aux(l10n, aux, &m.unit, time));
    }
    // Speak the same status flags that the visible badge row shows. Without
    // this, a screen reader user toggling HOLD/REL/MIN/MAX/AUTO via the
    // on-device buttons hears the value change but no confirmation that the
    // mode actually flipped.
    phrases.extend(flag_phrases(l10n, &m.flags));
    // Last, after the flags, so it reads as one more badge — which is
    // exactly where the SCALE badge sits on screen. Without it a
    // screen-reader user has no way to tell a software-scaled reading from
    // one the meter produced.
    if state.scaled {
        phrases.push(tr!(l10n, "reading-spoken-scaled"));
    }
    // The alarm's verdict likewise, as the HI LIMIT / LO LIMIT badge.
    match state.alarm {
        Some(Zone::Above) => phrases.push(tr!(l10n, "reading-spoken-above")),
        Some(Zone::Below) => phrases.push(tr!(l10n, "reading-spoken-below")),
        Some(Zone::Inside) | None => {}
    }
    phrases.join(&*tr!(l10n, "reading-spoken-separator"))
}

/// A sub-value beside a main reading in `main_unit`: its name, its value with
/// the unit, and `time`.
///
/// A word in place of the number takes no unit: "DC volts overload" says it
/// in the name, and most names say what is measured without one. Before a
/// number the name keeps its symbol, as the unit's name follows.
fn spoken_aux<'a>(
    l10n: &'a Localizer,
    aux: &'a AuxValue,
    main_unit: &'a str,
    time: Option<Elapsed>,
) -> Cow<'a, str> {
    let label = l10n.label(TextKind::Aux, &aux.label);
    let word = match &aux.value {
        MeasuredValue::Overload => tr!(l10n, "reading-spoken-overload"),
        MeasuredValue::NoReading(word) => spoken_no_reading(l10n, word),
        MeasuredValue::Absent => spoken_no_reading(l10n, DASHES),
        _ => {
            let value = spoken_amount(l10n, &aux.value_str(), aux.unit_or(main_unit));
            return spoken_labelled(l10n, label, value, time);
        }
    };
    let label = spoken_name(l10n, &aux.label, label);
    spoken_labelled(l10n, label, word.into_owned(), time)
}

/// What a screen reader reads on a row of its own, `aux` of `m`, in the words
/// the spoken reading has for one. Its time always: the row that gives it for
/// several is not read with this one.
pub(super) fn row_label(l10n: &Localizer, m: &Measurement, aux: &AuxValue) -> String {
    let sent = !matches!(aux.value, MeasuredValue::Absent);
    let time = aux.elapsed_secs.filter(|_| sent);
    spoken_aux(l10n, aux, &m.unit, time).into_owned()
}

/// Changes whenever [`row_label`] would.
pub(super) fn row_fingerprint(l10n: &Localizer, m: &Measurement, aux: &AuxValue) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    l10n.language().id.hash(&mut h);
    m.unit.hash(&mut h);
    hash_aux(aux, &mut h);
    h.finish()
}

/// A sub-value with its name and its time, whose sign on screen ("@2m 5s",
/// or a span alone) says nothing aloud: "at 2 minutes 5 seconds", the only
/// way a listener learns when a MIN/MAX extreme was caught, or "over" them.
/// In the units drawn, from an hour up hours and minutes, but for a second
/// one at zero, which the messages leave out.
fn spoken_labelled<'a>(
    l10n: &'a Localizer,
    label: Cow<'a, str>,
    value: String,
    time: Option<Elapsed>,
) -> Cow<'a, str> {
    let Some(time) = time else {
        return tr!(
            l10n,
            "reading-spoken-labelled",
            label = label,
            value = value
        );
    };
    let secs = time.secs();
    let (hours, minutes, seconds) = (secs / 3600, secs / 60 % 60, secs % 60);
    match (time, hours, minutes) {
        (Elapsed::At(_), 0, 0) => tr!(
            l10n,
            "reading-spoken-labelled-at",
            label = label,
            value = value,
            seconds = seconds
        ),
        (Elapsed::At(_), 0, _) => tr!(
            l10n,
            "reading-spoken-labelled-at-minutes",
            label = label,
            value = value,
            minutes = minutes,
            seconds = seconds
        ),
        (Elapsed::At(_), _, _) => tr!(
            l10n,
            "reading-spoken-labelled-at-hours",
            label = label,
            value = value,
            hours = hours,
            minutes = minutes
        ),
        (Elapsed::Over(_), 0, 0) => tr!(
            l10n,
            "reading-spoken-labelled-over",
            label = label,
            value = value,
            seconds = seconds
        ),
        (Elapsed::Over(_), 0, _) => tr!(
            l10n,
            "reading-spoken-labelled-over-minutes",
            label = label,
            value = value,
            minutes = minutes,
            seconds = seconds
        ),
        (Elapsed::Over(_), _, _) => tr!(
            l10n,
            "reading-spoken-labelled-over-hours",
            label = label,
            value = value,
            hours = hours,
            minutes = minutes
        ),
    }
}

/// `value` as shown, then `unit` (its symbol, which may be empty) said by
/// name: one message joins the two, so a language can put a unit before
/// its number, as Chinese says 百分之五十 for 50 %.
pub(crate) fn spoken_amount(l10n: &Localizer, value: &str, unit: &str) -> String {
    let name = spoken_unit(l10n, unit, value);
    if name.is_empty() {
        return value.to_string();
    }
    tr!(
        l10n,
        "reading-spoken-amount",
        kind = amount_kind(value, unit),
        value = value,
        unit = name
    )
    .into_owned()
}

/// The `$kind` `reading-spoken-amount` selects on: `percent` only for a
/// number, so that "overload" keeps the order it reads in.
fn amount_kind(value: &str, unit: &str) -> &'static str {
    if unit == "%" && value.trim().parse::<f64>().is_ok() {
        "percent"
    } else {
        "other"
    }
}

/// Spoken form of a word the meter shows instead of a reading: said to be no
/// reading first, since "----" alone reads as four dashes or as nothing.
fn spoken_no_reading<'a>(l10n: &'a Localizer, word: &str) -> Cow<'a, str> {
    tr!(l10n, "reading-spoken-no-reading", word = word)
}

/// Spoken form of a unit string after `value`, the number as shown (its
/// plural picks the name's form): the unit's name, in the language.
///
/// Screen readers spell a symbol out letter by letter ("mV" as "m V"), and
/// differ on whether they read "°" at all, so a temperature could be
/// announced as a bare "24.1 C". A unit with no name here — dBm, VAC, a
/// prefixed rpm — is said as its symbol. The names are confined to the
/// spoken label: the visible rows keep the symbols.
pub(crate) fn spoken_unit<'a>(l10n: &'a Localizer, unit: &'a str, value: &str) -> Cow<'a, str> {
    match unit {
        "\u{00B0}C" => return tr!(l10n, "reading-spoken-celsius"),
        "\u{00B0}F" => return tr!(l10n, "reading-spoken-fahrenheit"),
        // A `--unit` label for acidity, as `transform::si_prefix` reads it.
        "pH" => return Cow::Borrowed(unit),
        _ => {}
    }
    if let Some(name) = unit_name(l10n, Scale::None, unit, value) {
        return name;
    }
    let mut chars = unit.chars();
    chars
        .next()
        .and_then(Scale::from_symbol)
        .and_then(|scale| unit_name(l10n, scale, chars.as_str(), value))
        .unwrap_or(Cow::Borrowed(unit))
}

/// A mode's or a sub-value's name as `shown`, with each word that is a unit
/// in its English name (`english`) spoken as the unit's name: "DC mV" as "DC
/// millivolts".
/// Only the English decides which words are units, so a translated word
/// that happens to read like one ("A", "s") is left alone. No number goes
/// before these, so each takes the form a unit's name has after most numbers.
fn spoken_name<'a>(l10n: &'a Localizer, english: &str, shown: Cow<'a, str>) -> Cow<'a, str> {
    let units: Vec<&str> = english
        .split(' ')
        .filter(|w| spoken_unit(l10n, w, "") != *w)
        .collect();
    if units.is_empty() {
        return shown;
    }
    let spoken: Vec<Cow<'_, str>> = shown
        .split(' ')
        .map(|w| {
            if units.contains(&w) {
                spoken_unit(l10n, w, "")
            } else {
                Cow::Borrowed(w)
            }
        })
        .collect();
    Cow::Owned(spoken.join(" "))
}

/// An SI prefix a unit's name can carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scale {
    None,
    Pico,
    Nano,
    Micro,
    Milli,
    Kilo,
    Mega,
    Giga,
}

impl Scale {
    fn from_symbol(c: char) -> Option<Self> {
        Some(match c {
            'p' => Self::Pico,
            'n' => Self::Nano,
            '\u{00B5}' | '\u{03BC}' | 'u' => Self::Micro,
            'm' => Self::Milli,
            'k' => Self::Kilo,
            'M' => Self::Mega,
            'G' => Self::Giga,
            _ => return None,
        })
    }

    /// The `$scale` key the unit messages select on.
    fn key(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Pico => "pico",
            Self::Nano => "nano",
            Self::Micro => "micro",
            Self::Milli => "milli",
            Self::Kilo => "kilo",
            Self::Mega => "mega",
            Self::Giga => "giga",
        }
    }

    /// The prefix's word in the language, empty for none.
    fn word(self, l10n: &Localizer) -> Cow<'_, str> {
        match self {
            Self::None => Cow::Borrowed(""),
            Self::Pico => tr!(l10n, "reading-unit-prefix-pico"),
            Self::Nano => tr!(l10n, "reading-unit-prefix-nano"),
            Self::Micro => tr!(l10n, "reading-unit-prefix-micro"),
            Self::Milli => tr!(l10n, "reading-unit-prefix-milli"),
            Self::Kilo => tr!(l10n, "reading-unit-prefix-kilo"),
            Self::Mega => tr!(l10n, "reading-unit-prefix-mega"),
            Self::Giga => tr!(l10n, "reading-unit-prefix-giga"),
        }
    }
}

/// The name of `base` (V, Ω, Hz…) under `scale`, after `value`; `None` for a
/// base with no name. A percentage takes no prefix.
///
/// One message per base unit, given the prefix's word and the number: the
/// word leads the name. Ohm is also given the prefix's key, for the pairs a
/// language contracts, as English writes kilohm. Joining a prefix to a unit
/// holds in every language the apps speak, where joining other fragments
/// would not (`docs/localization-design.md`).
fn unit_name<'a>(
    l10n: &'a Localizer,
    scale: Scale,
    base: &str,
    value: &str,
) -> Option<Cow<'a, str>> {
    // Built only for a unit with a name: every word of a mode comes here.
    let p = || scale.word(l10n);
    let v = || Arg::decimal(value.to_owned());
    Some(match base {
        "V" => tr!(l10n, "reading-unit-volt", prefix = p(), value = v()),
        "A" => tr!(l10n, "reading-unit-ampere", prefix = p(), value = v()),
        "\u{03A9}" | "\u{2126}" | "ohm" => {
            let key = scale.key();
            tr!(
                l10n,
                "reading-unit-ohm",
                scale = key,
                prefix = p(),
                value = v()
            )
        }
        "Hz" => tr!(l10n, "reading-unit-hertz", prefix = p(), value = v()),
        "F" => tr!(l10n, "reading-unit-farad", prefix = p(), value = v()),
        "S" => tr!(l10n, "reading-unit-siemens", prefix = p(), value = v()),
        "W" => tr!(l10n, "reading-unit-watt", prefix = p(), value = v()),
        "VA" => tr!(l10n, "reading-unit-volt-ampere", prefix = p(), value = v()),
        "var" => tr!(l10n, "reading-unit-var", prefix = p(), value = v()),
        "Wh" => tr!(l10n, "reading-unit-watt-hour", prefix = p(), value = v()),
        "VAh" => tr!(
            l10n,
            "reading-unit-volt-ampere-hour",
            prefix = p(),
            value = v()
        ),
        "H" => tr!(l10n, "reading-unit-henry", prefix = p(), value = v()),
        "s" => tr!(l10n, "reading-unit-second", prefix = p(), value = v()),
        "%" if scale == Scale::None => tr!(l10n, "reading-unit-percent"),
        _ => return None,
    })
}

/// The single order the flags are presented in: [`shown_flags`] draws the
/// badges in it and [`flag_phrases`] speaks them in it, so the two cannot drift
/// apart the way three hand-written lists did.
///
/// `Flag::HvWarning` leads: a hazard is read first.
/// Everything else keeps [`Flag::ALL`] order, which is what the recording
/// panel and the CSV flags column already use.
pub(super) fn badge_order() -> impl Iterator<Item = Flag> {
    std::iter::once(Flag::HvWarning).chain(Flag::ALL.into_iter().filter(|f| *f != Flag::HvWarning))
}

/// The flags of a reading in the order their badges are drawn. `Flag::Dc` has
/// no label ([`Flag::label`]) and paints none.
pub(super) fn shown_flags(m: &Measurement) -> impl Iterator<Item = Flag> {
    badge_order().filter(|flag| m.flags.get(*flag))
}

/// Spoken form of a flag for the screen-reader label.
///
/// `None` where [`Flag::label`] is `None`: the DC/AC distinction rides on the
/// mode field, so announcing it again would be noise.
fn spoken(l10n: &Localizer, flag: Flag) -> Option<Cow<'_, str>> {
    Some(match flag {
        Flag::HvWarning => tr!(l10n, "reading-spoken-hv-warning"),
        Flag::AutoRange => tr!(l10n, "reading-spoken-auto-range"),
        Flag::Hold => tr!(l10n, "reading-spoken-hold"),
        Flag::Rel => tr!(l10n, "reading-spoken-rel"),
        Flag::Min => tr!(l10n, "reading-spoken-min"),
        Flag::Max => tr!(l10n, "reading-spoken-max"),
        Flag::Avg => tr!(l10n, "reading-spoken-avg"),
        Flag::PeakMin => tr!(l10n, "reading-spoken-peak-min"),
        Flag::PeakMax => tr!(l10n, "reading-spoken-peak-max"),
        Flag::LowBattery => tr!(l10n, "reading-spoken-low-battery"),
        Flag::LeadError => tr!(l10n, "reading-spoken-lead-error"),
        Flag::Comp => tr!(l10n, "reading-spoken-comp"),
        Flag::Record => tr!(l10n, "reading-spoken-record"),
        Flag::LoZ => tr!(l10n, "reading-spoken-loz"),
        Flag::AtLoad => tr!(l10n, "reading-spoken-at-load"),
        Flag::Void => tr!(l10n, "reading-spoken-void"),
        Flag::Dc => return None,
    })
}

/// The phrases of the active status flags, in `badge_order()` — the same
/// iterator the badges are drawn from, so what is heard and what is seen are
/// the same flags in the same order.
fn flag_phrases<'a>(
    l10n: &'a Localizer,
    flags: &'a StatusFlags,
) -> impl Iterator<Item = Cow<'a, str>> {
    badge_order()
        .filter(|f| flags.get(*f))
        .filter_map(move |f| spoken(l10n, f))
}

/// Pack a `StatusFlags` into a u32 bitfield for fingerprint hashing. Bit `i`
/// is `Flag::ALL[i]`, so the packing stays stable and stays complete as flags
/// are added rather than relying on struct field order.
fn flags_bits(flags: &StatusFlags) -> u32 {
    // A thirty-third flag would shift straight out of the u32 and silently
    // leave the fingerprint, so widen the packing before adding one.
    const _: () = assert!(StatusFlags::COUNT <= u32::BITS as usize);
    Flag::ALL.iter().enumerate().fold(0u32, |bits, (i, &flag)| {
        bits | ((flags.get(flag) as u32) << i)
    })
}

/// What a new reading must change to be announced at once rather than at
/// the spoken reading's pace (`a11y::Announcer`): its mode, the dial turned.
/// `None` for the placeholder, which is always announced at once.
pub(super) fn live_region_context(measurement: Option<&Measurement>) -> Option<u64> {
    let m = measurement?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    m.mode.hash(&mut h);
    Some(h.finish())
}

/// Build a u64 fingerprint that changes whenever `live_region_label` would
/// produce different output. Lets the spoken reading (`a11y::speak_reading`)
/// skip per-frame `format!`/`String` allocation when the measurement is
/// unchanged.
pub(super) fn live_region_fingerprint(
    l10n: &Localizer,
    measurement: Option<&Measurement>,
    state: ReadingState,
    no_reading: &str,
) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    // The words are the language's: a switch has to rebuild the label.
    l10n.language().id.hash(&mut h);
    // Toggling the transform, or the reading crossing a limit, changes the
    // spoken label without necessarily changing the reading, so both have to
    // be in the fingerprint or the cached announcement would never be rebuilt.
    // How often it is announced changes nothing it says.
    (state.scaled, state.alarm_set, state.alarm).hash(&mut h);
    match measurement {
        None => {
            0u8.hash(&mut h);
            // The placeholder's whole label: one connection issue replacing
            // another has to be announced, not swallowed by a fingerprint
            // that only ever saw "No reading".
            no_reading.hash(&mut h);
        }
        Some(m) => {
            1u8.hash(&mut h);
            hash_value(&m.value, m.display_raw.as_deref(), &mut h);
            m.unit.hash(&mut h);
            m.mode.hash(&mut h);
            m.main_label.hash(&mut h);
            // Sub-values are part of both the spoken label and the visible
            // rows, so a MIN/MAX extreme moving (or its timestamp advancing)
            // has to invalidate the cached announcement even though the live
            // value may be unchanged.
            m.aux_values.len().hash(&mut h);
            for aux in &m.aux_values {
                hash_aux(aux, &mut h);
            }
            flags_bits(&m.flags).hash(&mut h);
        }
    }
    h.finish()
}

/// Feed what is said of a sub-value into a fingerprint: its unit only with a
/// number, as over range a meter can go on switching it.
fn hash_aux(aux: &AuxValue, h: &mut impl Hasher) {
    aux.label.hash(h);
    hash_value(&aux.value, aux.display_raw.as_deref(), h);
    if matches!(aux.value, MeasuredValue::Normal(_)) {
        aux.unit.hash(h);
    }
    aux.elapsed_secs.hash(h);
}

/// Feed one value, the reading's or a sub-value's, into a fingerprint.
///
/// `display_raw` is what is actually formatted for a normal value, so it is
/// hashed too: the fingerprint catches stable-string changes that don't show
/// up in the f64 bits.
fn hash_value(value: &MeasuredValue, display_raw: Option<&str>, h: &mut impl Hasher) {
    match value {
        MeasuredValue::Normal(v) => {
            0u8.hash(h);
            v.to_bits().hash(h);
            display_raw.unwrap_or("").hash(h);
        }
        MeasuredValue::Overload => 1u8.hash(h),
        MeasuredValue::NcvLevel(l) => {
            2u8.hash(h);
            l.hash(h);
        }
        MeasuredValue::NoReading(word) => {
            3u8.hash(h);
            word.hash(h);
        }
        MeasuredValue::Absent => 4u8.hash(h),
        MeasuredValue::Verdict { pass } => {
            5u8.hash(h);
            pass.hash(h);
        }
    }
}

/// `m`'s sub-values, each with the time to show and speak beside it. Several
/// counted over the same span, as an energy and an apparent energy on one
/// timer are, give it once, on the first of them. A missing value has none.
pub(super) fn aux_with_times(
    m: &Measurement,
) -> impl Iterator<Item = (&AuxValue, Option<Elapsed>)> {
    let present = |aux: &AuxValue| !matches!(aux.value, MeasuredValue::Absent);
    m.aux_values.iter().enumerate().map(move |(i, aux)| {
        let given = |time: &Elapsed| {
            matches!(time, Elapsed::Over(_))
                && m.aux_values[..i]
                    .iter()
                    .any(|before| present(before) && before.elapsed_secs.as_ref() == Some(time))
        };
        let time = aux.elapsed_secs.filter(|time| present(aux) && !given(time));
        (aux, time)
    })
}

#[cfg(test)]
mod tests;
