//! The reading as text: the digits drawn at a stable width, and the one-line
//! description a screen reader announces, with the fingerprint that says when
//! it has to be rebuilt.

use super::ReadingState;
use dmm_lib::alarm::Zone;
use dmm_lib::flags::{Flag, StatusFlags};
use dmm_lib::measurement::{AuxValue, MeasuredValue, Measurement, overload_str};
use dmm_lib::text::TextKind;
use dmm_shared::l10n::{Arg, Localizer};
use dmm_shared::tr;
use std::borrow::Cow;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::time::Instant;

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
    phrases.extend(value_phrase(l10n, m, None, state.announce.smaller_units));
    phrases.extend(mode_phrase(l10n, m));
    // Sub-values sit between the mode and the flags. Whether the rows are
    // drawn under the reading or beside it depends on the window, so the
    // spoken order follows neither; it stays put while the layout moves.
    // Without them a UT181A user in MIN/MAX hears only the live value and
    // never the extremes the meter is actually displaying.
    phrases.extend(aux_phrases(l10n, m, state.announce.smaller_units));
    // Speak the same status flags that the visible badge row shows. Without
    // this, a screen reader user toggling HOLD/REL/MIN/MAX/AUTO via the
    // on-device buttons hears the value change but no confirmation that the
    // mode actually flipped.
    phrases.extend(flag_phrases(l10n, &m.flags));
    // Last, after the flags, so it reads as one more badge — which is
    // exactly where the SCALE badge sits on screen.
    phrases.extend(state_phrases(l10n, state));
    phrases.join(&*tr!(l10n, "reading-spoken-separator"))
}

/// The label of a reading after one already heard, as a talking multimeter
/// says it: what changed of the meter's settings, if anything did, then the
/// value behind a bare "AC" or "DC". The mode, the range and HOLD are not
/// said again with every value; what changes the meaning of the number (REL,
/// MIN, MAX) or warns about it is.
pub(super) fn live_region_update(
    l10n: &Localizer,
    m: &Measurement,
    state: ReadingState,
    heard: &Heard,
) -> String {
    let before = &heard.m;
    let mut phrases: Vec<Cow<'_, str>> = Vec::with_capacity(4);
    let new_mode = m.mode != before.mode;
    if new_mode {
        phrases.extend(mode_phrase(l10n, m));
    }
    for flag in badge_order() {
        match (before.flags.get(flag), m.flags.get(flag)) {
            (false, true) if !said_with_the_value(flag) => phrases.extend(spoken(l10n, flag)),
            // A new mode starts without them: nothing was switched off.
            (true, false) if !new_mode => phrases.extend(spoken_off(l10n, flag, &m.flags)),
            _ => {}
        }
    }
    let by_hand = range_by_hand(m, heard);
    if !m.flags.auto_range
        && !new_mode
        && let Some(range) = range_name(m)
    {
        if by_hand && before.flags.auto_range {
            // Right behind "manual range".
            phrases.push(spoken_range(l10n, range));
        } else if heard.range.as_deref().is_some_and(|r| r != range) {
            let range = spoken_range(l10n, range);
            phrases.push(tr!(l10n, "reading-spoken-range", range = range));
        }
    }
    // Whoever picks a range is after its digits, which another unit hides.
    let smaller_units = state.announce.smaller_units && !by_hand;
    let current = if new_mode {
        None
    } else {
        current_kind(l10n, m)
    };
    phrases.extend(value_phrase(l10n, m, current, smaller_units));
    phrases.extend(aux_phrases(l10n, m, smaller_units));
    phrases.extend(
        badge_order()
            .filter(|f| m.flags.get(*f) && said_with_the_value(*f))
            .filter_map(|f| spoken(l10n, f)),
    );
    phrases.extend(state_phrases(l10n, state));
    phrases.join(&*tr!(l10n, "reading-spoken-separator"))
}

/// The range of `m`: as the meter names it, or else its manual. `None` where
/// neither does, as for an overload whose frame leaves the range out.
fn range_name(m: &Measurement) -> Option<&str> {
    Some(&*m.range_label)
        .filter(|r| !r.is_empty())
        .or(m.spec_range)
}

/// Whether the user picked the range `m` is in, `last` being the reading
/// before it: automatic went off, or a manual range changed. HOLD, REL, MIN
/// or MAX may take automatic off as well, which picks none.
fn range_by_hand(m: &Measurement, last: &Heard) -> bool {
    if m.flags.auto_range || m.mode != last.m.mode {
        return false;
    }
    let another_setting = Flag::ALL
        .into_iter()
        .any(|f| is_a_setting(f) && m.flags.get(f) && !last.m.flags.get(f));
    let stepped = last.manual
        && (range_name(m).zip(last.range.as_deref())).is_some_and(|(now, then)| now != then);
    last.by_hand || stepped || (last.m.flags.auto_range && !another_setting)
}

/// A range's name as it is said, "20 volts" for "20.000V"; as written where
/// it is more than a number and a unit.
fn spoken_range<'a>(l10n: &'a Localizer, range: &'a str) -> Cow<'a, str> {
    let unit = range.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
    match range[..range.len() - unit.len()].parse::<f64>() {
        Ok(top) => Cow::Owned(spoken_amount(l10n, &top.to_string(), unit.trim())),
        Err(_) => l10n.label(TextKind::Range, range),
    }
}

