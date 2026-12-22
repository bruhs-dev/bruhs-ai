use super::*;

#[derive(Clone, Copy)]
pub(in crate::dock::settings::code) struct Keys {
    pub(in crate::dock::settings::code) title: Key,
    pub(in crate::dock::settings::code) detail: Key,
    pub(in crate::dock::settings::code) run: Key,
    pub(in crate::dock::settings::code) preview: Key,
    pub(in crate::dock::settings::code) shortcut: Key,
    pub(in crate::dock::settings::code) edit: Key,
    pub(in crate::dock::settings::code) remove: Key,
}

macro_rules! row {
    ($prefix:literal,$number:literal) => {
        Keys {
            title: concat!($prefix, "-label", $number),
            detail: concat!($prefix, "-detail", $number),
            run: concat!($prefix, "-run", $number),
            preview: concat!($prefix, "-preview", $number),
            shortcut: concat!($prefix, "-shortcut", $number),
            edit: concat!($prefix, "-edit", $number),
            remove: concat!($prefix, "-remove", $number),
        }
    };
}
macro_rules! rows {
    ($($n:literal),+) => {
        const LOCAL: &[Keys] = &[$(row!("settings-project", $n)),+];
        const INHERITED: &[Keys] = &[$(row!("settings-environment", $n)),+];
    };
}

rows!(
    "", "-1", "-2", "-3", "-4", "-5", "-6", "-7", "-8", "-9", "-10", "-11", "-12", "-13", "-14",
    "-15"
);

pub(super) struct Slot {
    id: String,
    local: bool,
    index: usize,
}

impl Detail {
    pub(super) fn bind_commands(&mut self) {
        if !cfg!(target_os = "macos") || self.all().take(LOCAL.len() + 1).count() > LOCAL.len() {
            self.slots.clear();
            return;
        }
        let mut previous = std::mem::take(&mut self.slots);
        let local = self.local().len();
        previous.retain(|slot| {
            self.all()
                .enumerate()
                .any(|(i, a)| slot.local == (i < local) && slot.id == a.id)
        });
        let mut slots: Vec<Slot> = Vec::new();
        for (i, script) in self.all().enumerate() {
            let local = i < local;
            let slot = if let Some(index) = previous
                .iter()
                .position(|s| s.local == local && s.id == script.id)
            {
                previous.swap_remove(index)
            } else {
                let index = (0..LOCAL.len())
                    .find(|n| {
                        !previous
                            .iter()
                            .chain(&slots)
                            .any(|s| s.local == local && s.index == *n)
                    })
                    .expect("bounded action rows");
                Slot {
                    id: script.id.clone(),
                    local,
                    index,
                }
            };
            slots.push(slot);
        }
        self.slots = slots;
    }

    pub(in crate::dock::settings::code) fn keys(&self, index: usize) -> Option<Keys> {
        let slot = self.slots.get(index)?;
        Some(if slot.local { LOCAL } else { INHERITED }[slot.index])
    }

    pub(super) fn select_command(&mut self, id: u64) -> bool {
        if self.slots.is_empty() {
            return id == self.key() && self.selected < self.all().count();
        }
        let Some(index) = id
            .checked_sub(self.first)
            .and_then(|n| usize::try_from(n).ok())
            .filter(|&i| i < self.slots.len())
        else {
            return false;
        };
        self.selected = index;
        true
    }

    pub(super) fn focus_command(&self, cx: &mut Context<Action>) {
        if let Some(keys) = self.keys(self.selected) {
            if self.selected < self.local().len() {
                cx.focus(keys.edit);
            } else {
                cx.focus_first_available(vec![keys.run, keys.preview, ADD]);
            }
        } else if self.all().next().is_some() {
            cx.select(ACTIONS, self.key());
            cx.focus(ACTIONS);
        } else {
            cx.focus(ADD);
        }
    }
}
