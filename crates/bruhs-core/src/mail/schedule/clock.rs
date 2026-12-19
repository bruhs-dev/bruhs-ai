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
mod manual;

#[cfg(test)]
mod tests;
