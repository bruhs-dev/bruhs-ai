use super::workspace_parts::{Agenda, Chat, Components, Dock, Tasks};

fn dock(compact: bool) -> Dock {
    Dock {
        height: if compact { 44 } else { 32 },
        gap: 6,
        settings_first: false,
        usage: "Usage".into(),
        settings: "Settings".into(),
    }
}

fn chat(_compact: bool, _has_draft: bool) -> Chat {
    Chat {
        search: "Search".into(),
        new_thread: "New thread".into(),
        new_width: 106,
        bottom_padding: 1,
        gutter: 8,
    }
}

fn tasks(_narrow: bool, _hide_done: bool) -> Tasks {
    Tasks {
        new_task: "+ New task".into(),
        new_width: 98,
        filter: "Open only".into(),
        search: "Search tasks".into(),
        gap: 4,
    }
}

fn agenda(narrow: bool, meetings: bool) -> Agenda {
    let title = match (narrow, meetings) {
        (_, true) => "New note",
        (true, false) => "+ New event",
        (false, false) => "New event",
    };
    Agenda {
        create: title.into(),
        create_width: if narrow { 119 } else { 121 },
        plan: "Plan my day".into(),
    }
}

pub fn variants() -> [Components; 4] {
    std::array::from_fn(|index| {
        let compact = index & 2 != 0;
        let active = index & 1 != 0;
        Components {
            dock: dock(compact),
            chat: chat(compact, active),
            tasks: tasks(compact, active),
            agenda: agenda(compact, active),
        }
    })
}
