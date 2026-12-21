mod logic;
mod rules;

#[cfg(target_arch = "wasm32")]
#[unsafe(no_mangle)]
pub extern "C" fn field(stage: usize, index: u32) -> u32 {
    let rule = logic::counter(stage);
    match index {
        0 => rule.step,
        1 => rule.reset,
        _ => rule.limit,
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    print!("rules-v1");
    for rule in rules::Rules::default().0 {
        print!(" {} {} {}", rule.step, rule.reset, rule.limit);
    }
    println!();
}
