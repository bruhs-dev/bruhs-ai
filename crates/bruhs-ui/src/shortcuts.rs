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
        "usage.period.day" => "Show usage for the past 24 hours".into(),
        "usage.period.week" => "Show usage for the past 7 days".into(),
        "usage.period.month" => "Show usage for the past 30 days".into(),
        "usage.period.quarter" => "Show usage for the past 90 days".into(),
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
