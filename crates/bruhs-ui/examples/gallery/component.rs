use super::parts::{Button, Command, Face, Parts};
use super::rules::Rule;

pub fn view(stage: usize, count: u32, rule: Rule) -> Parts {
    let add = |face| Button {
        face,
        title: rule.label(),
        command: Command::Count,
        enabled: count < rule.limit,
    };
    let modes = ["Draft", "Review", "Published"];
    Parts {
        buttons: vec![
            add(Face::Primary),
            Button {
                face: Face::Outline,
                title: "Reset".into(),
                command: Command::Reset,
                enabled: true,
            },
            add(Face::Soft),
            Button {
                face: Face::Ghost,
                title: "Disabled".into(),
                command: Command::Count,
                enabled: false,
            },
        ],
        status: format!("Count   {count}"),
        modes: modes.map(String::from),
        choices: "Single choice".into(),
        shortcut: "Open command menu".into(),
        history: "Message history".into(),
        placeholder: "Write a draft".into(),
        clear: "Clear".into(),
        clear_width: 104,
        status_first: false,
        selected: stage,
    }
}
