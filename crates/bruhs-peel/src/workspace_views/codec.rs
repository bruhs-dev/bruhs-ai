use crate::workspace_parts::{Agenda, Chat, Components, Dock, Tasks};
use std::ops::RangeInclusive;

struct Fields<'a>(std::str::Split<'a, char>);

impl Fields<'_> {
    fn number(&mut self, range: RangeInclusive<u16>) -> Option<u16> {
        self.0.next()?.parse().ok().filter(|n| range.contains(n))
    }

    fn label(&mut self) -> Option<String> {
        let s = self.0.next()?;
        (!s.trim().is_empty() && s.chars().count() <= 48 && !s.contains(char::is_control))
            .then(|| s.to_owned())
    }

    fn variant(&mut self) -> Option<Components> {
        Some(Components {
            dock: Dock {
                height: self.number(28..=48)?,
                gap: self.number(0..=16)?,
                settings_first: self.0.next()?.parse().ok()?,
                usage: self.label()?,
                settings: self.label()?,
            },
            chat: Chat {
                search: self.label()?,
                new_thread: self.label()?,
                new_width: self.number(64..=132)?,
                bottom_padding: self.number(0..=16)?,
                gutter: self.number(0..=24)?,
            },
            tasks: Tasks {
                new_task: self.label()?,
                new_width: self.number(68..=144)?,
                filter: self.label()?,
                search: self.label()?,
                gap: self.number(0..=12)?,
            },
            agenda: Agenda {
                create: self.label()?,
                create_width: self.number(72..=168)?,
                plan: self.label()?,
            },
        })
    }
}

pub(crate) fn parse(line: &str) -> Option<Box<[Components; 4]>> {
    let mut fields = Fields(line.strip_prefix("workspace-v1\t")?.split('\t'));
    let table = [
        fields.variant()?,
        fields.variant()?,
        fields.variant()?,
        fields.variant()?,
    ];
    fields.0.next().is_none().then(|| Box::new(table))
}
