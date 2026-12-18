use std::time::{Duration, Instant};

#[derive(Debug, PartialEq)]
pub(super) enum Admission {
    Draw(usize),
    Wake(Duration),
    Pending,
}

#[derive(Default)]
pub(super) struct Pacer {
    last: Option<Instant>,
    reserve: Duration,
    pending: bool,
    armed: bool,
}

impl Pacer {
    pub fn admit(&mut self, now: Instant, interval: Duration, free: [bool; 2]) -> Admission {
        let reserve = self.reserve.clamp(interval / 8, interval / 2);
        let remaining = self.last.map_or(Duration::ZERO, |last| {
            (interval - reserve).saturating_sub(now.saturating_duration_since(last))
        });
        if let Some(slot) = free.iter().position(|&ready| ready) {
            if remaining.is_zero() {
                self.pending = false;
                return Admission::Draw(slot);
            }
        }
        self.pending = true;
        if std::mem::replace(&mut self.armed, true) {
            return Admission::Pending;
        }
        Admission::Wake(remaining.max(interval / 8))
    }

    pub fn submitted(&mut self, started: Instant, elapsed: Duration) {
        self.last = Some(started);
        self.reserve = self.reserve.mul_f64(0.75) + elapsed.mul_f64(0.25);
    }

    pub fn wake(&mut self) -> bool {
        self.armed = false;
        std::mem::take(&mut self.pending)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saturated_slots_coalesce_and_resume_without_an_idle_tick() {
        let mut p = Pacer::default();
        let at = Instant::now();
        let dt = Duration::from_millis(8);
        assert_eq!(p.admit(at, dt, [false, true]), Admission::Draw(1));
        p.submitted(at, dt);
        assert_eq!(
            p.admit(at + dt / 4, dt, [true, true]),
            Admission::Wake(dt / 2)
        );
        for _ in 0..100 {
            assert_eq!(p.admit(at + dt, dt, [false, false]), Admission::Pending);
        }
        assert!(p.wake());
        assert_eq!(
            p.admit(at + dt, dt, [false, false]),
            Admission::Wake(dt / 8)
        );
        assert_eq!(p.admit(at + dt, dt, [true, false]), Admission::Draw(0));
        assert!(!p.wake());
    }
}
