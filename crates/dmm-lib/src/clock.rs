//! Session clock: the time base a session's readings are stamped with.
//!
//! Production runs on [`Clock::real`], where session time *is* wall time. Two
//! other variants let session time be produced instead of waited for:
//! [`Clock::scaled`] runs it at a chosen multiple of real time, and
//! [`Clock::manual`] only moves when slept on or [`advance`](Clock::advance)d:
//! tests, and `dmm-cli read --replay --mock-clock-scale max`, which converts a
//! recording without waiting.
//! A scaled clock can also carry a burst — [`with_preseed`](Clock::with_preseed)
//! — that hands out its first seconds instantly, so a session can start with
//! minutes of history already behind it.
//!
//! A sleep on a scaled clock ends at its deadline in session time even when
//! the thread is given the processor late: at a thousand times real speed a
//! few milliseconds of scheduling delay would otherwise be seconds of session
//! time, and a paced loop would drop the readings due in them. The sleeps
//! that follow wait that much less, so the session still runs at its factor.
//!
//! A `Clock` is cheap to clone and clones share one state, so the [`Dmm`](crate::Dmm),
//! the mock's waveform and the pacing loop all read the same session time.
//!
//! Hardware-facing timing stays on [`Instant`]: transport bring-up sleeps,
//! frame read deadlines and settle delays pace physical USB, and no flag can
//! make a meter answer sooner.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

/// Longest burst [`Clock::from_flags`] accepts, in seconds.
///
/// A day of session time is more than a screenshot or a perf run asks for,
/// and a bound is what keeps the burst spendable: a budget too large to
/// exhaust leaves a paced acquisition loop running unpaced for the rest of
/// the process, and one past what a [`Duration`] can hold falls back to no
/// burst at all, so the run silently paces at real time instead.
const MAX_PRESEED_SECS: f64 = 86_400.0;

/// A `--mock-clock-*` value [`Clock::from_flags`] can't take: the value, so
/// each binary names its own flag and words the reason in its language.
#[derive(Debug, Clone, Copy, PartialEq, thiserror::Error)]
pub enum ClockFlagError {
    /// A scale that is zero, negative or not finite.
    #[error("clock scale must be a positive number, got '{0}'")]
    ScaleNotPositive(f64),
    /// A preseed outside `0..=`[`ClockFlagError::MAX_PRESEED_SECS`].
    #[error("clock preseed must be between 0 and {MAX_PRESEED_SECS} seconds, got '{0}'")]
    PreseedOutOfRange(f64),
}

impl ClockFlagError {
    /// The longest preseed accepted, in seconds, for the message to name.
    pub const MAX_PRESEED_SECS: f64 = MAX_PRESEED_SECS;
}

/// The time base of one session. Clone it to share it.
#[derive(Clone, Debug)]
pub struct Clock {
    inner: Inner,
    /// What wall time this session's zero stands for, once something has
    /// pinned it (see [`Clock::with_wall_origin`]). Outside the shared
    /// `Inner` on purpose: it is decided once, before the clones are handed
    /// out, and unlike the burst there is nothing to spend.
    wall_origin: Option<(Instant, SystemTime)>,
    /// A virtual clock's session instant at construction and the wall time
    /// it stands for, backdated by a burst: what [`Clock::wall_time_for`]
    /// maps from when no origin is pinned. `None` on the real clock, which
    /// reads the system clock for each reading instead.
    anchor: Option<(Instant, SystemTime)>,
}

#[derive(Clone, Debug)]
enum Inner {
    /// Wall time, straight from [`Instant::now`].
    Real,
    /// Session time running at a multiple of real time, from where the burst
    /// and the sleeps have put it. Shared so clones spend one budget.
    Scaled(Arc<Scaled>),
    /// Session time that stands still until [`Clock::advance`] moves it.
    Manual(Arc<Mutex<Instant>>),
}

/// Longest late wake-up one sleep forgives, in real time, and the most the
/// sleeps that follow are ever asked to make up for.
///
/// Well above what a busy machine's scheduler adds (2 to 6 ms seen under a
/// debug build of dmm-gui), and small enough that a process stopped in its
/// sleep (Ctrl+Z, a debugger, a suspended machine) comes back to a hole in
/// its session, as it does on the real clock, not to a flood of back-dated
/// readings.
const FORGIVEN_LATENESS: Duration = Duration::from_millis(50);

