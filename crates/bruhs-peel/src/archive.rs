use super::*;
use bruhs_models::logic::{
    settings_search::normalize_search,
    sidebar::{
        archived_count, archived_timing, thread_delete_question, ARCHIVED_DELETE_DETAIL,
        ARCHIVED_THREADS_EMPTY, ARCHIVED_THREADS_TITLE,
    },
};
use std::{io, sync::Arc};

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Entry {
    pub id: String,
    pub archived_at: Option<EpochMs>,
}

#[derive(Clone)]
pub(super) enum Change {
    Store(EpochMs, String),
    Restore(String),
    Delete,
}

#[derive(Clone)]
pub(super) enum Event {
    Store(u64),
    AskRemove(u64),
    Remove,
    KeepThread,
    Query(String),
    Options(u64),
    Restore(u64),
    Ask(u64),
    Delete(u64),
    Back,
}

const LIST: Key = "archive-list";
const REMOVE_CANCEL: Key = "thread-delete-cancel";
const FILTER: Key = "archive-filter";
pub(super) const LINK: Key = "settings-archived";

#[derive(Default)]
pub(super) struct Archive {
    pub threads: HashMap<String, Thread>,
    pub order: Vec<Entry>,
    query: String,
    search: Option<peel::RowSearch>,
    target: Option<(u64, bool)>,
    removing: Option<u64>,
}

impl Archive {
    fn search(&self) -> &peel::RowSearch {
        self.search.as_ref().expect("open archive")
    }

    pub(super) fn close(&mut self) {
        self.search = None;
        self.target = None;
        self.query.clear();
    }
}

fn action(event: Event) -> Action {
    Action::Archive(event)
}

impl Sidebar {
    pub(super) fn active_ids(&self) -> impl Iterator<Item = &String> {
        let all = self.ids.len() == self.threads.len();
        self.ids
            .iter()
            .filter(move |id| all || self.threads.contains_key(*id))
    }

    pub(super) fn can_archive(&self, key: u64) -> bool {
        self.workspace_copy
            .as_ref()
            .is_none_or(|writer| writer.contains(key))
            && self.live.as_ref().is_none_or(|live| live.can_archive(key))
    }

