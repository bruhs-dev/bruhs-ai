use super::*;
use bruhs_models::{
    life_record_detail, LifeSection, RecordDetail, SearchDocument, SearchKind, SelectedLifeRecord,
};
use bruhs_ui::calendar::{local_offset_minutes_east, wall_clock_from_instant};

fn date(timestamp: i64) -> String {
    let Some(local) = wall_clock_from_instant(timestamp, local_offset_minutes_east) else {
        return "Unknown date".into();
    };
    let minutes = local_offset_minutes_east(timestamp);
    let sign = if minutes < 0 { '-' } else { '+' };
    let offset = minutes.unsigned_abs();
    format!(
        "{} {sign}{:02}:{:02}",
        local.format("%Y-%m-%d %H:%M"),
        offset / 60,
        offset % 60
    )
}

impl Life {
    pub(in crate::dock) fn reject_search_record(&mut self) {
        self.discard_view();
    }

    pub(in crate::dock) fn search_detail(&mut self, doc: &SearchDocument) -> Option<RecordDetail> {
        let data = self.data.as_ref()?;
        let f = &data.finance;
        let h = &data.health;
        let id = &doc.id;
        let section = match doc.kind {
            SearchKind::Finance => LifeSection::Finance,
            SearchKind::Health => LifeSection::Health,
            _ => return None,
        };
        let item = life_record_detail(
            data,
            &SelectedLifeRecord {
                section,
                id: id.clone(),
            },
            date,
        )?;
        if doc.title != item.title {
            return None;
        }
        self.kind = match section {
            LifeSection::Finance if f.accounts.iter().any(|r| &r.id == id) => Kind::Account,
            LifeSection::Finance if f.transactions.iter().any(|r| &r.id == id) => Kind::Spend,
            LifeSection::Finance if f.budgets.iter().any(|r| &r.id == id) => Kind::Budget,
            LifeSection::Finance if f.income_streams.iter().any(|r| &r.id == id) => Kind::Income,
            LifeSection::Finance => Kind::Holding,
            LifeSection::Health if h.workouts.iter().any(|r| &r.id == id) => Kind::Workout,
            LifeSection::Health if h.sleep.iter().any(|r| &r.id == id) => Kind::Sleep,
            LifeSection::Health if h.recovery.iter().any(|r| &r.id == id) => Kind::Recovery,
            LifeSection::Health => Kind::Habit,
        };
        self.panel = Panel::Entries;
        Some(item)
    }
}

impl Sidebar {
    pub(in crate::dock) fn open_life_search(
        &mut self,
        path: &Path,
        cx: &mut Context<Action>,
    ) -> Result<(), String> {
        if self.dock.life.pending == Pending::Saving {
            return Err("Life is still saving. Try again in a moment.".into());
        }
        if self.dock.page == Page::Life {
            self.dock.life.load(path, cx);
        } else {
            self.open_life(cx);
        }
        Ok(())
    }
}
