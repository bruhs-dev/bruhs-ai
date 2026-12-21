use super::*;

const LIST_TASKS: Key = "meeting-linked-tasks";
const PAGE_SIZE: usize = 100;

#[derive(Default)]
pub(super) struct LinkedTasks {
    rows: Rows,
    items: Vec<Arc<Task>>,
    offset: usize,
}

impl LinkedTasks {
    fn page(&mut self, offset: usize, next: &mut u64) {
        self.offset = offset;
        let rows: Vec<_> = self.items[offset..]
            .iter()
            .take(PAGE_SIZE)
            .map(|task| {
                let row = Item::new(*next, task.title.as_str()).trailing(task.status().label());
                *next += 1;
                row
            })
            .collect();
        self.rows = Rows::new(rows).expect("monotonic linked task keys");
    }

    pub(super) fn view(&self) -> Option<View<Action>> {
        let count = u16::try_from(self.rows.items().len().min(3)).ok()?;
        if count == 0 {
            return None;
        }
        let title = "Tasks from this meeting";
        let list = list_box(LIST_TASKS, title, self.rows.clone(), |id| {
            command(Command::Task(id))
        });
        let mut body = vec![label("meeting-linked-tasks-title", title).height(24), list];
        let mut height = 30 + count * 34;
        let total = self.items.len();
        if total > PAGE_SIZE {
            let start = self.offset;
            let end = start + self.rows.items().len();
            body.push(
                row([
                    button(
                        "meeting-tasks-previous",
                        "Previous",
                        command(Command::TaskPage(false)),
                    )
                    .enabled(start > 0)
                    .width(80),
                    label(
                        "meeting-tasks-count",
                        format!("{}–{end} of {total}", start + 1),
                    ),
                    button(
                        "meeting-tasks-next",
                        "Next",
                        command(Command::TaskPage(true)),
                    )
                    .enabled(end < total)
                    .width(64),
                ])
                .height(30)
                .gap(6)
                .center_items(),
            );
            height += 36;
        }
        Some(column(body).height(height).gap(6))
    }
}

impl History {
    pub(super) fn with_tasks(
        &mut self,
        record: Arc<Record>,
        row: u64,
        tasks: &[Arc<Task>],
    ) -> detail::Detail {
        let mut detail = detail::Detail::new(record, row);
        detail.saved = true;
        detail.tasks.items = tasks
            .iter()
            .filter(|task| {
                task.source
                    .as_ref()
                    .is_some_and(|s| s.is_meeting(&detail.record.id))
            })
            .cloned()
            .collect();
        detail.tasks.page(0, &mut self.next);
        detail
    }
    pub(super) fn page_tasks(&mut self, forward: bool, cx: &mut Context<Action>) {
        let Some(detail) = self.summary.as_mut().filter(|d| !d.showing) else {
            return;
        };
        let tasks = &mut detail.tasks;
        let offset = if forward {
            tasks.offset + PAGE_SIZE
        } else {
            tasks.offset.saturating_sub(PAGE_SIZE)
        };
        if offset == tasks.offset || offset >= tasks.items.len() {
            return;
        }
        tasks.page(offset, &mut self.next);
        let end = offset + tasks.rows.items().len();
        cx.announce(&format!(
            "Meeting tasks {}–{end} of {}",
            offset + 1,
            tasks.items.len()
        ));
        cx.focus(LIST_TASKS);
    }
}

impl Results {
    pub(in crate::dock) fn all(path: &Path, first: u64) -> Result<Arc<Self>, ()> {
        read(path, Section::All, 0., first)
    }
}

impl Sidebar {
    pub(in crate::dock) fn meeting_start_key(&self) -> u64 {
        self.dock.agenda.history.next
    }

    pub(in crate::dock) fn open_source_meeting(
        &mut self,
        data: Arc<Results>,
        id: &str,
        started: f64,
        cx: &mut Context<Action>,
    ) -> bool {
        if !data.links.iter().any(
            |link| matches!(link,Link::Meeting(record) if record.id==id && record.started==started),
        ) {
            return false;
        }
        self.enter_agenda(true, cx);
        let agenda = &mut self.dock.agenda;
        if agenda.current_folder().is_some() {
            agenda.leave_folder();
            agenda.refresh(true, &self.dock.board.items);
        }
        agenda.history.section = Some(Section::All);
        agenda.history.pending = Some(links::Destination {
            id: id.to_owned(),
            started: Some(started),
            passage: None,
        });
        self.edit_history(Command::Loaded(Ok(data)), cx);
        true
    }

    pub(super) fn follow_meeting_task(&mut self, key: u64, cx: &mut Context<Action>) {
        let h = &mut self.dock.agenda.history;
        let Some(detail) = h.summary.as_ref().filter(|d| !d.showing) else {
            return;
        };
        let Some(row) = detail.tasks.rows.position(key) else {
            return;
        };
        let id = &detail.tasks.items[detail.tasks.offset + row].id;
        if !self.dock.board.items.iter().any(|t| {
            t.id == *id
                && t.source
                    .as_ref()
                    .is_some_and(|s| s.is_meeting(&detail.record.id))
        }) {
            cx.announce("This task is no longer linked to the meeting.");
            return;
        }
        let id = id.clone();
        let previous = h.summary.take();
        if let Err(message) = self.open_task_record(&id, cx) {
            self.dock.agenda.history.summary = previous;
            cx.announce(&message);
            cx.focus(LIST_TASKS);
        } else {
            self.dock.agenda.leave_history(cx);
        }
    }
}
