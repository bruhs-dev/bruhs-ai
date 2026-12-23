use super::*;
use peel::RowCommand;

const HISTORY_MENU: Key = "schedule-history";
const RESUME: Key = "schedule-resume";
const PAUSE: Key = "schedule-pause";
const EDIT: Key = "schedule-edit";
const RUN: Key = "schedule-run";
const DELETE: Key = "schedule-delete";

fn command(key: Key, label: &'static str) -> RowCommand {
    RowCommand {
        key,
        label: label.into(),
    }
}

fn timing(task: &AutomationSetup, snapshot: &ReactiveSnapshot) -> String {
    if !task.enabled() {
        return "Paused".into();
    }
    if matches!(task.source.kind, SourceKind::Webhook) {
        return "Listening".into();
    }
    let Some(deadlines) = &snapshot.next_run_by_source else {
        return "Enabled".into();
    };
    let Some(due) = deadlines.get(&task.source.id) else {
        return "Not scheduled".into();
    };
    format!("Next run {}", record::time(due.as_millis()))
}

pub(super) fn item(id: u64, task: &AutomationSetup, snapshot: &ReactiveSnapshot) -> Item {
    let sub = &task.subscription;
    let prompt = sub.webhook_prompt.as_deref().unwrap_or_else(|| {
        if service::shared(snapshot, task) {
            &sub.instructions
        } else {
            &task.agent.instructions
        }
    });
    let mut chars = prompt.trim().chars();
    let mut preview: String = chars.by_ref().take(180).collect();
    if chars.next().is_some() {
        preview.push('…');
    }
    let mut commands = vec![command(HISTORY_MENU, "History")];
    if !matches!(task.source.kind, SourceKind::Webhook) {
        commands.push(command(EDIT, "Edit"));
    }
    if service::can_run(task) {
        commands.push(command(RUN, "Run now"));
    }
    commands.push(if task.enabled() {
        command(PAUSE, "Pause")
    } else {
        command(RESUME, "Resume")
    });
    if service::can_delete(task) {
        commands.push(command(DELETE, "Delete"));
    }
    let mut item = Item::new(id, task.title())
        .emphasized(true)
        .switch(task.enabled())
        .check_label(format!("Enable {}", task.title()))
        .detail(preview.split_whitespace().collect::<Vec<_>>().join(" "))
        .footer_lead(record::schedule(&task.source.kind))
        .footer(timing(task, snapshot), None)
        .context_menu(commands);
    if let Some(last) = snapshot
        .runs
        .iter()
        .filter(|run| {
            run.agent_id == task.agent.id && run.subscription_id.as_ref() == Some(&sub.id)
        })
        .max_by_key(|run| run.created_at)
    {
        item = item.trailing(format!("Last run · {}", run_label(last.status)));
    }
    item
}

pub(super) fn read_only(items: &Rows) -> Rows {
    items.map_items(|item| {
        let mut row = item.clone();
        row.switch = false;
        row.checked = None;
        row.check_label = None;
        row.context_menu([command(HISTORY_MENU, "History")])
    })
}

impl Automations {
    pub(super) fn list(&self, writable: bool, width: f64) -> View<Action> {
        let writable = writable && self.editor.is_none();
        let scheduled = self.scheduled_cards.is_some();
        let rows = self.scheduled_cards.as_deref().map_or_else(
            || self.rows.clone(),
            |cards| cards.rows(&self.rows, writable, width),
        );
        let mut list = list_box(LIST, self.tab.info().1, rows, |key| edit(Edit::Open(key)))
            .initial_selection(self.first)
            .wrap_navigation();
        if scheduled {
            list = list
                .on_extend(|key| edit(Edit::Row(key, HISTORY_MENU)))
                .on_context_menu(|key, command| edit(Edit::Row(key, command)));
            if writable {
                list = list.on_check(|key, enabled| {
                    edit(Edit::Row(key, if enabled { RESUME } else { PAUSE }))
                });
            }
        }
        list
    }

    pub(super) fn scheduled_action(
        &mut self,
        key: u64,
        command: Key,
        writable: bool,
        cx: &mut Context<Action>,
    ) -> Option<Edit> {
        if self.active.is_some()
            || self.loading
            || self.tab != Tab::Scheduled
            || self.routine.is_some()
        {
            return None;
        }
        let rows = &self.scheduled_cards.as_ref()?.switches;
        let row = rows.position(key)?;
        let item = rows.items().get(row)?;
        if !item.commands.as_ref()?.iter().any(|c| c.key == command) {
            return None;
        }
        let index = *self.targets.get(row)?;
        if command == HISTORY_MENU {
            self.open(index, true, cx);
            self.from_list = true;
            return None;
        }
        if !writable {
            return None;
        }
        let edit = match command {
            RESUME if item.checked == Some(false) => Edit::Toggle,
            PAUSE if item.checked == Some(true) => Edit::Toggle,
            RUN => Edit::Run,
            EDIT => Edit::Modify,
            DELETE => Edit::Delete,
            _ => return None,
        };
        self.active = Some(index);
        self.from_list = true;
        Some(edit)
    }

    pub(super) fn focus_task(&self, index: usize, cx: &mut Context<Action>) {
        if let Some(row) = self.targets.iter().position(|i| *i == index) {
            cx.select(LIST, self.first + row as u64);
        }
        cx.focus(LIST);
    }
}
