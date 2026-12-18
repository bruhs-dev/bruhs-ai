use super::{ButtonStyle, Controls};
use crate::{
    input::language::{language, LANGUAGES},
    tokens,
};
use peel::{column, heading, input, list_box, row, Item, Rows, View};
use std::sync::atomic::{AtomicU64, Ordering};

/// A searchable code-fence language menu. Keep it alive while the menu is open.
pub struct LanguagePicker {
    tag: String,
    query: String,
    rows: Rows,
    first_id: u64,
    selected: Option<u64>,
}

impl LanguagePicker {
    pub fn new(current_tag: &str) -> Self {
        let mut picker = Self {
            tag: current_tag.to_owned(),
            query: String::new(),
            rows: Rows::default(),
            first_id: 0,
            selected: None,
        };
        picker.filter(String::new());
        picker
    }

    /// Preserve unfamiliar aliases beside the canonical name.
    pub fn label(tag: &str) -> String {
        match language(tag) {
            Some(item)
                if tag.eq_ignore_ascii_case(item.id) || tag.eq_ignore_ascii_case(item.tag) =>
            {
                item.label.to_owned()
            }
            Some(item) => format!("{} ({tag})", item.label),
            None => tag.to_owned(),
        }
    }

    pub fn filter(&mut self, query: String) {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let count = u64::try_from(LANGUAGES.len()).expect("bounded grammar table");
        self.first_id = NEXT.fetch_add(count + 1, Ordering::Relaxed);
        self.query = query;
        let needle = self.query.trim().to_lowercase();
        let exact = if needle.is_empty() {
            None
        } else {
            language(&needle)
        };
        let matches = |label: &str, id: &str| {
            if needle.is_empty() {
                return true;
            }
            let name = label.to_lowercase();
            needle
                .split_whitespace()
                .all(|word| name.contains(word) || id.contains(word))
        };
        let current = language(&self.tag);
        let mut choices = Vec::with_capacity(LANGUAGES.len() + 1);
        let mut selected = None;
        if current.is_none() && matches(&self.tag, "") {
            let id = self.first_id + count;
            choices.push(Item::new(id, self.tag.as_str()));
            selected = Some(id);
        }
        for (id, item) in (self.first_id..).zip(LANGUAGES) {
            let hit = exact.is_some_and(|found| found.id == item.id);
            if !hit && !matches(item.label, item.id) {
                continue;
            }
            if current.is_some_and(|found| found.id == item.id) {
                selected = Some(id);
            }
            let option = Item::new(id, item.label).trailing(item.tag);
            if hit {
                choices.insert(0, option);
            } else {
                choices.push(option);
            }
        }
        self.selected = if needle.is_empty() { selected } else { None };
        self.rows = Rows::new(choices).expect("distinct language IDs");
    }

    /// Resolve only a visible row from the current search. An empty string means plain text.
    /// Selecting an unrecognized original tag returns its literal spelling.
    pub fn choice(&self, id: u64) -> Option<&str> {
        self.rows.position(id)?;
        let index = usize::try_from(id.checked_sub(self.first_id)?).ok()?;
        Some(
            LANGUAGES
                .get(index)
                .map_or(self.tag.as_str(), |item| item.id),
        )
    }

    pub fn view<A: Clone>(
        &self,
        controls: &Controls,
        filter: fn(String) -> A,
        choose: fn(u64) -> A,
        close: A,
    ) -> View<A> {
        let header = row([
            heading("language-title", "Code language"),
            controls
                .button(
                    "language-cancel",
                    "Cancel",
                    close.clone(),
                    ButtonStyle::Ghost,
                    controls.theme.surface,
                )
                .width(80)
                .height(tokens::CONTROL_HEIGHT),
        ])
        .height(tokens::CONTROL_HEIGHT)
        .center_items();
        let search = input("language-search", "Search languages", &self.query, filter)
            .on_cancel(close)
            .height(tokens::CONTROL_HEIGHT);
        let Some(first) = self.rows.items().first() else {
            return column([
                header,
                search,
                controls.empty_state(("language-empty", "No matching languages."), None, None),
            ]);
        };
        let list = list_box(
            "language-options",
            "Code languages",
            self.rows.clone(),
            choose,
        )
        .wrap_navigation()
        .active_row(self.selected.unwrap_or(first.id));
        column([header, search.navigates("language-options"), list])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_picker_opens_on_the_current_language_and_displays_aliases() {
        for (tag, label, value) in [
            ("", "Plain text", ""),
            ("txt", "Plain text", ""),
            ("RS", "Rust", "rust"),
            ("Pyi", "Python (Pyi)", "python"),
            ("custom語", "custom語", "custom語"),
        ] {
            let picker = LanguagePicker::new(tag);
            assert_eq!(LanguagePicker::label(tag), label);
            assert_eq!(picker.choice(picker.selected.unwrap()), Some(value));
        }
    }

    #[test]
    fn language_picker_prioritizes_exact_aliases_and_matches_every_word() {
        let mut picker = LanguagePicker::new("rust");
        for (query, expected) in [
            ("  r  ", "r"),
            ("S", "asm"),
            ("  jSoNC ", "json"),
            ("c++", "cpp"),
            ("  plain TEXT ", ""),
            ("sharp C#", "csharp"),
            ("pwsh", "powershell"),
        ] {
            picker.filter(query.into());
            assert_eq!(picker.choice(picker.rows.items()[0].id), Some(expected));
        }
        picker.filter(String::new());
        assert_eq!(picker.choice(picker.selected.unwrap()), Some("rust"));
    }

    #[test]
    fn language_picker_rejects_old_rows_across_searches_and_reopens() {
        let mut picker = LanguagePicker::new("custom語");
        let original = picker.selected.unwrap();
        picker.filter("CUSTOM語".into());
        assert_eq!(picker.choice(original), None);
        let custom = picker.rows.items()[0].id;
        assert_eq!(picker.choice(custom), Some("custom語"));
        assert_eq!(LanguagePicker::new("other").choice(custom), None);
        picker.filter("no matches".into());
        assert!(picker.rows.items().is_empty());
        assert_eq!(picker.choice(custom), None);
        assert_eq!(picker.choice(u64::MAX), None);
    }
}