/// Whether a flag belongs to every value said, not only to the moment it
/// is set: the number is not the plain live reading, or not to be trusted.
fn said_with_the_value(flag: Flag) -> bool {
    match flag {
        Flag::HvWarning
        | Flag::LeadError
        | Flag::Void
        | Flag::Rel
        | Flag::Min
        | Flag::Max
        | Flag::Avg
        | Flag::PeakMin
        | Flag::PeakMax => true,
        Flag::AutoRange
        | Flag::Hold
        | Flag::LowBattery
        | Flag::Comp
        | Flag::Record
        | Flag::LoZ
        | Flag::Dc => false,
    }
}

/// Whether a flag is one the user sets, by a button on the meter or in the
/// app, rather than one the input or the battery raises.
fn is_a_setting(flag: Flag) -> bool {
    !matches!(
        flag,
        Flag::HvWarning | Flag::LeadError | Flag::Void | Flag::LowBattery | Flag::Dc
    )
}

/// What is said when `flag` goes off, `now` being the flags left: nothing
/// for a warning that ended, or for MAX giving way to MIN, which says itself.
fn spoken_off<'a>(l10n: &'a Localizer, flag: Flag, now: &StatusFlags) -> Option<Cow<'a, str>> {
    const EXTREMES: [Flag; 5] = [
        Flag::Min,
        Flag::Max,
        Flag::Avg,
        Flag::PeakMin,
        Flag::PeakMax,
    ];
    if flag == Flag::AutoRange {
        return Some(tr!(l10n, "reading-spoken-manual-range"));
    }
    let replaced = EXTREMES.contains(&flag) && EXTREMES.iter().any(|f| now.get(*f));
    if replaced || !is_a_setting(flag) {
        return None;
    }
    let name = spoken(l10n, flag)?;
    Some(tr!(l10n, "reading-spoken-off", setting = name))
}

/// "AC", "DC" or "AC+DC" where the mode is that of a unit: "DC" of "DC V".
/// The unit after the value says the rest.
fn current_kind<'a>(l10n: &'a Localizer, m: &'a Measurement) -> Option<Cow<'a, str>> {
    let kind = m
        .mode
        .split(' ')
        .find(|w| matches!(*w, "AC" | "DC" | "AC+DC"))?;
    // As the language writes it, where it keeps the word.
    let shown = l10n.label(TextKind::Mode, &m.mode);
    shown
        .split(' ')
        .any(|w| w == kind)
        .then_some(Cow::Borrowed(kind))
}

/// What was last announced, which the next reading is said against.
#[derive(Debug, Clone)]
pub(super) struct Heard {
    m: Measurement,
    scaled: bool,
    alarm: Option<Zone>,
    /// Volts under which one value is as good as another
    /// (`AnnouncePolicy::quiet_below_mv`).
    quiet_below: f64,
    /// The range was taken off automatic in this mode, so that a change of
    /// it is the user's. A meter that never says "auto" may still be.
    manual: bool,
    /// The user picked the range ([`range_by_hand`]).
    by_hand: bool,
    /// The last range named in this mode ([`range_name`]).
    range: Option<Cow<'static, str>>,
    /// The unit and decimals of the last digits seen, which tell one manual
    /// range from another on a meter that does not name it.
    digits: (Cow<'static, str>, usize),
}

impl Heard {
    /// `m` as it would be remembered, after `last`.
    pub(super) fn new(m: &Measurement, state: ReadingState, last: Option<&Heard>) -> Self {
        let last = last.filter(|l| l.m.mode == m.mode);
        let digits = match (&m.value, last) {
            // An overload has none: the range is as it was.
            (MeasuredValue::Normal(_), _) | (_, None) => (m.unit.clone(), decimals(m)),
            (_, Some(last)) => last.digits.clone(),
        };
        let range = match m.spec_range {
            _ if !m.range_label.is_empty() => Some(m.range_label.clone()),
            Some(range) => Some(Cow::Borrowed(range)),
            None => last.and_then(|l| l.range.clone()),
        };
        Self {
            by_hand: last.is_some_and(|l| range_by_hand(m, l)),
            range,
            m: m.clone(),
            scaled: state.scaled,
            alarm: state.alarm,
            // A software scale makes something else of the volts.
            quiet_below: if state.scaled {
                0.0
            } else {
                f64::from(state.announce.quiet_below_mv) / 1e3
            },
            manual: !m.flags.auto_range && last.is_some_and(|l| l.manual || l.m.flags.auto_range),
            digits,
        }
    }

    /// What a new reading must change to be announced at once, over what is
    /// being said, rather than at the spoken reading's pace
    /// (`a11y::Announcer`): the meter's settings, a button pressed.
    pub(super) fn context(&self) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.m.mode.hash(&mut h);
        for flag in Flag::ALL.into_iter().filter(|f| is_a_setting(*f)) {
            self.m.flags.get(flag).hash(&mut h);
        }
        if self.manual {
            // An overload names its range but has no digits to tell it by.
            match &self.range {
                Some(range) => range.hash(&mut h),
                None => self.digits.hash(&mut h),
            }
        }
        h.finish()
    }

    /// Whether this reading differs from the one `heard` by no more than a
    /// steady input, or none, wanders on its own.
    pub(super) fn flickers_from(&self, heard: &Heard) -> bool {
        self.same_state(heard) && self.values_near(heard, 0.005, 3.0)
    }

    /// Whether nothing but the values differs.
    pub(super) fn same_state(&self, heard: &Heard) -> bool {
        self.scaled == heard.scaled
            && self.alarm == heard.alarm
            && self.m.mode == heard.m.mode
            && flags_bits(&self.m.flags) == flags_bits(&heard.m.flags)
    }