#[derive(Debug)]
struct Scaled {
    /// Real instant the clock was built; also the origin of its session time.
    origin: Instant,
    /// The burst as configured, for [`Clock::preseed`]. `Pacer::burst` is
    /// what is left of it.
    preseed: Duration,
    pacer: Mutex<Pacer>,
}

impl Scaled {
    /// Real time since the clock was built. Read with the pacer locked, so
    /// two readers cannot see the real clock and the pacer in opposite orders.
    fn real_elapsed(&self) -> Duration {
        Instant::now()
            .checked_duration_since(self.origin)
            .unwrap_or(Duration::ZERO)
    }
}

/// Where a scaled clock's session time stands, and what its sleeps owe.
///
/// Every time in it is counted from the clock's origin and passed in, real
/// time included, so the tests place each wake-up where they want it.
#[derive(Debug)]
struct Pacer {
    /// Session seconds per real second. Finite and greater than zero.
    factor: f64,
    /// Session time at `base_real`. Outside a sleep, session time runs on
    /// from this pair at `factor`.
    base_session: Duration,
    base_real: Duration,
    /// Burst not yet spent: session time a sleep takes without waiting.
    burst: Duration,
    /// Session time by which late wake-ups have put the session behind,
    /// which the next sleeps take without waiting, as they do the burst.
    /// Never more than [`Pacer::most_owed`].
    owed: Duration,
    /// The sleep in flight, if any.
    sleep: Option<InFlight>,
}

#[derive(Debug)]
struct InFlight {
    /// Session time this sleep ends at, which session time waits at when
    /// the thread wakes late.
    deadline: Duration,
    /// A second sleep began before this one ended. Session time then runs
    /// on as if nothing slept: holding it at one sleeper's deadline would
    /// take back what the other has already been shown.
    shared: bool,
}

impl Pacer {
    fn new(factor: f64, burst: Duration) -> Self {
        Self {
            factor,
            base_session: Duration::ZERO,
            base_real: Duration::ZERO,
            burst,
            owed: Duration::ZERO,
            sleep: None,
        }
    }

    /// [`FORGIVEN_LATENESS`] in session time.
    fn most_owed(&self) -> Duration {
        scale_duration(FORGIVEN_LATENESS, self.factor)
    }

    /// Session time at `real` with nothing holding it back.
    fn flowing(&self, real: Duration) -> Duration {
        let since = real.saturating_sub(self.base_real);
        self.base_session
            .saturating_add(scale_duration(since, self.factor))
    }

    /// Session time at `real`: held at the deadline of the sleep in flight
    /// once it is reached, until the wake-up is later than is forgiven.
    fn now_at(&self, real: Duration) -> Duration {
        let flowing = self.flowing(real);
        match &self.sleep {
            Some(sleep) if !sleep.shared => {
                let unforgiven = flowing.saturating_sub(self.most_owed());
                flowing.min(sleep.deadline.max(unforgiven))
            }
            _ => flowing,
        }
    }

    /// Session time the next sleep takes without waiting.
    fn free(&self) -> Duration {
        self.burst.saturating_add(self.owed)
    }

    /// Start a sleep of `d` at `real`: how long to block in real time, and
    /// whether to call [`Pacer::end_sleep`] after it.
    ///
    /// What the burst and the late wake-ups cover is granted here, at once,
    /// so a sleep they cover whole never blocks and owes nothing more: were
    /// it timed like the others, the time it takes to return would be
    /// forgiven too, and at a high enough factor the budget would grow
    /// faster than it is spent.
    fn begin_sleep(&mut self, real: Duration, d: Duration) -> (Duration, bool) {
        let start = self.flowing(real);
        let granted = d.min(self.free());
        let from_owed = granted.min(self.owed);
        self.owed -= from_owed;
        self.burst -= granted - from_owed;
        self.base_session = start.saturating_add(granted);
        self.base_real = real;

        let wait = scale_duration(d - granted, 1.0 / self.factor);
        if wait.is_zero() {
            return (wait, false);
        }
        match &mut self.sleep {
            Some(other) => {
                other.shared = true;
                (wait, false)
            }
            None => {
                self.sleep = Some(InFlight {
                    deadline: start.saturating_add(d),
                    shared: false,
                });
                (wait, true)
            }
        }
    }

