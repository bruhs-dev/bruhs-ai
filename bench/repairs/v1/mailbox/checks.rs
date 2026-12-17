use candidate::{account::Plan, Inputs, Outcome};

fn inputs(active: bool, on_battery: bool) -> Inputs {
    Inputs { active, on_battery }
}

#[no_mangle]
pub extern "C" fn opening_on_ac() -> bool {
    let mut plan = Plan::new(700, Outcome::CaughtUp, inputs(false, true));
    plan.inputs_changed(inputs(true, false));
    plan.deadline() == 760
}

#[no_mangle]
pub extern "C" fn opening_on_battery() -> bool {
    let mut plan = Plan::new(124, Outcome::CaughtUp, inputs(false, false));
    plan.inputs_changed(inputs(true, true));
    plan.deadline() == 244
}

#[no_mangle]
pub extern "C" fn reactivation() -> bool {
    let mut plan = Plan::new(41, Outcome::CaughtUp, inputs(true, true));
    plan.inputs_changed(inputs(false, true));
    plan.inputs_changed(inputs(true, false));
    plan.deadline() == 101
}

#[no_mangle]
pub extern "C" fn throttle_floor() -> bool {
    let mut plan = Plan::new(
        200,
        Outcome::Throttled {
            retry_after_seconds: 600,
        },
        inputs(false, false),
    );
    plan.inputs_changed(inputs(true, false));
    plan.deadline() == 800
}

#[no_mangle]
pub extern "C" fn keep_earlier() -> bool {
    let mut plan = Plan::new(52, Outcome::CaughtUp, inputs(true, false));
    plan.inputs_changed(inputs(false, true));
    plan.inputs_changed(inputs(true, true));
    plan.deadline() == 112
}

#[no_mangle]
pub extern "C" fn background_tiers() -> bool {
    let mut plan = Plan::new(10, Outcome::CaughtUp, inputs(false, true));
    plan.inputs_changed(inputs(false, false));
    plan.deadline() == 910
        && Plan::new(20, Outcome::CaughtUp, inputs(false, false)).deadline() == 320
}

#[no_mangle]
pub extern "C" fn already_active() -> bool {
    let mut plan = Plan::new(200, Outcome::CaughtUp, inputs(true, true));
    plan.inputs_changed(inputs(true, false));
    plan.deadline() == 320
}
