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
