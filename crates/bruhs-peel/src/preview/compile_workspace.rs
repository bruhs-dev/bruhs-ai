#[cfg(test)]
use crate::workspace_components;
#[cfg(not(test))]
#[path = "../workspace_components.rs"]
mod workspace_components;
#[cfg(not(test))]
#[path = "../workspace_parts.rs"]
mod workspace_parts;

pub fn frame() -> String {
    use std::fmt::Write;
    let mut line = String::from("workspace-v1");
    for variant in workspace_components::variants() {
        let d = variant.dock;
        let c = variant.chat;
        let t = variant.tasks;
        let a = variant.agenda;
        write!(
            line,
            "\t{}\t{}\t{}\t{}\t{}",
            d.height, d.gap, d.settings_first, d.usage, d.settings
        )
        .expect("format dock");
        write!(
            line,
            "\t{}\t{}\t{}\t{}\t{}",
            c.search, c.new_thread, c.new_width, c.bottom_padding, c.gutter
        )
        .expect("format chat");
        write!(
            line,
            "\t{}\t{}\t{}\t{}\t{}",
            t.new_task, t.new_width, t.filter, t.search, t.gap
        )
        .expect("format tasks");
        write!(line, "\t{}\t{}\t{}", a.create, a.create_width, a.plan).expect("format agenda");
    }
    line
}

#[cfg(target_arch = "wasm32")]
#[unsafe(no_mangle)]
pub extern "C" fn render() -> u64 {
    thread_local! { static FRAME: String = frame(); }
    FRAME.with(|text| ((text.as_ptr() as u64) << 32) | text.len() as u64)
}

#[cfg(all(not(test), not(target_arch = "wasm32")))]
fn main() {
    let mut input = String::new();
    if std::io::stdin().read_line(&mut input).is_ok() {
        println!("{}", frame());
    }
}