    /// Whether each value is within `fraction` of itself in `other`, or
    /// `digits` of its last digit, or both are what open leads pick up.
    fn values_near(&self, other: &Heard, fraction: f64, digits: f64) -> bool {
        let (now, then) = (&self.m, &other.m);
        let near = |mode: &str, a: (&MeasuredValue, &str, Option<&str>), b| {
            // A mode of millivolts is there to measure as little.
            let open = if mode.contains("mV") {
                0.0
            } else {
                self.quiet_below
            };
            near(a, b, fraction, digits, open)
        };
        near(
            &now.mode,
            (&now.value, &now.unit, now.display_raw.as_deref()),
            (&then.value, &then.unit),
        ) && now.aux_values.len() == then.aux_values.len()
            && now.aux_values.iter().zip(&then.aux_values).all(|(a, b)| {
                a.label == b.label
                    && near(
                        &a.label,
                        (&a.value, a.unit_or(&now.unit), a.display_raw.as_deref()),
                        (&b.value, b.unit_or(&then.unit)),
                    )
            })
    }
}

/// The digits after the point of the reading as shown.
fn decimals(m: &Measurement) -> usize {
    let digits = m.display_raw.as_deref().map_or("", str::trim);
    digits.split_once('.').map_or(0, |(_, after)| after.len())
}

/// Whether the readings are done moving: a run of them, each near the first.
#[derive(Debug, Clone)]
pub(super) struct Settling {
    /// The first reading of the run, and when it came.
    first: Heard,
    since: f64,
    latest: Instant,
    latest_at: f64,
    /// When the values left the ones last announced.
    left_at: Option<f64>,
}

impl Settling {
    /// How long a value has to stay, which takes a second reading at the
    /// slowest sample interval too. A meter reads 2 to 10 times a second.
    const STAYS: f64 = 0.4;
    /// A value that never stays is announced this often all the same.
    const GIVE_UP: f64 = 10.0;

    /// After the reading `now`, drawn at `time`; the same one drawn again
    /// changes nothing.
    pub(super) fn next(
        last: Option<Arc<Self>>,
        now: &Heard,
        heard: Option<&Heard>,
        time: f64,
    ) -> Arc<Self> {
        if let Some(last) = &last
            && last.latest == now.m.timestamp
        {
            return Arc::clone(last);
        }
        let left_at = heard
            .filter(|heard| !now.flickers_from(heard))
            .map(|_| last.as_ref().and_then(|l| l.left_at).unwrap_or(time));
        let run =
            last.filter(|l| now.m.mode == l.first.m.mode && now.values_near(&l.first, 0.02, 5.0));
        let (first, since) = match run {
            Some(run) => (run.first.clone(), run.since),
            None => (now.clone(), time),
        };
        Arc::new(Self {
            first,
            since,
            latest: now.m.timestamp,
            latest_at: time,
            left_at,
        })
    }

    pub(super) fn settled(&self) -> bool {
        self.latest_at - self.since >= Self::STAYS
            || (self.left_at).is_some_and(|at| self.latest_at - at >= Self::GIVE_UP)
    }
}

/// Whether `now` is `then` for a listener: within `fraction` of it or
/// `last_digits` of its last digit, or both under `open` volts.
fn near(
    (now, unit, digits): (&MeasuredValue, &str, Option<&str>),
    (then, then_unit): (&MeasuredValue, &str),
    fraction: f64,
    last_digits: f64,
    open: f64,
) -> bool {
    let (MeasuredValue::Normal(now), MeasuredValue::Normal(then)) = (now, then) else {
        // Not numbers: the same overload, level or word, or something new.
        let key = |v: &MeasuredValue| {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            hash_value(v, None, &mut h);
            h.finish()
        };
        return key(now) == key(then);
    };
    let (base, scale) = base_and_factor(unit);
    let (then_base, then_scale) = base_and_factor(then_unit);
    if base != then_base {
        return false;
    }
    let last_digit = digits
        .and_then(|d| d.trim().split_once('.'))
        .map_or(0.0, |(_, after)| 0.1f64.powi(after.len() as i32) * scale);
    let (now, then) = (now * scale, then * then_scale);
    if base == "V" && now.abs() < open && then.abs() < open {
        return true;
    }
    let band = (then.abs() * fraction).max(last_digit * last_digits);
    // A hair over, for the rounding of the subtraction.
    (now - then).abs() <= band * (1.0 + 1e-9)
}

/// A unit's base and what one of it is in that: "mV" is "V" and 0.001.
fn base_and_factor(unit: &str) -> (&str, f64) {
    let base = dmm_lib::transform::base_unit(unit);
    let factor = if base == unit {
        1.0
    } else {
        unit.chars()
            .next()
            .and_then(Scale::from_symbol)
            .map_or(1.0, Scale::factor)
    };
    (base, factor)
}

/// The value `digits` of `unit` as it is said: below 1, with `smaller_units`,
/// in the next smaller unit with the same last digit, "2.4 millivolts" for
/// 0.0024 V, quicker to hear than its zeros.
fn said_amount(
    l10n: &Localizer,
    value: &MeasuredValue,
    digits: &str,
    unit: &str,
    smaller_units: bool,
) -> String {
    match in_smaller_unit(value, digits, unit).filter(|_| smaller_units) {
        Some((digits, unit)) => spoken_amount(l10n, &digits, &unit),
        None => spoken_amount(l10n, digits, unit),
    }
}

