#[derive(Debug, PartialEq)]
pub struct Components {
    pub dock: Dock,
    pub chat: Chat,
    pub tasks: Tasks,
    pub agenda: Agenda,
}

#[derive(Debug, PartialEq)]
pub struct Dock {
    pub height: u16,
    pub gap: u16,
    pub settings_first: bool,
    pub usage: String,
    pub settings: String,
}

#[derive(Debug, PartialEq)]
pub struct Chat {
    pub search: String,
    pub new_thread: String,
    pub new_width: u16,
    pub bottom_padding: u16,
    pub gutter: u16,
}

#[derive(Debug, PartialEq)]
pub struct Tasks {
    pub new_task: String,
    pub new_width: u16,
    pub filter: String,
    pub search: String,
    pub gap: u16,
}

#[derive(Debug, PartialEq)]
pub struct Agenda {
    pub create: String,
    pub create_width: u16,
    pub plan: String,
}
