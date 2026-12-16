//! Automatic mail scheduling. `pace` is the pure decision core; it never
//! sleeps, reads a clock or touches a mailbox.

mod pace;
#[cfg(test)]
mod pace_tests;