    /// End the sleep in flight at `real`. Session time is its deadline, and
    /// what the wake-up was late by is owed to the next sleeps, up to
    /// [`Pacer::most_owed`]; past that, session time has moved on.
    fn end_sleep(&mut self, real: Duration) {
        let Some(sleep) = self.sleep.take() else {
            return;
        };
        let flowing = self.flowing(real);
        let forgiven = if sleep.shared {
            Duration::ZERO
        } else {
            let late = flowing.saturating_sub(sleep.deadline);
            late.min(self.most_owed().saturating_sub(self.owed))
        };
        // Never short of the deadline: the real wait is rounded, and a
        // caller that slept to an instant must find the clock there.
        self.base_session = sleep.deadline.max(flowing.saturating_sub(forgiven));
        self.base_real = real;
        self.owed = self.owed.saturating_add(forgiven);
    }
}

impl Clock {
    /// The wall clock: what every session runs on unless a flag says otherwise.
    pub fn real() -> Self {
        Self {
            inner: Inner::Real,
            wall_origin: None,
            anchor: None,
        }
    }

    /// Session time running `factor` times faster than real time.
    ///
    /// `factor` must be finite and greater than zero; [`Clock::from_flags`]
    /// checks that for values coming from a command line. A value that is not
    /// falls back to 1.0 rather than poisoning every later duration.
    pub fn scaled(factor: f64) -> Self {
        debug_assert!(
            factor.is_finite() && factor > 0.0,
            "clock scale must be finite and positive, got {factor}"
        );
        Self::scaled_with_burst(factor, Duration::ZERO)
    }

    /// Session time that only moves when slept on or [advanced](Clock::advance):
    /// tests, and `dmm-cli read --replay --mock-clock-scale max`, which
    /// converts a recording without waiting.
    pub fn manual() -> Self {
        let now = Instant::now();
        Self {
            inner: Inner::Manual(Arc::new(Mutex::new(now))),
            wall_origin: None,
            anchor: Some((now, SystemTime::now())),
        }
    }

    /// Start the session `secs` of session time in, handed out instantly.
    ///
    /// The burst is spent by [`sleep`](Clock::sleep): each call takes what it
    /// asked for out of the budget without waiting, so a paced acquisition
    /// loop produces its first `secs` of readings as fast as the device
    /// answers and then drops into scaled time with no seam. Only the scaled
    /// variant carries a burst — on a real clock this builds `scaled(1.0)`,
    /// which is the same time base plus the budget.
    ///
    /// A negative or non-finite `secs` means no burst.
    pub fn with_preseed(self, secs: f64) -> Self {
        debug_assert!(
            !matches!(self.inner, Inner::Manual(_)),
            "a manual clock has no burst to hand out"
        );
        let burst = Duration::try_from_secs_f64(secs).unwrap_or(Duration::ZERO);
        let preseeded = match &self.inner {
            Inner::Real => Self::scaled_with_burst(1.0, burst),
            Inner::Scaled(s) => Self::scaled_with_burst(lock(&s.pacer).factor, burst),
            Inner::Manual(_) => return self,
        };
        // A pinned origin says what session zero means, not how fast time
        // runs, so it survives being given a burst.
        Self {
            wall_origin: self.wall_origin,
            ..preseeded
        }
    }

    /// Pin this session's *current* time to the wall time `at`.
    ///
    /// A replay's session zero is the moment its recording was made, so
    /// [`Clock::wall_time_for`] maps readings to the times the meter produced
    /// them rather than to the run playing them back. Nothing else pins an
    /// origin: a live or mock session's zero is simply when it started.
    pub fn with_wall_origin(mut self, at: SystemTime) -> Self {
        self.wall_origin = Some((self.now(), at));
        self
    }

    /// The wall time session instant `at` stands for.
    ///
    /// On the real clock with no pinned origin: the system clock now, less
    /// how long ago `at` was. A reading stamped as it arrives gets the wall
    /// time of that moment, so a suspend or a clock step since the session
    /// began is followed rather than carried as an offset: on some platforms
    /// `Instant` stops while the computer sleeps. A pinned origin (a
    /// replay) or a virtual clock maps from its origin pair instead, which a
    /// burst backdates so the burst's readings are not all stamped with the
    /// launch time.
    pub fn wall_time_for(&self, at: Instant) -> SystemTime {
        let (instant, system) = self
            .wall_origin
            .or(self.anchor)
            .unwrap_or_else(|| (Instant::now(), SystemTime::now()));
        match at.checked_duration_since(instant) {
            Some(later) => system.checked_add(later).unwrap_or(system),
            None => system
                .checked_sub(instant.saturating_duration_since(at))
                .unwrap_or(system),
        }
    }

