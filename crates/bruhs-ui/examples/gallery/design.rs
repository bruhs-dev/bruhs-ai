use super::layout::*;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Design {
    pub title: String,
    pub buttons: String,
    pub padding: u16,
    pub gap: u16,
    pub choices_first: bool,
    pub show_keys: bool,
}

impl Default for Design {
    fn default() -> Self {
        Self {
            title: TITLE.into(),
            buttons: BUTTONS.into(),
            padding: PADDING,
            gap: GAP,
            choices_first: CHOICES_FIRST,
            show_keys: SHOW_KEYS,
        }
    }
}

impl Design {
    pub fn parse(line: &str) -> Option<Self> {
        let [title, buttons, padding, gap, choices, keys]: [&str; 6] = line
            .strip_prefix("layout ")?
            .split('\t')
            .collect::<Vec<_>>()
            .try_into()
            .ok()?;
        if [title, buttons]
            .iter()
            .any(|s| s.trim().is_empty() || s.chars().count() > 48 || s.contains(char::is_control))
        {
            return None;
        }
        Some(Self {
            title: title.into(),
            buttons: buttons.into(),
            padding: padding.parse().ok().filter(|n| *n <= 60)?,
            gap: gap.parse().ok().filter(|n| *n <= 48)?,
            choices_first: choices.parse().ok()?,
            show_keys: keys.parse().ok()?,
        })
    }
}
