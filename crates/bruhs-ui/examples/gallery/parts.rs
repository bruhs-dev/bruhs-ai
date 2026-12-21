#[derive(Clone, Debug, PartialEq)]
pub struct Parts {
    pub buttons: Vec<Button>,
    pub status: String,
    pub modes: [String; 3],
    pub choices: String,
    pub shortcut: String,
    pub history: String,
    pub placeholder: String,
    pub clear: String,
    pub clear_width: u16,
    pub status_first: bool,
    pub selected: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Button {
    pub face: Face,
    pub title: String,
    pub command: Command,
    pub enabled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Face {
    Primary,
    Outline,
    Soft,
    Ghost,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    Count,
    Reset,
}
