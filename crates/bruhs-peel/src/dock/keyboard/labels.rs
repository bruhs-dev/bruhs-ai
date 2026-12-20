use super::{caps, chord_caps, parse_chord, Keybinding};

pub(super) fn key_text(raw: &str) -> Option<String> {
    match caps(raw) {
        Some((caps, _)) if cfg!(target_os = "macos") => Some(caps.concat()),
        Some((caps, _)) => Some(caps.join("+")),
        None if raw.is_empty() => None,
        None => Some(raw.to_owned()),
    }
}

pub(crate) struct Hints {
    pub(crate) terminal: String,
    pub(crate) panel: String,
    pub(crate) model_suffix: String,
}

impl Hints {
    pub(super) fn new(rules: &[Keybinding]) -> Self {
        Self {
            terminal: label(rules, "terminal.toggle", "Toggle terminal"),
            panel: label(rules, "rightPanel.toggle", "Toggle right panel"),
            model_suffix: label(rules, "model.picker", ""),
        }
    }
}

fn label(rules: &[Keybinding], command: &str, title: &str) -> String {
    if cfg!(target_os = "macos") {
        for (index, rule) in rules.iter().enumerate().rev() {
            if rule.command != command || rule.when.as_deref().is_some_and(|s| !s.trim().is_empty())
            {
                continue;
            }
            let Some(chord) = parse_chord(&rule.key, true) else {
                continue;
            };
            if !chord.command
                || chord.ctrl
                || rules[index + 1..].iter().any(|later| {
                    later.command != command
                        && parse_chord(&later.key, true).as_ref() == Some(&chord)
                })
            {
                continue;
            }
            let (mut keys, _) = chord_caps(&chord, true);
            let modifiers = keys.len() - 1;
            keys[..modifiers].rotate_right(1);
            return format!("{title} ({})", keys.concat());
        }
    }
    title.into()
}