    /// The pinned origin: the session instant and the wall time it stands
    /// for. `None` unless [`Clock::with_wall_origin`] set one.
    pub fn wall_origin(&self) -> Option<(Instant, SystemTime)> {
        self.wall_origin
    }

    /// Build the session clock from the `--mock-clock-*` flag values.
    ///
    /// `None` for both is a real clock, so a binary can call this
    /// unconditionally. A refusal names the offending value rather than the
    /// flag, and a bad scale is reported before a bad preseed: each binary
    /// spells its own flag name in the error it wraps this in.
    pub fn from_flags(scale: Option<f64>, preseed: Option<f64>) -> Result<Self, ClockFlagError> {
        if scale.is_none() && preseed.is_none() {
            return Ok(Self::real());
        }
        let clock = match scale {
            Some(f) if f.is_finite() && f > 0.0 => Self::scaled(f),
            Some(f) => return Err(ClockFlagError::ScaleNotPositive(f)),
            // A burst on its own: start further in, then run at real speed.
            None => Self::scaled(1.0),
        };
        match preseed {
            Some(s) if s.is_finite() && (0.0..=MAX_PRESEED_SECS).contains(&s) => {
                Ok(clock.with_preseed(s))
            }
            Some(s) => Err(ClockFlagError::PreseedOutOfRange(s)),
            None => Ok(clock),
        }
    }

    /// Now on the time base a physical queue fills in: real time, except on
    /// a manual clock, which tests and `--mock-clock-scale max` move by hand
    /// and whose simulated meters queue as it moves.
    pub(crate) fn queue_now(&self) -> Instant {
        match &self.inner {
            Inner::Manual(now) => *lock(now),
            Inner::Real | Inner::Scaled(_) => Instant::now(),
        }
    }

    /// Whether this is the wall clock. Binaries refuse the clock flags on a
    /// hardware device, where virtual time would stamp readings the meter
    /// never produced at those instants.
    pub fn is_real(&self) -> bool {
        matches!(self.inner, Inner::Real)
    }

    /// The burst this clock was configured with; zero unless preseeded.
    ///
    /// [`Clock::wall_time_for`] backdates its origin by this, so readings
    /// from the burst export the wall time they stand for.
    pub fn preseed(&self) -> Duration {
        match &self.inner {
            Inner::Scaled(s) => s.preseed,
            Inner::Real | Inner::Manual(_) => Duration::ZERO,
        }
    }

    /// The current session time.
    pub fn now(&self) -> Instant {
        match &self.inner {
            Inner::Real => Instant::now(),
            Inner::Scaled(s) => {
                let session = {
                    let pacer = lock(&s.pacer);
                    pacer.now_at(s.real_elapsed())
                };
                // Saturate rather than panic: a session long enough to
                // overflow an `Instant` is a bug elsewhere, not a reason to
                // take the acquisition thread down.
                s.origin.checked_add(session).unwrap_or(s.origin)
            }
            Inner::Manual(now) => *lock(now),
        }
    }

    /// Let `d` of session time pass.
    ///
    /// Real time waits it out; a manual clock just moves on. A scaled clock
    /// spends the burst first and then waits `d / factor`, less what earlier
    /// sleeps woke late by, and ends at `d` from where it started however
    /// late this one wakes, up to [`FORGIVEN_LATENESS`]. One thread sleeps
    /// on a session's clock; sleeps that overlap are not held to that.
    pub fn sleep(&self, d: Duration) {
        match &self.inner {
            Inner::Real => std::thread::sleep(d),
            Inner::Scaled(s) => {
                let (wait, ends) = {
                    let mut pacer = lock(&s.pacer);
                    pacer.begin_sleep(s.real_elapsed(), d)
                };
                if wait.is_zero() {
                    return;
                }
                std::thread::sleep(wait);
                if ends {
                    let mut pacer = lock(&s.pacer);
                    pacer.end_sleep(s.real_elapsed());
                }
            }
            Inner::Manual(_) => self.advance(d),
        }
    }

