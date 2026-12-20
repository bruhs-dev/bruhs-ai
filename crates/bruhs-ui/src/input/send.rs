/// Which drafts need the platform modifier to send.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SendShortcut {
    #[default]
    Enter,
    ModEnterMultiline,
    ModEnter,
}

impl SendShortcut {
    pub const OPTIONS: [(Self, &'static str); 3] = [
        (Self::Enter, "enter"),
        (Self::ModEnterMultiline, "mod-enter-multiline"),
        (Self::ModEnter, "mod-enter"),
    ];

    pub fn requires_modifier(self, draft: &str) -> bool {
        match self {
            Self::Enter => false,
            Self::ModEnterMultiline => draft.contains(['\n', '\r']),
            Self::ModEnter => true,
        }
    }

    pub fn id(self) -> &'static str {
        Self::OPTIONS
            .iter()
            .find(|(mode, _)| *mode == self)
            .map_or("enter", |(_, id)| *id)
    }

    /// Interpret Return after the editor has handled composition and code fences.
    pub fn enter(self, draft: &str, primary: bool, shift: bool) -> EnterAction {
        match (self.requires_modifier(draft), primary, shift) {
            (true, false, _) | (_, false, true) => EnterAction::Newline,
            (false, false, false) | (true, true, false) => EnterAction::Send,
            (false, true, false) | (true, true, true) => EnterAction::Opposite,
            (false, true, true) => EnterAction::Ignore,
        }
    }

    /// Describe the key that commits an edited queue entry.
    pub fn queue_edit_hint(self, draft: &str) -> &'static str {
        if !self.requires_modifier(draft) {
            "Enter to save  Esc to cancel"
        } else if cfg!(target_os = "macos") {
            "⌘Enter to save  Esc to cancel"
        } else {
            "Ctrl+Enter to save  Esc to cancel"
        }
    }
}

/// The composer's response to Return and its platform modifiers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EnterAction {
    Newline,
    Send,
    Opposite,
    Ignore,
}
