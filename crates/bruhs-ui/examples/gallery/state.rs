use peel::Key;
use std::fmt::Write;

#[derive(Default, Debug, PartialEq)]
pub(super) struct State {
    pub compose: bool,
    pub draft: String,
    pub offset: f64,
    pub selected: usize,
    pub count: u32,
    pub focus: Option<Key>,
}

impl State {
    pub fn encode(&self, focus: Option<Key>) -> String {
        let mut text = format!(
            "v1 {} {} {} {} {} ",
            self.compose,
            self.offset,
            self.selected,
            self.count,
            focus.unwrap_or("-")
        );
        for byte in self.draft.as_bytes() {
            write!(text, "{byte:02x}").expect("format into a string");
        }
        text
    }

    pub fn decode(text: &str) -> Option<Self> {
        if text == "new" {
            return Some(Self::default());
        }
        let mut fields = text.strip_prefix("v1 ")?.split(' ');
        let compose = fields.next()?.parse().ok()?;
        let offset = fields.next()?.parse().ok()?;
        let selected = fields.next()?.parse().ok()?;
        let count = fields.next()?.parse().ok()?;
        let key = fields.next()?;
        let hex = fields.next()?;
        if fields.next().is_some()
            || !hex.is_ascii()
            || !hex.len().is_multiple_of(2)
            || !(0.0..=1200.).contains(&offset)
            || selected > 2
        {
            return None;
        }
        let draft = (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok())
            .collect::<Option<Vec<_>>>()?;
        let draft = String::from_utf8(draft).ok()?;
        let focus = [
            "controls",
            "composer",
            "add",
            "reset",
            "soft",
            "draft-mode",
            "review-mode",
            "published-mode",
            "draft",
            "clear",
        ]
        .into_iter()
        .find(|&k| {
            k == key
                && (matches!(k, "controls" | "composer")
                    || compose == matches!(k, "draft" | "clear"))
        });
        Some(Self {
            compose,
            offset,
            selected,
            count,
            focus,
            draft,
        })
    }
}
