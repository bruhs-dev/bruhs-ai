use crate::{pace, Inputs, Outcome};

pub struct Plan {
    at: u64,
    inputs: Inputs,
}

impl Plan {
    pub fn new(now: u64, outcome: Outcome, inputs: Inputs) -> Self {
        Self {
            at: now.saturating_add(pace::wait(outcome, &inputs)),
            inputs,
        }
    }

    pub fn inputs_changed(&mut self, inputs: Inputs) {
        self.inputs = inputs;
    }

    pub fn deadline(&self) -> u64 {
        self.at
    }
}