    /// How long [`sleep`](Clock::sleep)ing `d` would block in real time: `d`
    /// on the wall clock, what the burst and earlier late wake-ups do not
    /// cover over the factor on a scaled clock, nothing on a manual one. For a simulated transport,
    /// whose read timeouts are real time.
    pub(crate) fn real_wait(&self, d: Duration) -> Duration {
        match &self.inner {
            Inner::Real => d,
            Inner::Scaled(s) => {
                let pacer = lock(&s.pacer);
                scale_duration(d.saturating_sub(pacer.free()), 1.0 / pacer.factor)
            }
            Inner::Manual(_) => Duration::ZERO,
        }
    }

    /// Move a manual clock forward by `d`.
    ///
    /// Real and scaled clocks move on their own, so asking them to advance is
    /// a programming error: it trips a debug assertion and does nothing.
    pub fn advance(&self, d: Duration) {
        debug_assert!(
            matches!(self.inner, Inner::Manual(_)),
            "only a manual clock can be advanced"
        );
        if let Inner::Manual(now) = &self.inner {
            let mut now = lock(now);
            *now = now.checked_add(d).unwrap_or(*now);
        }
    }

    fn scaled_with_burst(factor: f64, burst: Duration) -> Self {
        let factor = if factor.is_finite() && factor > 0.0 {
            factor
        } else {
            1.0
        };
        let origin = Instant::now();
        let now = SystemTime::now();
        Self {
            wall_origin: None,
            anchor: Some((origin, now.checked_sub(burst).unwrap_or(now))),
            inner: Inner::Scaled(Arc::new(Scaled {
                origin,
                preseed: burst,
                pacer: Mutex::new(Pacer::new(factor, burst)),
            })),
        }
    }
}

impl Default for Clock {
    fn default() -> Self {
        Self::real()
    }
}

