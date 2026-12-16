//! Automatic mail scheduling. `pace` is the pure decision core; it never
//! sleeps, reads a clock or touches a mailbox. `run` drives it from the server.

mod clock;
mod pace;
#[cfg(test)]
mod pace_tests;
mod run;
#[cfg(test)]
mod run_tests;

pub use clock::{Clock, OsPower, Power, SystemClock};
pub use run::MailScheduler;
