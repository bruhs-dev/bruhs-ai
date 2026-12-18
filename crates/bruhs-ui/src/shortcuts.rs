/// The command name used by the shortcut editor and settings search.
pub fn command_label(command: &str) -> String {
    match command {
        "command.palette" => "Open command palette".into(),
        "rightPanel.close" => "Close right panel".into(),
        "rightPanel.toggle" => "Toggle right panel".into(),
        "sidebar.toggle" => "Toggle sidebar".into(),
        "capture.open" => "Open capture".into(),
        "diff.toggle" => "Toggle changes panel".into(),
        "tasks.toggle" => "Toggle tasks".into(),
        "crew.focus" => "Focus crew".into(),
        "agents.stopAll" => "Stop all agents".into(),
        "branch.menu" => "Open branch menu".into(),
        "worktree.previous" => "Switch to previous worktree".into(),
        "mention.file" => "Mention a file".into(),
        "terminal.toggle" => "Toggle terminal".into(),
        "preview.toggle" => "Toggle preview".into(),
        "draft.stash" => "Stash draft".into(),
        "search.open" => "Search threads".into(),
        "chat.find" => "Find in conversation".into(),
        "project.openInEditor" => "Open project in editor".into(),
        "thread.undo" => "Undo thread action".into(),
        "dialog.dismiss" => "Dismiss dialog".into(),
        "navigation.back" => "Go back".into(),
        "navigation.forward" => "Go forward".into(),
        "composer.focus" => "Focus composer".into(),
        "task.new" => "Create task".into(),
        "model.picker" => "Choose model".into(),
        "workspace.menu" => "Open workspace menu".into(),
        "effort.menu" => "Choose reasoning effort".into(),
        "thread.previous" => "Previous thread".into(),
        "thread.next" => "Next thread".into(),
        "thread.pin" => "Pin thread".into(),
        "thread.settle" => "Settle thread".into(),
        "thread.copyLink" => "Copy thread link".into(),
        "voice.dictate" => "Start dictation".into(),
        "pull.copyLink" => "Copy pull request link".into(),
        "pull.copyNumber" => "Copy pull request number".into(),
        "thread.import" => "Import thread".into(),
        "thread.copyResumeCommand" => "Copy resume command".into(),
        "thread.copyMarkdown" => "Copy thread as Markdown".into(),
        "thread.continueInWorkbench" => "Continue in Workbench".into(),
        id if id.starts_with("thread.jump.") => {
            format!("Go to thread {}", &id["thread.jump.".len()..])
        }
        "calendar.planDay" => "Plan my day".into(),
        "view.knowledge" => "Open Knowledge".into(),
        "view.inbox" => "Open Inbox".into(),
        "settings.open" => "Open settings".into(),
        "chat.new" => "New thread".into(),
        "workspace.focusNext" => "Focus next workspace area".into(),
        "workspace.focusPrevious" => "Focus previous workspace area".into(),
        "snapshot.capture" => "Capture a window".into(),
        "usage.cost" => "Show usage cost".into(),
        "usage.tokens" => "Show usage tokens".into(),
        "usage.limits" => "Show usage limits".into(),
        "usage.period.day" => "Set usage period to 24 hours".into(),
        "usage.period.week" => "Set usage period to 7 days".into(),
        "usage.period.month" => "Set usage period to 30 days".into(),
        "usage.period.quarter" => "Set usage period to 90 days".into(),
        "calendar.today" => "Go to today in Calendar".into(),
        "calendar.next" => "Next period in Calendar".into(),
        "calendar.previous" => "Previous period in Calendar".into(),
        "calendar.view.day" => "Show the Calendar day".into(),
        "calendar.view.week" => "Show the Calendar week".into(),
        "calendar.view.month" => "Show the Calendar month".into(),
        "calendar.newEvent" => "New calendar event".into(),
        _ => command
            .split('.')
            .map(|part| {
                let mut label = String::new();
                for (i, ch) in part.chars().enumerate() {
                    if i == 0 {
                        label.extend(ch.to_uppercase());
                    } else if ch.is_uppercase() {
                        label.push(' ');
                        label.extend(ch.to_lowercase());
                    } else {
                        label.push(ch);
                    }
                }
                label
            })
            .collect::<Vec<_>>()
            .join(", "),
    }
}

