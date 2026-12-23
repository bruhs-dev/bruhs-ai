use super::{appearance, Action, Context, Sidebar};
use bruhs_models::logic::sidebar::SidebarSection;
use peel::{DisclosureStyle, Item, Rgb, TextStyle};

mod folders;
pub(crate) use folders::{Folders, Grouping, Mode as CheckoutMode};

pub(super) const WORKING: u64 = u64::MAX;
pub(super) const SNOOZED: u64 = u64::MAX - 1;
pub(super) const SETTLED: u64 = u64::MAX - 2;

pub(super) enum Entry<'a> {
    Thread(&'a String),
    Grouped(&'a String),
    Folder {
        key: u64,
        label: String,
        checkout: &'a str,
        count: usize,
        open: bool,
    },
    Header(SidebarSection, usize, bool),
}

pub(crate) fn folder_key(key: u64) -> bool {
    (1 << 63..SETTLED).contains(&key)
}

pub(super) fn key(shelf: SidebarSection) -> u64 {
    match shelf {
        SidebarSection::Working => WORKING,
        SidebarSection::Snoozed => SNOOZED,
        SidebarSection::Settled => SETTLED,
        SidebarSection::Pinned | SidebarSection::Active => {
            unreachable!("Pinned and Active have cards but no fold headers")
        }
    }
}

pub(super) fn shelf(key: u64) -> Option<SidebarSection> {
    match key {
        WORKING => Some(SidebarSection::Working),
        SNOOZED => Some(SidebarSection::Snoozed),
        SETTLED => Some(SidebarSection::Settled),
        _ => None,
    }
}

pub(super) fn name(shelf: SidebarSection) -> &'static str {
    match shelf {
        SidebarSection::Working => "Working",
        SidebarSection::Snoozed => "Snoozed",
        SidebarSection::Settled => "Settled",
        SidebarSection::Pinned | SidebarSection::Active => {
            unreachable!("Pinned and Active have cards but no fold headers")
        }
    }
}

pub(super) fn header(shelf: SidebarSection, count: usize, open: bool) -> Item {
    Item::new(key(shelf), format!("{} ({count})", name(shelf))).disclosure(open)
}

pub(super) fn style() -> DisclosureStyle {
    static CHEVRON: std::sync::LazyLock<peel::SvgIcon> =
        std::sync::LazyLock::new(|| appearance::icon(bruhs_ui::icons::CHEVRON_DOWN, ""));
    let palette = appearance::prose().palette;
    let subtle = Rgb::from_hex(palette.text[4]);
    DisclosureStyle {
        label: TextStyle {
            size: 12,
            foreground: Some(subtle),
            ..appearance::small_label()
        },
        hover: Rgb::from_hex(palette.text[2]),
        rule: appearance::shelf_rule(),
        ring: Rgb::from_hex(palette.accent[3]),
        icon: CHEVRON.bytes,
        icon_ink: subtle,
        icon_size: 16,
        top: 8,
        height: bruhs_ui::tokens::CONTROL_HEIGHT,
        bottom: 4,
        inset: 7,
        gap: 8,
    }
}

impl Sidebar {
    fn fold(&mut self, shelf: SidebarSection) -> Option<&mut bool> {
        match shelf {
            SidebarSection::Working => Some(&mut self.folds.working),
            SidebarSection::Snoozed => Some(&mut self.folds.snoozed),
            SidebarSection::Settled => Some(&mut self.folds.settled),
            SidebarSection::Pinned | SidebarSection::Active => None,
        }
    }

    fn save_fold(&mut self, shelf: SidebarSection, cx: &mut Context<Action>) {
        let folds = self.folds;
        let Some(writer) = &mut self.workspace_copy else {
            return;
        };
        match shelf {
            SidebarSection::Working => writer.save_working(folds.working, cx),
            SidebarSection::Snoozed => writer.save_snoozed(folds.snoozed, cx),
            SidebarSection::Settled => writer.save_settled(folds.settled, cx),
            SidebarSection::Pinned | SidebarSection::Active => {}
        }
    }

    pub(super) fn toggle_fold(&mut self, key: u64, cx: &mut Context<Action>) {
        let Some(shelf) = shelf(key) else {
            return;
        };
        if let Some(open) = self.fold(shelf) {
            *open = !*open;
            self.save_fold(shelf, cx);
            self.refresh();
        }
    }

    pub(super) fn open_fold_for(&mut self, id: &str, cx: &mut Context<Action>) -> bool {
        if self.reveal_folder(id, cx) {
            return true;
        }
        let groups = &self.groups;
        let Some(shelf) = [
            (SidebarSection::Working, &groups.working),
            (SidebarSection::Snoozed, &groups.snoozed),
            (SidebarSection::Settled, &groups.settled),
        ]
        .into_iter()
        .find_map(|(shelf, ids)| ids.iter().any(|t| t == id).then_some(shelf)) else {
            return false;
        };
        match self.fold(shelf) {
            Some(open) if !*open => {
                *open = true;
                self.save_fold(shelf, cx);
                true
            }
            _ => false,
        }
    }

    pub(super) fn shelved_entries(&self) -> Vec<Entry<'_>> {
        let scoped = |id: &&String| self.in_sidebar_scope(&self.threads[*id]);
        let groups = &self.groups;
        let mut entries: Vec<_> = groups
            .pinned
            .iter()
            .filter(scoped)
            .map(Entry::Thread)
            .collect();
        let active = groups.active.iter().filter(scoped);
        if self.folders.enabled {
            entries.extend(self.folder_entries(active));
        } else {
            entries.extend(active.map(Entry::Thread));
        }
        for (shelf, ids, open) in [
            (SidebarSection::Working, &groups.working, self.folds.working),
            (SidebarSection::Snoozed, &groups.snoozed, self.folds.snoozed),
            (SidebarSection::Settled, &groups.settled, self.folds.settled),
        ] {
            let listed: Vec<_> = ids.iter().filter(scoped).collect();
            if listed.is_empty() {
                continue;
            }
            entries.push(Entry::Header(shelf, listed.len(), open));
            if open {
                entries.extend(listed.into_iter().map(Entry::Thread));
            }
        }
        entries
    }

    pub(super) fn thread_rows(&self) -> impl Iterator<Item = &Item> {
        self.rows.items().iter().filter(|row| !row.is_disclosure())
    }
}
