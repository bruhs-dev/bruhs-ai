//! Automatic mail scheduling. `pace` is the pure decision core; it never
//! sleeps, reads a clock or touches a mailbox. `run` drives it from the server.

mod clock;
#[cfg(test)]
mod measure_tests;
mod pace;
#[cfg(test)]
mod pace_tests;
#[cfg(test)]
mod rig;
mod run;
#[cfg(test)]
mod run_tests;

pub use clock::{Clock, OsPower, Power, SystemClock};
pub use run::MailScheduler;