/// A value below 1 and its unit, a thousandth of `unit`; `None` where that is
/// no unit people use, or the value is said well enough as it is.
fn in_smaller_unit(value: &MeasuredValue, digits: &str, unit: &str) -> Option<(String, String)> {
    let MeasuredValue::Normal(v) = value else {
        return None;
    };
    let decimals = digits.trim().split_once('.')?.1.len();
    if v.abs() >= 1.0 {
        return None;
    }
    let base = dmm_lib::transform::base_unit(unit);
    let prefix = match (unit.strip_suffix(base)?, base) {
        ("", "V" | "A" | "F" | "H") => "m",
        ("k", "V" | "A" | "\u{03A9}" | "\u{2126}" | "Hz") => "",
        ("M", "V" | "\u{03A9}" | "\u{2126}" | "Hz") => "k",
        ("G", "\u{03A9}" | "\u{2126}" | "Hz") => "M",
        // Picofarads are common, and a tenth of a millivolt is said as one.
        ("m", "F" | "H") => "\u{00B5}",
        ("\u{00B5}" | "\u{03BC}" | "u", "F" | "H") => "n",
        ("n", "F") => "p",
        _ => return None,
    };
    let decimals = decimals.saturating_sub(3);
    let shown = format!("{:.decimals$}", v * 1e3);
    // No minus before a zero.
    let zero = shown.chars().all(|c| matches!(c, '-' | '0' | '.'));
    let shown = if zero {
        shown.trim_start_matches('-').to_owned()
    } else {
        shown
    };
    Some((shown, format!("{prefix}{base}")))
}

/// The value with its unit, `kind` before it; `None` in a frame with no main
/// reading.
fn value_phrase<'a>(
    l10n: &'a Localizer,
    m: &'a Measurement,
    kind: Option<Cow<'a, str>>,
    smaller_units: bool,
) -> Option<Cow<'a, str>> {
    let value = match &m.value {
        MeasuredValue::Overload => tr!(l10n, "reading-spoken-overload"),
        MeasuredValue::NcvLevel(l) => tr!(l10n, "reading-spoken-ncv", level = *l),
        MeasuredValue::NoReading(word) => spoken_no_reading(l10n, word),
        MeasuredValue::Normal(_) => Cow::Owned(format_value_display(m).trim().to_string()),
        // Nothing to say before the mode: the sub-values carry it.
        MeasuredValue::Verdict { .. } | MeasuredValue::Absent => return None,
    };
    if value.is_empty() {
        return None;
    }
    let value = said_amount(l10n, &m.value, &value, &m.unit, smaller_units);
    // Spoken where it is drawn, ahead of the digits — and, as there, not for
    // a frame without its main reading.
    let label = match m.main_label.filter(|_| m.has_main_reading()) {
        Some(label) => Some(l10n.main_label(label)),
        None => kind.filter(|_| matches!(m.value, MeasuredValue::Normal(_))),
    };
    Some(match label {
        Some(label) => tr!(
            l10n,
            "reading-spoken-labelled",
            label = label,
            value = value
        ),
        None => Cow::Owned(value),
    })
}

/// The mode, its units by name.
fn mode_phrase<'a>(l10n: &'a Localizer, m: &'a Measurement) -> Option<Cow<'a, str>> {
    // "Auto" with no function lit is both the word and the mode; saying it
    // twice reads as two things.
    let mode_is_the_word = matches!(m.value, MeasuredValue::NoReading(word) if word == m.mode);
    (!m.mode.is_empty() && !mode_is_the_word)
        .then(|| spoken_mode(l10n, &m.mode, l10n.label(TextKind::Mode, &m.mode)))
}

/// Each sub-value after its name.
fn aux_phrases<'a>(
    l10n: &'a Localizer,
    m: &'a Measurement,
    smaller_units: bool,
) -> impl Iterator<Item = Cow<'a, str>> {
    m.present_aux().map(move |aux| {
        let shown = spoken_aux_value(l10n, aux);
        let unit = aux.unit_or(&m.unit);
        let value = said_amount(l10n, &aux.value, &shown, unit, smaller_units);
        let label = l10n.label(TextKind::Aux, &aux.label);
        match aux.elapsed_secs {
            // The visible row ends in "@12s"; spelling it out is the only
            // way an AT user learns *when* a MIN/MAX extreme was caught,
            // which is half of what those readings mean.
            Some(secs) => tr!(
                l10n,
                "reading-spoken-labelled-at",
                label = label,
                value = value,
                seconds = secs
            ),
            None => tr!(
                l10n,
                "reading-spoken-labelled",
                label = label,
                value = value
            ),
        }
    })
}

/// The app's own badges: that the reading is scaled in software, without
/// which a screen reader user cannot tell it from one the meter produced,
/// and the alarm's verdict, the HI LIMIT / LO LIMIT badge.
fn state_phrases(l10n: &Localizer, state: ReadingState) -> impl Iterator<Item = Cow<'_, str>> {
    let scaled = state.scaled.then(|| tr!(l10n, "reading-spoken-scaled"));
    let alarm = match state.alarm {
        Some(Zone::Above) => Some(tr!(l10n, "reading-spoken-above")),
        Some(Zone::Below) => Some(tr!(l10n, "reading-spoken-below")),
        Some(Zone::Inside) | None => None,
    };
    scaled.into_iter().chain(alarm)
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

