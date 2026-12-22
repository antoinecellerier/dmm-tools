//! Old digits under a new range's unit.
//!
//! While a UT61+ or an OWON meter ranges, it can go on sending the last
//! range's digits with the new range's code: a UT161E whose leads had just
//! been shorted sent 14.264 with the MΩ range, then the same digits with
//! each kΩ range on the way down (ut61-family spec §5.10, owon spec §6.5).
//! Nothing in the frame marks them, and the unit comes from the range code,
//! so they would read as 14.264 kΩ, a value never measured.

use crate::error::{Error, Result};
use crate::measurement::{MeasuredValue, Measurement};
use log::debug;
use std::time::{Duration, Instant};

/// How long a range is kept before repeated digits count as measured in it:
/// a 1.0000 MΩ resistor fitted between two readings in place of a 1.0000 kΩ
/// one sends the same digits. In the captures a meter on its way through the
/// ranges stayed on one for 0.85 s at most.
const SETTLED: Duration = Duration::from_millis(1500);

/// Longest one request goes on skipping, whatever the ranges do.
const MAX_SKIPPING: Duration = Duration::from_secs(4);

/// How long digits not seen again are remembered: the longest walk in the
/// captures kept them 3.6 s, and what was measured before a longer gap says
/// nothing of what is now. Not cleared by `Protocol::discard_input`, which a
/// quarter of a second unread is enough for on a streamed meter. Digits that
/// stay under HOLD are kept whatever the gap.
const REMEMBERED: Duration = Duration::from_secs(4);

/// Tells the old digits from a reading, by the unit they first came with.
#[derive(Default)]
pub(crate) struct HeldDigits {
    first: Option<First>,
}

struct First {
    /// The digits as the wire sends them, whatever the range.
    digits: Vec<u8>,
    /// The reading they first came with.
    reading: Measurement,
    /// When they last came, and whether HOLD had frozen them.
    seen: Instant,
    frozen: bool,
    /// The range code last seen with them and when it came, once it carries
    /// another unit.
    moved: Option<(u8, Instant)>,
}

/// What to do with a reading.
enum Verdict {
    /// Hand it over.
    Fresh,
    /// Old digits: read on.
    Skip,
    /// Old digits under HOLD, which stay until HOLD is released.
    Frozen,
}

impl HeldDigits {
    /// The next reading `read` gives that is not old digits under a new
    /// unit; `digits` picks a payload's digits out. Under HOLD, the reading
    /// the digits first came with, with the flags the meter shows now; its
    /// payload stays the first one as sent, whose range byte gives a replay the
    /// unit but whose flags say no HOLD.
    pub(crate) fn next(
        &mut self,
        digits: impl Fn(&[u8]) -> Option<&[u8]>,
        mut read: impl FnMut() -> Result<Measurement>,
    ) -> Result<Measurement> {
        // Real time, not the session clock: this waits on the meter itself.
        let start = Instant::now();
        loop {
            let m = read()?;
            let now = Instant::now();
            let Some(sent) = digits(&m.raw_payload).map(<[u8]>::to_vec) else {
                return Ok(m);
            };
            match self.judge(&sent, &m, now) {
                Verdict::Fresh => return Ok(m),
                Verdict::Skip => {
                    debug!(
                        "skipping {} {}: the digits are from the range before ({:02X?})",
                        m.display_raw.as_deref().unwrap_or_default(),
                        m.unit,
                        m.raw_payload
                    );
                    if now.checked_duration_since(start).unwrap_or_default() > MAX_SKIPPING {
                        return Err(Error::Timeout);
                    }
                }
                Verdict::Frozen => {
                    if let Some(first) = &self.first {
                        debug!(
                            "HOLD froze {} under {}: they were read in {}",
                            m.display_raw.as_deref().unwrap_or_default(),
                            m.unit,
                            first.reading.unit
                        );
                        return Ok(Measurement {
                            flags: m.flags,
                            timestamp: m.timestamp,
                            ..first.reading.clone()
                        });
                    }
                    return Ok(m);
                }
            }
        }
    }

