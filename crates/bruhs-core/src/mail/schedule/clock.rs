//! Time and power for the scheduler, behind traits so tests can drive both.

use std::{
    future::Future,
    pin::Pin,
    sync::{Mutex, PoisonError},
    time::{Duration, Instant, SystemTime},
};

/// How long one power reading is reused.
const POWER_SAMPLE: Duration = Duration::from_secs(60);

pub trait Clock: Send + Sync + 'static {
    fn instant(&self) -> Instant;
    fn wall(&self) -> SystemTime;
    fn sleep(&self, duration: Duration) -> Pin<Box<dyn Future<Output = ()> + Send>>;
}

/// The process clocks and `tokio::time::sleep`.
pub struct SystemClock;

impl Clock for SystemClock {
    fn instant(&self) -> Instant {
        Instant::now()
    }

    fn wall(&self) -> SystemTime {
        SystemTime::now()
    }

    fn sleep(&self, duration: Duration) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        Box::pin(tokio::time::sleep(duration))
    }
}

pub trait Power: Send + Sync + 'static {
    fn on_battery(&self) -> bool;
}

/// The machine's power source, read at most once a minute and shared by
/// every scheduler in the process. An unknown source counts as AC.
pub struct OsPower;

static POWER: Mutex<Option<(Instant, bool)>> = Mutex::new(None);

impl Power for OsPower {
    fn on_battery(&self) -> bool {
        sampled(&POWER, Instant::now(), bruhs_os::power::on_battery)
    }
}

/// The cached reading while it is under a minute old, else a fresh one.
fn sampled(
    cache: &Mutex<Option<(Instant, bool)>>,
    now: Instant,
    read: impl FnOnce() -> Option<bool>,
) -> bool {
    let mut cache = cache.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((at, on_battery)) = *cache {
        if now.saturating_duration_since(at) < POWER_SAMPLE {
            return on_battery;
        }
    }
    let on_battery = read().unwrap_or(false);
    *cache = Some((now, on_battery));
    on_battery
}

#[cfg(test)]
pub(crate) use manual::ManualClock;

#[cfg(test)]
mod manual {
    use super::Clock;
    use std::{
        future::Future,
        pin::Pin,
        sync::{Mutex, MutexGuard, PoisonError},
        time::{Duration, Instant, SystemTime},
    };
    use tokio::sync::oneshot;

    /// A clock that only moves when a test says so. `advance` moves both
    /// clocks and resolves every sleep whose deadline it passes; `jump_wall`
    /// moves only the wall clock, as a machine waking from sleep sees.
    pub(crate) struct ManualClock {
        start: Instant,
        state: Mutex<State>,
    }

    struct State {
        elapsed: Duration,
        wall: SystemTime,
        sleepers: Vec<(Duration, oneshot::Sender<()>)>,
        registered: u64,
    }

    impl ManualClock {
        pub(crate) fn new() -> Self {
            Self {
                start: Instant::now(),
                state: Mutex::new(State {
                    elapsed: Duration::ZERO,
                    // 2026-12-15T00:00:00Z
                    wall: SystemTime::UNIX_EPOCH + Duration::from_secs(1_797_292_800),
                    sleepers: Vec::new(),
                    registered: 0,
                }),
            }
        }

        fn state(&self) -> MutexGuard<'_, State> {
            self.state.lock().unwrap_or_else(PoisonError::into_inner)
        }

        pub(crate) fn advance(&self, by: Duration) {
            let mut state = self.state();
            state.elapsed += by;
            state.wall += by;
            let now = state.elapsed;
            let (due, waiting) = std::mem::take(&mut state.sleepers)
                .into_iter()
                .partition(|(deadline, _)| *deadline <= now);
            state.sleepers = waiting;
            drop(state);
            for (_, wake) in due {
                let _ = wake.send(());
            }
        }

        pub(crate) fn jump_wall(&self, by: Duration) {
            self.state().wall += by;
        }

        /// Monotonic time since the clock was made.
        pub(crate) fn elapsed(&self) -> Duration {
            self.state().elapsed
        }

        /// The earliest deadline among sleeps still awaited.
        pub(crate) fn next_deadline(&self) -> Option<Duration> {
            let state = self.state();
            state
                .sleepers
                .iter()
                .filter(|(_, wake)| !wake.is_closed())
                .map(|(deadline, _)| *deadline)
                .min()
        }

        /// Sleeps still awaited, and how many sleeps were ever started.
        pub(crate) fn sleepers(&self) -> (usize, u64) {
            let state = self.state();
            let live = state
                .sleepers
                .iter()
                .filter(|(_, wake)| !wake.is_closed())
                .count();
            (live, state.registered)
        }
    }

    impl Clock for ManualClock {
        fn instant(&self) -> Instant {
            self.start + self.state().elapsed
        }

        fn wall(&self) -> SystemTime {
            self.state().wall
        }

        fn sleep(&self, duration: Duration) -> Pin<Box<dyn Future<Output = ()> + Send>> {
            let mut state = self.state();
            state.registered += 1;
            if duration.is_zero() {
                return Box::pin(std::future::ready(()));
            }
            let (wake, woken) = oneshot::channel();
            let deadline = state.elapsed + duration;
            state.sleepers.retain(|(_, wake)| !wake.is_closed());
            state.sleepers.push((deadline, wake));
            drop(state);
            Box::pin(async move {
                let _ = woken.await;
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    #[test]
    fn power_is_read_at_most_once_a_minute_and_unknown_is_ac() {
        let cache = Mutex::new(None);
        let reads = AtomicUsize::new(0);
        let start = Instant::now();
        let read = |value| {
            reads.fetch_add(1, SeqCst);
            value
        };
        assert!(sampled(&cache, start, || read(Some(true))));
        assert!(sampled(&cache, start + Duration::from_secs(59), || read(
            Some(false)
        )));
        assert_eq!(reads.load(SeqCst), 1);
        assert!(!sampled(&cache, start + POWER_SAMPLE, || read(None)));
        assert_eq!(reads.load(SeqCst), 2);
    }

    #[tokio::test]
    async fn manual_sleeps_resolve_only_when_advanced_past_their_deadline() {
        let clock = ManualClock::new();
        let before = (clock.instant(), clock.wall());
        let mut short = clock.sleep(Duration::from_secs(5));
        let mut long = clock.sleep(Duration::from_secs(30));
        assert_eq!(clock.sleepers(), (2, 2));
        assert_eq!(clock.next_deadline(), Some(Duration::from_secs(5)));
        clock.advance(Duration::from_secs(4));
        assert!(futures_util::poll!(&mut short).is_pending());
        clock.advance(Duration::from_secs(1));
        assert!(futures_util::poll!(&mut short).is_ready());
        assert!(futures_util::poll!(&mut long).is_pending());
        clock.jump_wall(Duration::from_secs(7200));
        assert!(futures_util::poll!(&mut long).is_pending());
        assert_eq!(clock.instant() - before.0, Duration::from_secs(5));
        assert_eq!(
            clock.wall().duration_since(before.1).unwrap(),
            Duration::from_secs(7205)
        );
        drop(long);
        assert_eq!(clock.sleepers(), (0, 2));
        assert_eq!(clock.next_deadline(), None);
    }
}
