mod component;
mod logic;
mod parts;
mod rules;

use std::fmt::Write;

fn frame(stage: usize, count: u32, step: u32, reset: u32, limit: u32) -> String {
    let view = component::view(stage, count, rules::Rule { step, reset, limit });
    let [draft, review, published] = view.modes;
    let mut line = format!(
        "parts-v1\t{}\t{}\t{}\t{}\t{draft}\t{review}\t{published}\t{}\t{}\t{}\t{}\t{}",
        view.selected,
        view.status_first,
        view.clear_width,
        view.status,
        view.choices,
        view.shortcut,
        view.history,
        view.placeholder,
        view.clear,
    );
    for button in view.buttons {
        write!(
            line,
            "\t{:?}\t{:?}\t{}\t{}",
            button.face, button.command, button.enabled, button.title
        )
        .expect("format into a string");
    }
    line
}

#[cfg(target_arch = "wasm32")]
#[unsafe(no_mangle)]
pub extern "C" fn render(stage: usize, count: u32, step: u32, reset: u32, limit: u32) -> u64 {
    thread_local! { static LAST_FRAME: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) }; }
    LAST_FRAME.with(|buffer| {
        let mut output = buffer.borrow_mut();
        *output = frame(stage, count, step, reset, limit);
        ((output.as_ptr() as u64) << 32) | output.len() as u64
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::io::Result<()> {
    use std::io::{self, Write};
    for input in io::stdin().lines() {
        let line = input?;
        let mut fields = line
            .split_ascii_whitespace()
            .map(|n| n.parse::<u32>().expect("number"));
        let [stage, count, step, reset, limit] =
            std::array::from_fn(|_| fields.next().expect("input"));
        println!("{}", frame(stage as usize, count, step, reset, limit));
        io::stdout().flush()?;
    }
    Ok(())
}