    fn judge(&mut self, digits: &[u8], m: &Measurement, now: Instant) -> Verdict {
        // A zero is the same in every unit, and overload has none.
        let number = matches!(m.value, MeasuredValue::Normal(v) if v != 0.0);
        self.first.take_if(|first| {
            now.checked_duration_since(first.seen).unwrap_or_default() > REMEMBERED
                && !(first.frozen && m.flags.hold)
        });
        if let Some(first) = &mut self.first
            && number
            && first.reading.mode_raw == m.mode_raw
            && first.digits == digits
        {
            first.seen = now;
            first.frozen = m.flags.hold;
            if first.reading.unit == m.unit {
                first.moved = None;
                return Verdict::Fresh;
            }
            if m.flags.hold {
                // The time under HOLD says nothing of the range.
                first.moved = None;
                return Verdict::Frozen;
            }
            match first.moved {
                Some((range, since)) if range == m.range_raw => {
                    if now.checked_duration_since(since).unwrap_or_default() < SETTLED {
                        return Verdict::Skip;
                    }
                }
                _ => {
                    first.moved = Some((m.range_raw, now));
                    return Verdict::Skip;
                }
            }
        }
        self.first = number.then(|| First {
            digits: digits.to_vec(),
            reading: m.clone(),
            seen: now,
            frozen: m.flags.hold,
            moved: None,
        });
        Verdict::Fresh
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flags::StatusFlags;

    fn reading(range_raw: u8, unit: &'static str, value: f64) -> Measurement {
        Measurement {
            mode_raw: 6,
            range_raw,
            unit: unit.into(),
            ..Measurement::from_payload(&[], MeasuredValue::Normal(value))
        }
    }

    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    /// A range that stays is measured in, equal digits or not.
    #[test]
    fn a_range_that_stays_is_believed() {
        let mut held = HeldDigits::default();
        let t = Instant::now();
        let kilo = reading(1, "kΩ", 1.0);
        let mega = reading(4, "MΩ", 1.0);
        assert!(matches!(held.judge(b"1.0000", &kilo, t), Verdict::Fresh));
        for ms in [100, 900, 1500] {
            assert!(matches!(
                held.judge(b"1.0000", &mega, at(t, ms)),
                Verdict::Skip
            ));
        }
        for ms in [1600, 1700] {
            assert!(matches!(
                held.judge(b"1.0000", &mega, at(t, ms)),
                Verdict::Fresh
            ));
        }
    }

    /// Only a change of unit counts: the same digits one range down in the
    /// same unit, a zero, and new digits all pass.
    #[test]
    fn only_a_unit_change_skips() {
        let mut held = HeldDigits::default();
        let t = Instant::now();
        let mut fresh = |digits: &[u8], m: &Measurement| {
            assert!(matches!(held.judge(digits, m, t), Verdict::Fresh));
        };
        fresh(b"14.264", &reading(5, "MΩ", 14.264));
        fresh(b"14.264", &reading(4, "MΩ", 14.264));
        fresh(b"14.265", &reading(3, "kΩ", 14.265));
        fresh(b"0.000", &reading(4, "MΩ", 0.0));
        fresh(b"0.000", &reading(3, "kΩ", 0.0));
    }

    /// The frames after a long HOLD can still carry the old digits: the wait
    /// for the range to settle starts over at its release.
    #[test]
    fn time_under_hold_does_not_settle_a_range() {
        let mut held = HeldDigits::default();
        let t = Instant::now();
        let kilo = reading(3, "kΩ", 14.264);
        let mut frozen = kilo.clone();
        frozen.flags.hold = true;
        held.judge(b"14.264", &reading(5, "MΩ", 14.264), t);
        assert!(matches!(
            held.judge(b"14.264", &kilo, at(t, 100)),
            Verdict::Skip
        ));
        for ms in (200..10_000).step_by(100) {
            assert!(matches!(
                held.judge(b"14.264", &frozen, at(t, ms)),
                Verdict::Frozen
            ));
        }
        assert!(matches!(
            held.judge(b"14.264", &kilo, at(t, 10_050)),
            Verdict::Skip
        ));
    }

    /// A reading every ten seconds still knows what HOLD froze.
    #[test]
    fn a_long_hold_is_remembered_between_slow_readings() {
        let mut held = HeldDigits::default();
        let t = Instant::now();
        let mut kilo = reading(3, "kΩ", 14.264);
        kilo.flags.hold = true;
        held.judge(b"14.264", &reading(5, "MΩ", 14.264), t);
        for ms in [1_000, 11_000, 21_000] {
            assert!(matches!(
                held.judge(b"14.264", &kilo, at(t, ms)),
                Verdict::Frozen
            ));
        }
    }

    /// Digits from before a long gap are another measurement's, HOLD or not.
    #[test]
    fn digits_are_forgotten_after_a_gap() {
        let t = Instant::now();
        let mut mega = reading(4, "MΩ", 1.0);
        for hold in [false, true] {
            mega.flags.hold = hold;
            let mut held = HeldDigits::default();
            held.judge(b"1.0000", &reading(1, "kΩ", 1.0), t);
            assert!(matches!(
                held.judge(b"1.0000", &mega, at(t, 5000)),
                Verdict::Fresh
            ));
        }
    }

    /// HOLD keeps the digits for as long as it is on, so the reading they
    /// came from stands in, showing HOLD.
    #[test]
    fn hold_repeats_the_reading_the_digits_came_with() {
        let mut held = HeldDigits::default();
        let mut frozen = reading(3, "kΩ", 0.18);
        frozen.flags = StatusFlags {
            hold: true,
            ..Default::default()
        };
        frozen.raw_payload = vec![3];
        let mut first = reading(4, "MΩ", 0.18);
        first.raw_payload = vec![4];
        let mut wire = [first, frozen.clone(), frozen].into_iter();
        let mut next = || {
            held.next(|_| Some(b"0.18".as_slice()), || Ok(wire.next().unwrap()))
                .unwrap()
        };
        assert!(!next().flags.hold);
        for _ in 0..2 {
            let m = next();
            assert_eq!((m.unit.as_ref(), m.flags.hold), ("MΩ", true));
            assert_eq!(m.raw_payload, [4]);
        }
    }
}
