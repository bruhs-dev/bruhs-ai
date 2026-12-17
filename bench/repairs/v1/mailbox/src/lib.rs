pub mod account;
mod pace;

#[derive(Clone, Copy)]
pub struct Inputs {
    pub active: bool,
    pub on_battery: bool,
}

#[derive(Clone, Copy)]
pub enum Outcome {
    CaughtUp,
    Throttled { retry_after_seconds: u64 },
}