/// Take a clock lock, ignoring poisoning.
///
/// A panic elsewhere must not stop the session from telling the time: the
/// state behind these locks is a pair of durations that is never left
/// half-updated.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `d × factor`, saturating at [`Duration::MAX`] instead of panicking.
///
/// `factor` is finite and positive by construction, so the product can only
/// leave the representable range by overflowing.
fn scale_duration(d: Duration, factor: f64) -> Duration {
    Duration::try_from_secs_f64(d.as_secs_f64() * factor).unwrap_or(Duration::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The real clock reads the system clock for each reading: a reading
    /// just taken carries the wall time of now, however long the session.
    #[test]
    fn the_real_clock_stamps_the_system_time_of_the_reading() {
        let clock = Clock::real();
        let at = clock.now();
        let wall = clock.wall_time_for(at);
        let skew = SystemTime::now().duration_since(wall).unwrap_or_default();
        assert!(skew < Duration::from_secs(1), "{skew:?}");
        let earlier = at.checked_sub(Duration::from_secs(5)).unwrap_or(at);
        let back = wall.duration_since(clock.wall_time_for(earlier)).unwrap();
        assert!(
            back.abs_diff(at - earlier) < Duration::from_millis(50),
            "{back:?}"
        );
    }

    #[test]
    fn a_virtual_clock_maps_from_its_start() {
        let clock = Clock::manual();
        let start = clock.now();
        let wall = clock.wall_time_for(start);
        clock.advance(Duration::from_millis(250));
        let later = clock.wall_time_for(clock.now());
        assert_eq!(
            later.duration_since(wall).unwrap(),
            Duration::from_millis(250)
        );
    }

    /// A preseeded session hands out its first readings instantly. They must
    /// still export the wall time they stand for, a burst before the live
    /// readings that follow.
    #[test]
    fn preseed_backdates_the_wall_origin() {
        let clock = Clock::real().with_preseed(90.0);
        let first = clock.now();
        // The pacing loop spends the burst; 90 s of session time, no waiting.
        clock.sleep(Duration::from_secs(90));
        let live = clock.now();
        let span = clock
            .wall_time_for(live)
            .duration_since(clock.wall_time_for(first))
            .expect("the live reading is later than the burst");
        assert!(span >= Duration::from_secs(90), "burst spanned {span:?}");
        // And the reading taken once the burst is spent carries true wall time.
        // The mapping counts on the monotonic clock; SystemTime reads coarser
        // (µs on macOS) or slews apart from it, so it can land just ahead.
        let wall = clock.wall_time_for(live);
        let skew = match SystemTime::now().duration_since(wall) {
            Ok(old) => old,
            Err(e) => {
                let ahead = e.duration();
                assert!(
                    ahead < Duration::from_millis(1),
                    "live reading is {ahead:?} ahead"
                );
                Duration::ZERO
            }
        };
        assert!(
            skew < Duration::from_secs(1),
            "live reading is {skew:?} old"
        );
    }

    /// A replay's session zero *is* the moment its recording was made, so the
    /// burst that fills its history must not backdate anything on top: a
    /// reading 60 s in exports 60 s past the recording's own time.
    #[test]
    fn a_wall_origin_pins_session_zero_to_it() {
        let recorded = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let clock = Clock::real().with_preseed(60.0).with_wall_origin(recorded);
        let (origin, _) = clock.wall_origin().expect("the origin was just pinned");
        assert_eq!(clock.wall_time_for(origin), recorded);
        assert_eq!(
            clock.wall_time_for(origin + Duration::from_secs(60)),
            recorded + Duration::from_secs(60)
        );
    }

    /// The acquisition thread holds a clone while the UI thread holds the
    /// original, so a `Clock` that stopped being shareable would break the GUI
    /// rather than this crate.
    #[test]
    fn clock_is_shareable_across_threads() {
        fn assert_shareable<T: Clone + Send + Sync + std::fmt::Debug>() {}
        assert_shareable::<Clock>();
    }

    /// Loose bound on purpose: the assertion is that scaled time runs much
    /// faster than the sleep, not that the scheduler is precise.
    #[test]
    fn scaled_time_runs_faster_than_real_time() {
        let clock = Clock::scaled(10.0);
        let start = clock.now();
        std::thread::sleep(Duration::from_millis(20));
        let elapsed = clock.now().saturating_duration_since(start);
        assert!(
            elapsed >= Duration::from_millis(150),
            "20 ms at 10x should be well past 150 ms of session time, got {elapsed:?}"
        );
    }

    #[test]
    fn manual_sleep_advances_exactly_and_costs_no_wall_time() {
        let clock = Clock::manual();
        let start = clock.now();
        let real_start = Instant::now();
        clock.sleep(Duration::from_secs(30));
        assert_eq!(
            clock.now().saturating_duration_since(start),
            Duration::from_secs(30)
        );
        assert!(real_start.elapsed() < Duration::from_secs(1));
    }

    /// The acquisition thread and the test that drives it hold two clones.
    #[test]
    fn manual_advance_is_visible_through_a_clone() {
        let clock = Clock::manual();
        let thread_side = clock.clone();
        let start = thread_side.now();
        clock.advance(Duration::from_millis(250));
        assert_eq!(
            thread_side.now().saturating_duration_since(start),
            Duration::from_millis(250)
        );
    }

    /// The burst is what fills a session's history instantly: 90 s of pacing
    /// sleeps at 100 ms are 900 ticks that cost no wall time, and the tick
    /// after that is paced for real.
    #[test]
    fn a_burst_pays_for_whole_ticks_then_stops() {
        let clock = Clock::scaled(10.0).with_preseed(90.0);
        let start = clock.now();
        let tick = Duration::from_millis(100);

        let real_start = Instant::now();
        for _ in 0..900 {
            clock.sleep(tick);
        }
        let burst_time = real_start.elapsed();
        assert!(
            burst_time < Duration::from_millis(500),
            "the burst must not wait, took {burst_time:?}"
        );
        assert!(
            clock.now().saturating_duration_since(start) >= Duration::from_secs(90),
            "900 ticks of 100 ms are 90 s of session time"
        );

        // Budget spent: the 901st tick is a real 10 ms sleep at 10x.
        let real_start = Instant::now();
        clock.sleep(tick);
        assert!(
            real_start.elapsed() >= Duration::from_millis(5),
            "past the burst the clock must pace for real"
        );
    }

    #[test]
    fn a_sleep_longer_than_the_burst_waits_out_the_remainder() {
        let clock = Clock::real().with_preseed(0.02);
        let start = clock.now();
        let real_start = Instant::now();
        clock.sleep(Duration::from_millis(50));
        let real_elapsed = real_start.elapsed();

        assert!(
            real_elapsed >= Duration::from_millis(25),
            "only the 20 ms burst is free, got {real_elapsed:?}"
        );
        assert!(
            clock.now().saturating_duration_since(start) >= Duration::from_millis(50),
            "the whole sleep is session time, burst or not"
        );
    }

    const fn us(n: u64) -> Duration {
        Duration::from_micros(n)
    }

    const fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// At a thousand times real speed a 100 ms tick is a 100 µs sleep, and a
    /// thread given the processor 6 ms late would find 6 s of session time
    /// gone: a hole in the graph, and sixty readings never taken.
    #[test]
    fn a_late_wake_ends_at_the_deadline_and_the_next_sleeps_make_it_up() {
        let mut pacer = Pacer::new(1000.0, Duration::ZERO);
        assert_eq!(pacer.begin_sleep(us(0), ms(100)), (us(100), true));
        assert_eq!(pacer.now_at(us(50)), ms(50));
        assert_eq!(pacer.now_at(us(3000)), ms(100), "held at the deadline");

        pacer.end_sleep(us(6100));
        assert_eq!(pacer.now_at(us(6100)), ms(100));
        assert_eq!(pacer.now_at(us(6101)), ms(101), "and running again");
        assert_eq!(pacer.owed, ms(6000));

        // The 6 s are sixty ticks that do not wait; the one after does.
        let before = pacer.now_at(us(6100));
        for _ in 0..60 {
            assert_eq!(pacer.begin_sleep(us(6100), ms(100)), (us(0), false));
        }
        assert_eq!(pacer.now_at(us(6100)) - before, ms(6000));
        assert_eq!(pacer.begin_sleep(us(6100), ms(100)), (us(100), true));
    }

    /// A process stopped for ten minutes in its sleep comes back to a hole,
    /// as on the real clock, less the little that is forgiven.
    #[test]
    fn a_long_stall_is_forgiven_only_so_far() {
        let mut pacer = Pacer::new(1000.0, Duration::ZERO);
        pacer.begin_sleep(us(0), ms(100));
        let woken = Duration::from_secs(600);
        let most = pacer.most_owed();
        assert_eq!(most, Duration::from_secs(50));
        let stalled = Duration::from_secs(600_000) - most;
        assert_eq!(pacer.now_at(woken), stalled, "moving on before it wakes");
        pacer.end_sleep(woken);
        assert_eq!(pacer.now_at(woken), stalled);
        assert_eq!(pacer.owed, most);
    }

    /// A sleep the budget covers returns at once and is not timed: if the
    /// time it took to return were forgiven, a fast enough clock would be
    /// owed more after each tick, and would never pace again.
    #[test]
    fn a_sleep_that_does_not_block_is_owed_nothing() {
        let mut pacer = Pacer::new(1e6, Duration::from_secs(90));
        for tick in 0..900 {
            assert_eq!(pacer.begin_sleep(us(tick), ms(100)), (us(0), false));
        }
        assert_eq!(pacer.free(), Duration::ZERO);
        let (wait, ends) = pacer.begin_sleep(us(900), ms(100));
        assert_eq!((wait, ends), (Duration::from_nanos(100), true));
    }

    /// Pause and a lost link sleep on nothing: session time passes, and the
    /// first tick after them waits in full.
    #[test]
    fn time_nothing_sleeps_through_passes_and_is_not_owed() {
        let mut pacer = Pacer::new(1000.0, Duration::ZERO);
        let idle = Duration::from_secs(600);
        assert_eq!(pacer.now_at(idle), Duration::from_secs(600_000));
        assert_eq!(pacer.begin_sleep(idle, ms(100)), (us(100), true));
    }

    /// Whatever the sleeps and the scheduler do, two of them overlapping
    /// included, nobody reading the clock sees it go back.
    #[test]
    fn session_time_never_goes_back() {
        let mut pacer = Pacer::new(1000.0, Duration::from_secs(2));
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        let mut random = |below: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % below
        };
        // Whether each of two sleepers is asleep, and has a sleep to end.
        let mut asleep = [None::<bool>; 2];
        let mut real = Duration::ZERO;
        let mut last = Duration::ZERO;
        for step in 0..20_000 {
            // Mostly on time, now and then late by up to 80 ms.
            real += us(random(200));
            if random(50) == 0 {
                real += us(random(80_000));
            }
            let who = random(2) as usize;
            match (random(3), asleep[who]) {
                (0, _) => {}
                (_, None) => {
                    let (wait, ends) = pacer.begin_sleep(real, ms(1 + random(300)));
                    asleep[who] = (!wait.is_zero()).then_some(ends);
                }
                (_, Some(ends)) => {
                    if ends {
                        pacer.end_sleep(real);
                    }
                    asleep[who] = None;
                }
            }
            let now = pacer.now_at(real);
            assert!(now >= last, "step {step}: {now:?} after {last:?}");
            last = now;
        }
    }

    /// The same, on the threads: one sleeping at a thousand times real
    /// speed, one reading.
    #[test]
    fn a_reader_never_sees_a_sleeping_clock_go_back() {
        let clock = Clock::scaled(1000.0);
        let reader = clock.clone();
        let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop = Arc::clone(&done);
        let watch = std::thread::spawn(move || {
            let mut last = reader.now();
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                let now = reader.now();
                assert!(now >= last);
                last = now;
            }
        });
        let start = clock.now();
        for _ in 0..500 {
            clock.sleep(ms(100));
        }
        let slept = clock.now().saturating_duration_since(start);
        done.store(true, std::sync::atomic::Ordering::Relaxed);
        watch.join().expect("the clock never went back");
        assert!(slept >= Duration::from_secs(50), "{slept:?}");
    }

    /// A sleep's real cost is what the burst leaves of it, over the factor.
    #[test]
    fn real_wait_is_what_a_sleep_blocks_for() {
        let second = Duration::from_secs(1);
        assert_eq!(Clock::real().real_wait(second), second);
        assert_eq!(Clock::manual().real_wait(second), Duration::ZERO);
        let slowed = Clock::scaled(0.01).real_wait(second);
        assert!(slowed.abs_diff(Duration::from_secs(100)) < Duration::from_millis(1));
        let preseeded = Clock::scaled(2.0).with_preseed(0.5).real_wait(second);
        assert!(preseeded.abs_diff(Duration::from_millis(250)) < Duration::from_millis(1));
    }

    #[test]
    fn preseed_reports_the_configured_burst() {
        assert_eq!(Clock::real().preseed(), Duration::ZERO);
        assert_eq!(Clock::manual().preseed(), Duration::ZERO);
        assert_eq!(Clock::scaled(2.0).preseed(), Duration::ZERO);
        assert_eq!(
            Clock::scaled(2.0).with_preseed(90.0).preseed(),
            Duration::from_secs(90)
        );
        // A burst without a scale still runs at real speed once spent.
        assert_eq!(
            Clock::real().with_preseed(1.5).preseed(),
            Duration::from_millis(1500)
        );
    }

    /// Both binaries print these messages verbatim, and both build their clock
    /// from the same two `Option`s.
    #[test]
    fn from_flags_validates_both_values() {
        assert!(Clock::from_flags(None, None).expect("no flags").is_real());
        assert!(
            !Clock::from_flags(Some(20.0), None)
                .expect("scale")
                .is_real()
        );
        assert_eq!(
            Clock::from_flags(None, Some(90.0))
                .expect("preseed")
                .preseed(),
            Duration::from_secs(90)
        );
        assert_eq!(
            Clock::from_flags(Some(0.0), None).unwrap_err().to_string(),
            "clock scale must be a positive number, got '0'"
        );
        assert_eq!(
            Clock::from_flags(Some(f64::INFINITY), None)
                .unwrap_err()
                .to_string(),
            "clock scale must be a positive number, got 'inf'"
        );
        assert_eq!(
            Clock::from_flags(None, Some(-1.0)).unwrap_err().to_string(),
            "clock preseed must be between 0 and 86400 seconds, got '-1'"
        );
    }

    #[test]
    fn from_flags_reports_the_scale_before_the_preseed() {
        assert_eq!(
            Clock::from_flags(Some(-2.0), Some(-1.0)).unwrap_err(),
            ClockFlagError::ScaleNotPositive(-2.0)
        );
        assert_eq!(
            Clock::from_flags(Some(2.0), Some(-1.0)).unwrap_err(),
            ClockFlagError::PreseedOutOfRange(-1.0)
        );
    }

    /// A burst has to be both representable and spendable: `1e30` overflows
    /// `Duration` and used to fall back to no burst at all, and `1e18` is a
    /// budget an uncounted `read` never exhausts, so it spins out readings
    /// unpaced for as long as the process lives.
    #[test]
    fn from_flags_bounds_the_preseed() {
        for secs in [1e30, 1e18, MAX_PRESEED_SECS + 1.0, f64::NAN] {
            assert!(
                Clock::from_flags(None, Some(secs)).is_err(),
                "preseed {secs} should be refused"
            );
        }
        assert_eq!(
            Clock::from_flags(None, Some(MAX_PRESEED_SECS))
                .expect("the cap itself is allowed")
                .preseed(),
            Duration::from_secs(86_400)
        );
    }
}