/// Spoken form of a sub-value: the parsed value decides, so an overloaded
/// sub-value is announced as "overload" rather than the letters "O L".
fn spoken_aux_value<'a>(l10n: &'a Localizer, aux: &'a AuxValue) -> Cow<'a, str> {
    match &aux.value {
        MeasuredValue::Overload => tr!(l10n, "reading-spoken-overload"),
        MeasuredValue::NoReading(word) => spoken_no_reading(l10n, word),
        _ => aux.value_str(),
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

/// The mode's name as `shown`, with each word that is a unit in its English
/// name (`english`) spoken as the unit's name: "DC mV" as "DC millivolts".
/// Only the English decides which words are units, so a translated word
/// that happens to read like one ("A", "s") is left alone. No number goes
/// before these, so each takes the form a unit's name has after most numbers.
fn spoken_mode<'a>(l10n: &'a Localizer, english: &str, shown: Cow<'a, str>) -> Cow<'a, str> {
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

    fn factor(self) -> f64 {
        match self {
            Self::None => 1.0,
            Self::Pico => 1e-12,
            Self::Nano => 1e-9,
            Self::Micro => 1e-6,
            Self::Milli => 1e-3,
            Self::Kilo => 1e3,
            Self::Mega => 1e6,
            Self::Giga => 1e9,
        }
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
        "H" => tr!(l10n, "reading-unit-henry", prefix = p(), value = v()),
        "s" => tr!(l10n, "reading-unit-second", prefix = p(), value = v()),
        "%" if scale == Scale::None => tr!(l10n, "reading-unit-percent"),
        _ => return None,
    })
}

/// The single order the flags are presented in: `show_flags` paints the
/// badges in it ([`ShownBadges::iter`]) and `flag_phrases` speaks them in it,
/// so the two cannot drift apart the way three hand-written lists did.
///
/// `Flag::HvWarning` leads — see the hazard-first comment in `show_flags`.
/// Everything else keeps [`Flag::ALL`] order, which is what the recording
/// panel and the CSV flags column already use.
pub(super) fn badge_order() -> impl Iterator<Item = Flag> {
    std::iter::once(Flag::HvWarning).chain(Flag::ALL.into_iter().filter(|f| *f != Flag::HvWarning))
}

/// The meter's badges on a reading: its set flags that have a label
/// ([`Flag::label`]; `Flag::Dc` has none and paints no badge), a bit each.
///
/// `show_flags` paints these and the big meter's fit is keyed on them, so
/// the fit cannot be left sized for a row of badges other than the one
/// drawn. The app's own badges are not here: the scale's and the alarm's
/// slot follow [`super::ReadingState`], which the fit keys on its own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub(crate) struct ShownBadges(u16);

impl ShownBadges {
    fn bit(flag: Flag) -> u16 {
        // A seventeenth flag would shift straight out of the u16.
        const _: () = assert!(StatusFlags::COUNT <= u16::BITS as usize);
        1 << flag as u16
    }

    /// The badges in the order they are drawn: [`badge_order`]'s.
    pub(super) fn iter(self) -> impl Iterator<Item = Flag> {
        badge_order().filter(move |f| self.0 & Self::bit(*f) != 0)
    }
}

/// The badges `m` shows; see [`ShownBadges`].
pub(crate) fn shown_badges(m: &Measurement) -> ShownBadges {
    ShownBadges(
        Flag::ALL
            .into_iter()
            .filter(|f| m.flags.get(*f) && f.label().is_some())
            .fold(0, |bits, f| bits | ShownBadges::bit(f)),
    )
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
        Flag::Void => tr!(l10n, "reading-spoken-void"),
        Flag::Dc => return None,
    })
}

/// The phrases of the active status flags, in `badge_order()` — the same
/// iterator `show_flags` paints from, so what is heard and what is seen are
/// the same flags in the same order.
fn flag_phrases<'a>(
    l10n: &'a Localizer,
    flags: &'a StatusFlags,
) -> impl Iterator<Item = Cow<'a, str>> {
    badge_order()
        .filter(|f| flags.get(*f))
        .filter_map(move |f| spoken(l10n, f))
}

/// Pack a `StatusFlags` into a u16 bitfield for fingerprint hashing. Bit `i`
/// is `Flag::ALL[i]`, so the packing stays stable and stays complete as flags
/// are added rather than relying on struct field order.
fn flags_bits(flags: &StatusFlags) -> u16 {
    // A seventeenth flag would shift straight out of the u16 and silently
    // leave the fingerprint, so widen the packing before adding one.
    const _: () = assert!(StatusFlags::COUNT <= u16::BITS as usize);
    Flag::ALL.iter().enumerate().fold(0u16, |bits, (i, &flag)| {
        bits | ((flags.get(flag) as u16) << i)
    })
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
    // How often it is announced changes nothing it says; in which units does.
    (state.scaled, state.alarm_set, state.alarm).hash(&mut h);
    state.announce.smaller_units.hash(&mut h);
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
                aux.label.hash(&mut h);
                hash_value(&aux.value, aux.display_raw.as_deref(), &mut h);
                aux.unit.hash(&mut h);
                aux.elapsed_secs.hash(&mut h);
            }
            flags_bits(&m.flags).hash(&mut h);
            // An overload looks the same in every range.
            if !m.flags.auto_range {
                range_name(m).hash(&mut h);
            }
        }
    }
    h.finish()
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