/// Settings order for navigation, threads, composer and workspace commands.
pub fn command_group(command: &str) -> usize {
    match command.split('.').next().unwrap_or("") {
        "thread" | "chat" => 1,
        "composer" | "draft" | "model" | "effort" | "voice" | "mention" => 2,
        "workspace" | "project" | "git" | "terminal" | "branch" | "worktree" => 3,
        _ => 0,
    }
}

/// Section titles, indexed by [`command_group`].
pub const GROUP_TITLES: [&str; 4] = ["Navigation", "Threads", "Composer", "Workspace"];

/// A shortcut's `when` condition in words. Unknown conditions read as written.
pub fn condition_label(when: &str) -> &str {
    match when {
        "composerFocus" => "In composer",
        "terminalFocus" => "In terminal",
        "isWeb" => "Web only",
        "isDesktop" => "Desktop only",
        "!modelPickerOpen" => "Model picker closed",
        "!editableFocus" => "Outside text fields",
        "!terminalFocus" => "Outside terminal",
        "!terminalFocus && !previewFocus" => "Outside terminal and preview",
        "usagePageOpen && !editableFocus" => "In Usage, outside text fields",
        "calendarPageOpen && !editableFocus" => "In Calendar, outside text fields",
        other => other,
    }
}

/// A chord as Settings shows it: one cap per key, modifiers first, and the
/// spoken names joined with ` + `. `⌘` `⇧` `O` on macOS, `Ctrl` `Shift` `O`
/// elsewhere.
pub fn chord_caps(
    chord: &bruhs_models::logic::keybindings::Chord,
    mac: bool,
) -> (Vec<String>, String) {
    let mut caps = Vec::new();
    let mut names = Vec::new();
    let modifiers = [
        (chord.ctrl, if mac { "⌃" } else { "Ctrl" }, "Control"),
        (
            chord.alt,
            if mac { "⌥" } else { "Alt" },
            if mac { "Option" } else { "Alt" },
        ),
        (chord.shift, if mac { "⇧" } else { "Shift" }, "Shift"),
        (
            chord.command,
            if mac { "⌘" } else { "Super" },
            if mac { "Command" } else { "Super" },
        ),
    ];
    for (pressed, symbol, name) in modifiers {
        if pressed {
            caps.push(symbol.to_owned());
            names.push(name.to_owned());
        }
    }
    let key = match chord.key.as_str() {
        "space" => "Space".to_owned(),
        "escape" => "Esc".to_owned(),
        "enter" => "Enter".to_owned(),
        "tab" => "Tab".to_owned(),
        "left" => "←".to_owned(),
        "right" => "→".to_owned(),
        "up" => "↑".to_owned(),
        "down" => "↓".to_owned(),
        "backspace" if mac => "⌫".to_owned(),
        "delete" if mac => "⌦".to_owned(),
        other => {
            let mut chars = other.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(chars).collect()
            })
        }
    };
    names.push(match chord.key.as_str() {
        "left" | "right" | "up" | "down" => format!("{} arrow", chord.key),
        "escape" => "Escape".to_owned(),
        "backspace" => "Backspace".to_owned(),
        "delete" => "Delete".to_owned(),
        _ => key.clone(),
    });
    caps.push(key);
    (caps, names.join(" + "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bruhs_models::logic::keybindings::parse_chord;

    #[test]
    fn chord_caps_split_modifiers_and_name_keys_per_platform() {
        let chord = parse_chord("mod+shift+o", true).unwrap();
        assert_eq!(
            chord_caps(&chord, true),
            (
                vec!["⇧".into(), "⌘".into(), "O".into()],
                "Shift + Command + O".into()
            )
        );
        let chord = parse_chord("ctrl+alt+left", false).unwrap();
        assert_eq!(
            chord_caps(&chord, false),
            (
                vec!["Ctrl".into(), "Alt".into(), "←".into()],
                "Control + Alt + left arrow".into()
            )
        );
        let chord = parse_chord("escape", true).unwrap();
        assert_eq!(
            chord_caps(&chord, true),
            (vec!["Esc".into()], "Escape".into())
        );
        let chord = parse_chord("mod+/", true).unwrap();
        assert_eq!(chord_caps(&chord, true).0, ["⌘", "/"]);
        assert_eq!(condition_label("!terminalFocus"), "Outside terminal");
        assert_eq!(condition_label("custom && flag"), "custom && flag");
    }
}