    pub(super) fn load_archive(&mut self, order: Vec<Entry>) -> io::Result<()> {
        if order.is_empty() {
            return Ok(());
        }
        for entry in &order {
            let thread = self
                .threads
                .remove(&entry.id)
                .filter(|_| entry.id != self.current)
                .ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidData, "Invalid archive identity")
                })?;
            self.archive.threads.insert(entry.id.clone(), thread);
        }
        self.archive.order = order;
        Ok(())
    }

    fn saved_move(&mut self, id: String, change: Change, cx: &mut Context<Action>) {
        if let Some(writer) = &mut self.workspace_copy {
            writer.save_archive(id, change, cx);
        }
        self.schedule_checkpoint(cx, false);
        self.details = None;
        self.arm_snooze(cx);
    }

    fn store_thread(&mut self, key: u64, cx: &mut Context<Action>) {
        if !self.can_archive(key) {
            return;
        }
        let Some(id) = usize::try_from(key)
            .ok()
            .and_then(|k| self.ids.get(k))
            .cloned()
        else {
            return;
        };
        let Some(thread) = self.threads.remove(&id) else {
            return;
        };
        let project = thread.project;
        let at = EpochMs::now();
        let change = Change::Store(at, thread.draft.clone());
        self.archive.order.insert(
            0,
            Entry {
                id: id.clone(),
                archived_at: Some(at),
            },
        );
        self.archive.threads.insert(id.clone(), thread);
        self.unread.remove(&id);
        self.forget_undo(&id, cx);
        self.regroup();
        if self.current == id {
            self.start_thread(project, ThreadStart::Placeholder, cx);
        } else {
            self.refresh();
        }
        self.saved_move(id, change, cx);
    }

    fn forget_deleted(&mut self, key: u64, id: &str, thread: &Thread, cx: &mut Context<Action>) {
        self.clean_deleted(id, thread, cx);
        if let Some(state) = &mut self.panel.lifecycle {
            state.forget(id, key);
        }
        self.layout.unlink(id, thread);
        self.ids[usize::try_from(key).expect("thread index")].clear();
        if let Some(live) = &mut self.live {
            live.forget_chat(key);
        }
        for child in self
            .threads
            .values_mut()
            .chain(self.archive.threads.values_mut())
        {
            if child.parent.as_deref() == Some(id) {
                child.parent = None;
                if let Some(live) = &mut self.live {
                    live.forget_parent(child.key);
                }
            }
        }
    }

    pub(super) fn remove_thread(&mut self, key: u64, cx: &mut Context<Action>) {
        if !self.can_archive(key) {
            return;
        }
        let Some(id) = usize::try_from(key)
            .ok()
            .and_then(|k| self.ids.get(k))
            .cloned()
        else {
            return;
        };
        let Some(thread) = self.threads.remove(&id) else {
            return;
        };
        self.unread.remove(&id);
        self.forget_undo(&id, cx);
        self.forget_deleted(key, &id, &thread, cx);
        self.regroup();
        if self.current == id {
            self.start_thread(thread.project, ThreadStart::Placeholder, cx);
        } else {
            self.refresh();
        }
        self.saved_move(id, Change::Delete, cx);
    }

    pub(super) fn removing(&self) -> Option<&str> {
        let key = self.archive.removing?;
        Some(self.threads.get(self.id(key))?.title.as_str())
    }

    pub(super) fn remove_dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        let title = self.removing()?;
        let dismiss = action(Event::KeepThread);
        let controls = appearance::controls();
        let (theme, prose) = (controls.theme, controls.prose);
        let ink = |index: usize| Some(Rgb::from_hex(prose.palette.text[index]));
        let id = self.id(self.archive.removing?);
        let text = self.removal_detail(id);
        let lines = u16::try_from(text.lines().count().max(1)).unwrap_or(u16::MAX);
        let detail_height = lines.saturating_mul(18);
        let width = (bounds.width - 24.).clamp(0., 448.);
        let height = (bounds.height - 24.).clamp(0., 114. + f64::from(detail_height));
        let question = label("thread-delete-question", thread_delete_question(title))
            .height(21)
            .control_style(ControlStyle {
                text: TextStyle {
                    font: prose.heading,
                    size: 16,
                    foreground: ink(0),
                    ..theme.body
                },
                ..Default::default()
            });
        let detail = label("thread-delete-detail", text)
            .height(detail_height)
            .control_style(ControlStyle {
                text: TextStyle {
                    foreground: ink(2),
                    ..appearance::small_action()
                },
                wrap_label: lines > 1,
                ..Default::default()
            });
        let buttons = row([
            spacer(),
            controls
                .button(
                    REMOVE_CANCEL,
                    "Cancel",
                    dismiss.clone(),
                    bruhs_ui::controls::ButtonStyle::Ghost,
                    controls.modal_surface(),
                )
                .width(70),
            appearance::destructive("thread-delete-confirm", "Delete", action(Event::Remove))
                .width(64),
        ])
        .gap(8)
        .height(28);
        let body = column([
            question,
            spacer().height(10),
            detail,
            spacer().height(24),
            buttons,
        ])
        .gap(0)
        .padding_xy(16, 16);
        Some(Dialog {
            bounds: Rect {
                x: (bounds.width - width) / 2.,
                y: (bounds.height - height) / 2.,
                width,
                height,
            },
            body: appearance::modal_panel(body),
            dismiss,
        })
    }

    pub(super) fn archive_event(&mut self, event: Event, cx: &mut Context<Action>) {
        match event {
            Event::Store(key) => {
                if !self.dock.open() {
                    self.store_thread(key, cx);
                }
                return;
            }
            Event::AskRemove(key) => {
                if !self.dock.open()
                    && self.can_archive(key)
                    && self.rows.position(key).is_some()
                    && self.task_linked_removable(self.id(key))
                {
                    self.archive.removing = Some(key);
                    cx.focus(REMOVE_CANCEL);
                }
                return;
            }
            Event::Remove | Event::KeepThread => {
                let Some(key) = self.archive.removing.take() else {
                    return;
                };
                if matches!(event, Event::Remove) && !self.delete_task_thread(key, cx) {
                    self.remove_thread(key, cx);
                } else {
                    cx.select("threads", key);
                }
                if !self.task_threads.failing() {
                    cx.focus("threads");
                }
                return;
            }
            _ => {}
        }
        if !self.dock.archived() {
            return;
        }
        let archive = &mut self.archive;
        let visible = |key| archive.search().rows().position(key).is_some();
        match event {
            Event::Query(text) if archive.target.is_none() => {
                archive
                    .search
                    .as_mut()
                    .expect("open archive")
                    .set_query(&text);
                archive.query = text;
            }
            Event::Back => {
                archive.target = None;
                cx.focus(LIST);
            }
            Event::Options(key) if visible(key) && archive.target.is_none() => {
                archive.target = Some((key, false));
                cx.focus("archive-restore");
            }
            Event::Ask(key) if visible(key) && archive.target.is_none_or(|t| t == (key, false)) => {
                archive.target = Some((key, true));
                cx.focus("archive-cancel");
            }
            Event::Delete(key) | Event::Restore(key) if visible(key) => {
                let delete = matches!(event, Event::Delete(_));
                if (delete && archive.target != Some((key, true)))
                    || (!delete && archive.target.is_some_and(|t| t != (key, false)))
                {
                    return;
                }
                let id = self.id(key).to_owned();
                let Some(thread) = self.archive.threads.remove(&id) else {
                    return;
                };
                self.archive.order.retain(|entry| entry.id != id);
                self.archive.target = None;
                let change = if delete {
                    self.forget_deleted(key, &id, &thread, cx);
                    Change::Delete
                } else {
                    let change = Change::Restore(thread.draft.clone());
                    self.threads.insert(id.clone(), thread);
                    change
                };
                self.saved_move(id, change, cx);
                if !delete {
                    self.refresh_shelves();
                }
                let search = self.archive.search.as_mut().expect("open archive");
                search.remove(key);
                cx.focus(if !search.rows().items().is_empty() {
                    LIST
                } else if !self.archive.order.is_empty() {
                    FILTER
                } else {
                    LINK
                });
            }
            _ => {}
        }
    }

    pub(super) fn open_archive(&mut self, cx: &mut Context<Action>) {
        self.archive.query.clear();
        self.archive.target = None;
        self.archive_rows();
        cx.focus(LINK);
    }

    fn archive_rows(&mut self) {
        let now = EpochMs::now();
        let commands: Arc<[RowCommand]> = Arc::new([
            RowCommand {
                key: "restore",
                label: "Restore".into(),
            },
            RowCommand {
                key: "delete",
                label: "Delete archived thread".into(),
            },
        ]);
        let rows = Rows::with_buttons(
            self.archive.order.iter().map(|entry| {
                let thread = &self.archive.threads[&entry.id];
                let project = self.project_name(thread);
                let at = entry
                    .archived_at
                    .unwrap_or_else(|| EpochMs::saturating_from_i64(thread.updated_at_ms));
                let age = format_relative_ms(at, now, RelativeTimeStyle::Compact);
                let timing = archived_timing(entry.archived_at.is_some(), &age);
                let detail = if project.is_empty() {
                    timing
                } else {
                    [project, ", ", timing.as_str()].concat()
                };
                Item::new(thread.key, thread.title.as_str())
                    .detail(detail)
                    .context_menu(commands.clone())
            }),
            [
                RowButton {
                    key: "restore",
                    width: 84,
                    icon: None,
                },
                RowButton {
                    key: "delete",
                    width: 32,
                    icon: Some(appearance::icon(icons::IconName::Trash.path(), "").bytes),
                },
            ],
        )
        .expect("distinct archived threads")
        .with_danger(appearance::danger_menu(), &["delete"][..]);
        let mut search = rows.searchable(normalize_search, |item| {
            let thread = &self.archive.threads[self.id(item.id)];
            let project = self.project_name(thread);
            [project, " ", item.label.as_ref()].concat()
        });
        search.set_query(&self.archive.query);
        self.archive.search = Some(search);
    }

    pub(super) fn archive_prompt(&self) -> bool {
        self.archive.target.is_some()
    }

    pub(super) fn archive_view(&self) -> View<Action> {
        let archive = &self.archive;
        if let Some((key, confirm)) = archive.target {
            let title = &archive.threads[self.id(key)].title;
            let cancel = button("archive-cancel", "Cancel", action(Event::Back)).height(36);
            return if confirm {
                column([
                    label("archive-question", thread_delete_question(title)).height(46),
                    label("archive-warning", ARCHIVED_DELETE_DETAIL).height(52),
                    row([
                        cancel,
                        appearance::destructive(
                            "archive-confirm",
                            "Delete",
                            action(Event::Delete(key)),
                        )
                        .height(36),
                    ])
                    .height(36),
                ])
            } else {
                column([
                    label("archive-thread", title.clone()).height(46),
                    button("archive-restore", "Restore", action(Event::Restore(key))).height(36),
                    button(
                        "archive-delete",
                        "Delete archived thread",
                        action(Event::Ask(key)),
                    )
                    .height(36),
                    cancel,
                ])
            };
        }
        if archive.order.is_empty() {
            return label("archive-empty", ARCHIVED_THREADS_EMPTY);
        }
        let total = archived_count(archive.order.len());
        let count = if !archive.search().is_filtering() {
            total
        } else {
            format!("{} of {total}", archive.search().rows().items().len())
        };
        let mut items = Vec::new();
        if archive.order.len() > 5 || !archive.query.is_empty() {
            let mut field = input(FILTER, "Filter archived threads", &archive.query, |q| {
                action(Event::Query(q))
            })
            .height(32);
            if !archive.query.is_empty() {
                field = field.on_cancel(action(Event::Query(String::new())));
            }
            if !archive.search().rows().items().is_empty() {
                field = field.navigates(LIST);
            }
            items.push(field);
        }
        items.push(label("archive-count", count).height(28).padding_xy(16, 0));
        if archive.search().rows().items().is_empty() {
            items.push(label("archive-no-match", "No matching threads").height(32));
        } else {
            items.push(
                list_box(
                    LIST,
                    ARCHIVED_THREADS_TITLE,
                    archive.search().rows().clone(),
                    |key| action(Event::Options(key)),
                )
                .without_default_selection()
                .on_context_menu(|key, operation| {
                    action(if operation == "restore" {
                        Event::Restore(key)
                    } else {
                        Event::Ask(key)
                    })
                }),
            );
        }
        column(items).gap(8)
    }
}