/// Right-align a sub-value to the primary reading's 7-character width.
///
/// Same reasoning as [`format_display_raw`]: every caller draws this with
/// `FontId::monospace`, so a fixed width keeps the digits from shifting
/// sideways between frames and lines the sub-value rows up with each other.
pub(super) fn format_aux_value(aux: &AuxValue) -> String {
    format!("{:>7}", aux.value_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display::tests::aux;

    /// The plain placeholder's English.
    const NO_READING_TITLE: &str = "No reading";

    fn en() -> std::sync::Arc<Localizer> {
        crate::l10n::english()
    }

    /// The CMS101's DC V reading of `v` with `digits` after the point.
    fn dc(v: f64, digits: usize) -> Measurement {
        let flags = StatusFlags {
            auto_range: true,
            dc: true,
            ..StatusFlags::default()
        };
        let mut m = Measurement::test_fixture(MeasuredValue::Normal(v), "V", flags);
        m.range_label = "".into();
        m.display_raw = Some(format!("{v:.digits$}"));
        m
    }

    /// What is said of `now` after `then`, and whether it interrupts and
    /// whether it is a flicker.
    fn after(then: &Measurement, now: &Measurement) -> (String, bool, bool) {
        let then = Heard::new(then, ReadingState::PLAIN, None);
        let heard = Heard::new(now, ReadingState::PLAIN, Some(&then));
        (
            live_region_update(&en(), now, ReadingState::PLAIN, &then),
            heard.context() != then.context(),
            heard.flickers_from(&then),
        )
    }

    /// The mode and the range are said when they change, and only then.
    #[test]
    fn a_setting_is_said_when_it_changes() {
        let open = dc(0.00023, 5);
        let say = |m: &Measurement, what: &str, interrupts: bool| {
            let (said, now, _) = after(&open, m);
            assert_eq!((said.as_str(), now), (what, interrupts));
        };
        say(&dc(1.2512, 4), "DC 1.2512 volts", false);
        let mut m = dc(0.0051, 4);
        m.mode = "AC V".into();
        say(&m, "AC volts, 5.1 millivolts", true);
        // A meter's millivolts function, against volts said in millivolts.
        let mut m = dc(0.23, 3);
        (m.mode, m.unit) = ("DC mV".into(), "mV".into());
        say(&m, "DC millivolts, 0.230 millivolts", true);
        assert_eq!(after(&m, &open).0, "DC volts, 0.23 millivolts");
        let mut m = dc(0.00023, 5);
        m.flags.auto_range = false;
        say(&m, "manual range, DC 0.00023 volts", true);
        m.range_label = "22V".into();
        say(&m, "manual range, 22 volts, DC 0.00023 volts", true);
        let mut m = dc(0.00023, 5);
        m.flags.hold = true;
        say(&m, "hold, DC 0.23 millivolts", true);
        assert_eq!(after(&m, &open).0, "hold off, DC 0.23 millivolts");
        let mut max = dc(1.2, 4);
        max.flags.max = true;
        say(&max, "DC 1.2000 volts, maximum", true);
        let mut min = dc(1.1, 4);
        min.flags.min = true;
        assert_eq!(after(&max, &min).0, "DC 1.1000 volts, minimum");
        let mut m = dc(0.00023, 5);
        m.flags.low_battery = true;
        say(&m, "low battery, DC 0.23 millivolts", false);
        // No main unit's kind to say.
        let mut ohms = dc(4.6, 1);
        (ohms.mode, ohms.unit) = ("Ω".into(), "kΩ".into());
        assert_eq!(after(&ohms, &ohms).0, "4.6 kilohms");
    }

    /// A CMS101's range key: each range by name, the values as the meter
    /// shows them, and smaller units again once the range is automatic.
    #[test]
    fn a_range_picked_by_hand_is_named() {
        let at = |v: f64, digits: usize, range: &'static str, auto: bool| {
            let mut m = dc(v, digits);
            m.spec_range = Some(range);
            m.flags.auto_range = auto;
            m
        };
        let mut over = at(0.0, 2, "200.00V", false);
        (over.value, over.display_raw) = (MeasuredValue::Overload, None);
        let mut unnamed = over.clone();
        unnamed.spec_range = None;
        let mut heard = Heard::new(&at(0.0003, 4, "2.0000V", true), ReadingState::PLAIN, None);
        for (m, want, interrupts) in [
            (at(1.5, 3, "20.000V", true), "DC 1.500 volts", false),
            (
                at(0.0, 3, "20.000V", false),
                "manual range, 20 volts, DC 0.000 volts",
                true,
            ),
            (at(0.012, 3, "20.000V", false), "DC 0.012 volts", false),
            (over, "range 200 volts, overload volts", true),
            (unnamed, "overload volts", false),
            (at(0.0, 2, "200.00V", false), "DC 0.00 volts", false),
            (
                at(0.0, 1, "1000.0V", false),
                "range 1000 volts, DC 0.0 volts",
                true,
            ),
            (
                at(0.0003, 4, "2.0000V", true),
                "auto range, DC 0.3 millivolts",
                true,
            ),
        ] {
            let now = Heard::new(&m, ReadingState::PLAIN, Some(&heard));
            let said = live_region_update(&en(), &m, ReadingState::PLAIN, &heard);
            assert_eq!(said, want);
            assert_eq!(now.context() != heard.context(), interrupts, "{want}");
            heard = now;
        }
        // HOLD takes automatic off too, and leaves the units alone.
        let mut held = at(0.0003, 4, "2.0000V", false);
        held.flags.hold = true;
        let said = live_region_update(&en(), &held, ReadingState::PLAIN, &heard);
        assert_eq!(said, "hold, manual range, DC 0.3 millivolts");
        // A mode with one range, which has no automatic, says none.
        let mut ac = at(0.02, 2, "200.00mV", false);
        (ac.mode, ac.unit) = ("AC mV".into(), "mV".into());
        let said = live_region_update(&en(), &ac, ReadingState::PLAIN, &heard);
        assert_eq!(said, "AC millivolts, 0.02 millivolts");
    }

    /// Once the user took the range off automatic, the digits show it step
    /// on a meter that names no range; before that the meter does it itself.
    #[test]
    fn a_manual_range_step_interrupts_and_an_automatic_one_does_not() {
        assert!(!after(&dc(0.5, 5), &dc(1.2, 4)).1);
        let mut manual = dc(1.2, 4);
        manual.flags.auto_range = false;
        let auto = Heard::new(&dc(1.2, 4), ReadingState::PLAIN, None);
        let taken = Heard::new(&manual, ReadingState::PLAIN, Some(&auto));
        let mut step = dc(1.2, 3);
        step.flags.auto_range = false;
        let stepped = Heard::new(&step, ReadingState::PLAIN, Some(&taken));
        assert_ne!(stepped.context(), taken.context());
        let mut over = manual.clone();
        (over.value, over.display_raw) = (MeasuredValue::Overload, None);
        let over = Heard::new(&over, ReadingState::PLAIN, Some(&taken));
        assert_eq!(over.context(), taken.context());
        // The same frame again, now that it was announced.
        let again = Heard::new(&manual, ReadingState::PLAIN, Some(&taken));
        assert_eq!(again.context(), taken.context());
    }

    /// Open leads and a steady battery wander unsaid; touching the battery,
    /// letting go of it and a real change are said.
    #[test]
    fn only_a_real_change_is_worth_saying() {
        let flicker = |then: &Measurement, now: &Measurement| after(then, now).2;
        assert!(flicker(&dc(0.00023, 5), &dc(-0.00041, 5)));
        assert!(flicker(&dc(1.2512, 4), &dc(1.2509, 4)));
        assert!(flicker(&dc(-0.0191, 4), &dc(0.0635, 4)), "handled");
        assert!(!flicker(&dc(0.0635, 4), &dc(0.1201, 4)));
        assert!(!flicker(&dc(0.00023, 5), &dc(1.2512, 4)));
        assert!(!flicker(&dc(1.2512, 4), &dc(0.00023, 5)));
        assert!(!flicker(&dc(1.2512, 4), &dc(1.3, 4)));
        let mut milli = dc(1250.9, 1);
        milli.unit = "mV".into();
        assert!(flicker(&dc(1.2512, 4), &milli), "the same in another unit");
        let amps = |v| {
            let mut m = dc(v, 2);
            (m.mode, m.unit) = ("DC A".into(), "A".into());
            m
        };
        assert!(flicker(&amps(0.0), &amps(-0.03)));
        assert!(!flicker(&amps(0.0), &amps(0.05)));
        let mut over = dc(0.0, 4);
        over.value = MeasuredValue::Overload;
        assert!(flicker(&over, &over));
        assert!(!flicker(&dc(1.2, 4), &over));
    }

    /// The limit is the user's, and a mode of millivolts has none.
    #[test]
    fn the_open_leads_limit_is_a_setting() {
        let near = |quiet_below: u32, mode: &str| {
            let mut state = ReadingState::PLAIN;
            state.announce = state.announce.quiet_below(quiet_below);
            let heard = |v| {
                let mut m = dc(v, 4);
                m.mode = mode.to_owned().into();
                Heard::new(&m, state, None)
            };
            heard(0.0301).flickers_from(&heard(0.0022))
        };
        assert!(near(100, "DC V") && near(50, "AC V"));
        assert!(!near(10, "DC V") && !near(0, "DC V") && !near(100, "DC mV"));
    }

    #[test]
    fn values_below_one_are_said_in_smaller_units() {
        let say = |v: f64, digits: usize, unit: &str, smaller: bool| {
            let shown = format!("{v:.digits$}");
            said_amount(&en(), &MeasuredValue::Normal(v), &shown, unit, smaller)
        };
        for (v, digits, unit, want) in [
            (0.105, 4, "V", "105.0 millivolts"),
            (0.0024, 4, "V", "2.4 millivolts"),
            (-0.0191, 4, "V", "-19.1 millivolts"),
            (0.00023, 5, "V", "0.23 millivolts"),
            (-0.0, 4, "V", "0.0 millivolts"),
            (0.03, 2, "A", "30 milliamps"),
            (0.47, 3, "k\u{03A9}", "470 ohms"),
            (0.47, 3, "M\u{03A9}", "470 kilohms"),
            (0.06, 3, "kHz", "60 hertz"),
            (0.1, 4, "\u{00B5}F", "100.0 nanofarads"),
            (0.047, 3, "nF", "47 picofarads"),
            // As they are.
            (1.0, 4, "V", "1.0000 volts"),
            (0.4, 1, "\u{03A9}", "0.4 ohms"),
            (0.5, 1, "mV", "0.5 millivolts"),
            (0.5, 1, "Hz", "0.5 hertz"),
        ] {
            assert_eq!(say(v, digits, unit, true), want);
        }
        assert_eq!(say(0.105, 3, "V", false), "0.105 volts");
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
        let mut m =
            Measurement::test_fixture(MeasuredValue::NcvLevel(3), "", StatusFlags::default());
        m.display_raw = Some("  1.234".to_string());
        assert_eq!(format_value_display(&m).trim(), "NCV 3");
    }

    /// Normal readings must still take the meter's own digits — that is what
    /// holds the on-screen width steady between frames.
    #[test]
    fn normal_still_prefers_display_raw() {
        let m =
            Measurement::test_fixture(MeasuredValue::Normal(5.678), "V", StatusFlags::default());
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
        let mut m =
            Measurement::test_fixture(MeasuredValue::Normal(1.0), "V", StatusFlags::default());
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
        // changes the packed u16. Catches accidental bit collisions.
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
        assert_eq!(label, "DC 1.6112 volts, AC+DC volts, AC 12.3 millivolts");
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
        assert_eq!(label, "AC+DC volts, AC 12.3 millivolts");

        // As the decoder sends it, named DC on both kinds of frame: with no
        // DC value there is nothing for the name to name.
        m.main_label = Some(dmm_lib::measurement::MainLabel::Dc);
        let label = live_region_label(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE);
        assert_eq!(label, "AC+DC volts, AC 12.3 millivolts");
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
        max.elapsed_secs = Some(12);
        let mut min = aux("Min", "4.1200", "");
        min.elapsed_secs = Some(1);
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

    /// The unit falls back to the main reading's when the sub-value doesn't
    /// carry its own (MIN/MAX), and an overloaded sub-value is spoken as a
    /// word rather than as the letters "O L".
    #[test]
    fn live_region_label_speaks_aux_fallback_unit_and_overload() {
        let mut m =
            Measurement::test_fixture(MeasuredValue::Normal(4.9871), "V", StatusFlags::default());
        let mut max = aux("Max", "5.0123", "");
        max.elapsed_secs = Some(12);
        let mut min = aux("Min", "0", "");
        min.value = MeasuredValue::Overload;
        m.aux_values = vec![max, min];

        let label = live_region_label(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE);
        assert!(label.contains("Max 5.0123 volts"), "got {label:?}");
        assert!(label.contains("Min overload volts"), "got {label:?}");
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
            ("\u{00B5}A", "12.3", "microamps"),
            ("uA", "12.3", "microamps"),
            ("\u{03A9}", "1", "ohm"),
            ("k\u{03A9}", "2.200", "kilohms"),
            ("M\u{03A9}", "1", "megohm"),
            ("G\u{03A9}", "1.5", "gigaohms"),
            ("kHz", "1.000", "kilohertz"),
            ("nF", "470", "nanofarads"),
            ("nS", "5.0", "nanosiemens"),
            ("mVA", "1.5", "millivolt-amps"),
            ("mH", "1", "millihenry"),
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
            spoken_mode(&en, "AC V Hz", "AC V Hz".into()),
            "AC volts hertz"
        );
        assert_eq!(spoken_mode(&en, "Diode", "Diode".into()), "Diode");
        // Only words that are units in the English are named: a translated
        // label's "A" that the English does not have stays a word.
        assert_eq!(spoken_mode(&en, "DC V", "A DC V".into()), "A DC volts");
        assert_eq!(spoken_mode(&en, "DC A", "CC A".into()), "CC amps");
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
            spoken_mode(&fr, "AC V Hz", "AC V Hz".into()),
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
        let mut m =
            Measurement::test_fixture(MeasuredValue::Normal(1.0), "V", StatusFlags::default());
        let bare = live_region_fingerprint(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE);

        m.aux_values = vec![aux("Max", "5.0123", "")];
        let with_aux =
            live_region_fingerprint(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE);
        assert_ne!(bare, with_aux, "a sub-value appearing must be noticed");

        m.aux_values[0] = aux("Max", "5.0456", "");
        let moved = live_region_fingerprint(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE);
        assert_ne!(with_aux, moved, "a sub-value changing must be noticed");

        m.aux_values[0].elapsed_secs = Some(12);
        let stamped =
            live_region_fingerprint(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE);
        assert_ne!(moved, stamped, "the @Ns column changing must be noticed");

        m.aux_values[0].label = "Min".into();
        assert_ne!(
            stamped,
            live_region_fingerprint(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE),
            "a relabelled sub-value must be noticed"
        );
    }

    /// The sub-value rows are monospace, so a fixed width keeps the digits
    /// from shifting sideways as the reading changes.
    #[test]
    fn format_aux_value_pads_to_the_reading_width() {
        assert_eq!(
            format_aux_value(&aux("Frequency", "50.01", "Hz")),
            "  50.01"
        );
        let mut over = aux("Max", "0", "");
        over.value = MeasuredValue::Overload;
        assert_eq!(format_aux_value(&over), "     OL");
    }

    /// The SCALE badge is visual; the spoken label is how an AT user learns
    /// the reading has been through a software transform.
    #[test]
    fn the_live_region_label_says_when_the_reading_is_software_scaled() {
        let m =
            Measurement::test_fixture(MeasuredValue::Normal(12.34), "A", StatusFlags::default());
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
        let m =
            Measurement::test_fixture(MeasuredValue::Normal(12.34), "A", StatusFlags::default());
        assert_ne!(
            live_region_fingerprint(&en(), Some(&m), ReadingState::PLAIN, NO_READING_TITLE),
            live_region_fingerprint(&en(), Some(&m), ReadingState::SCALED, NO_READING_TITLE)
        );
    }

    /// The HI LIMIT badge is visual too, so a breach is spoken, and moves
    /// the fingerprint so the announcement is rebuilt.
    #[test]
    fn the_live_region_says_when_the_reading_is_past_a_limit() {
        let m =
            Measurement::test_fixture(MeasuredValue::Normal(12.34), "A", StatusFlags::default());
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
        max.elapsed_secs = Some(1);
        let mut min = aux("Min", "0", "");
        min.value = MeasuredValue::Overload;
        min.elapsed_secs = Some(12);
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
             Min overload degrees C at 12 seconds, T2 22.00 degrees F, maximum, \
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
            "no reading (----) volts, DC volts, below the low limit"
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
}
