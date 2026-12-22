use super::{Desktop, CURRENT};
use bruhs_ui::text::Prose;
use peel::{Font, FontFamily};
use serde_json::Value;

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Faces {
    interface: Option<FontFamily>,
    code: Option<FontFamily>,
    prompt: Option<FontFamily>,
    terminal: Option<FontFamily>,
}

impl Faces {
    pub(super) fn read(saved: Option<&Value>, edits: Option<&Value>) -> Self {
        let get = |key: &str| edits.and_then(|s| s.get(key)).or_else(|| saved?.get(key));
        let family = |key: &str| {
            let name = get(key)?.as_str().filter(|name| !name.is_empty())?;
            FontFamily::available()
                .iter()
                .copied()
                .find(|f| f.name() == name)
        };
        let separate = get("separate").and_then(Value::as_bool) == Some(true);
        let code = family("code");
        Self {
            interface: family("interface"),
            code,
            prompt: if separate { family("prompt") } else { code },
            terminal: if separate { family("terminal") } else { code },
        }
    }
    pub(super) fn ui(self, fallback: Font, bold: bool) -> Font {
        self.interface.map_or(fallback, |f| f.face(bold, false))
    }
    pub(super) fn interface(self, mut prose: Prose) -> Prose {
        if let Some(face) = self.interface {
            prose.body.font = face.face(false, false);
            prose.heading = face.face(true, false);
            prose.strong = face.face(true, false);
            prose.emphasis = face.face(false, true);
            prose.strong_emphasis = face.face(true, true);
        }
        if let Some(code) = self.code {
            prose.code = code.face(false, false);
        }
        prose
    }
}

impl Desktop {
    pub(super) fn with_faces(mut self, faces: Faces) -> Self {
        self.fonts = faces;
        self
    }
}

pub(crate) fn prompt_font() -> Font {
    CURRENT.get().fonts.prompt.map_or_else(
        || super::themed_prose(CURRENT.get().palette).code,
        |font| font.face(false, false),
    )
}

pub(crate) fn terminal_font() -> Option<FontFamily> {
    CURRENT.get().fonts.terminal
}
