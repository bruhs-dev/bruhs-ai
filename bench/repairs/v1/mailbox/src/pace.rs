use crate::{Inputs, Outcome};

fn tier(inputs: &Inputs) -> u64 {
    match (inputs.active, inputs.on_battery) {
        (true, false) => 60,
        (true, true) => 120,
        (false, false) => 300,
        (false, true) => 900,
    }
}

pub(crate) fn wait(outcome: Outcome, inputs: &Inputs) -> u64 {
    match outcome {
        Outcome::CaughtUp => tier(inputs),
        Outcome::Throttled {
            retry_after_seconds,
        } => retry_after_seconds,
    }
}
