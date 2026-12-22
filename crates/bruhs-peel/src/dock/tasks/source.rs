use super::*;
use agenda::history::Results;

const LOAD: Key = "task-source-read";
const UNAVAILABLE: &str = "Source meeting is unavailable.";

pub(crate) struct Preview {
    key: u64,
    id: String,
    title: String,
    started: f64,
}

#[derive(Clone)]
pub(crate) enum Change {
    Loaded(Option<Arc<Preview>>),
    Open(Arc<Preview>),
    Follow(Arc<Preview>, Result<Arc<Results>, ()>),
}

fn source(change: Change) -> Action {
    edit(Edit::Source(change))
}

impl Board {
    pub(super) fn source_task(&self) -> Option<(u64, &str)> {
        let key = self.selected?;
        let task = self.items.get(self.keys.index(key)?)?;
        let WorkItemSource::Meeting { meeting_id, .. } = task.source.as_ref()?;
        Some((key, meeting_id))
    }

    pub(super) fn source_button(&self, task: &Task, key: u64) -> Option<View<Action>> {
        let WorkItemSource::Meeting { meeting_id, title } = task.source.as_ref()?;
        let resolved = self
            .source
            .as_ref()
            .filter(|p| p.key == key && p.id == *meeting_id);
        let name = resolved.map_or(title, |p| &p.title);
        let caption = if resolved.is_some() {
            format!("Open source meeting: {name}")
        } else if self.source_loading {
            format!("Looking up meeting: {name}")
        } else {
            format!("Unavailable: {name}")
        };
        let theme = appearance::theme();
        let style = ControlStyle {
            accessibility_label: Some(caption.clone()),
            text: peel::TextStyle {
                foreground: theme.heading.foreground,
                size: 13,
                ..appearance::small_action()
            },
            leading: true,
            text_padding: Some((12, 0)),
            radius: 6,
            ..Default::default()
        };
        let action = resolved.map_or(Change::Loaded(None), |p| Change::Open(p.clone()));
        Some(
            button("task-source-meeting", caption, source(action))
                .enabled(resolved.is_some())
                .corner_radius(style.radius)
                .control_style(style),
        )
    }
}

impl Sidebar {
    pub(crate) fn show_tasks(&mut self, cx: &mut Context<Action>) {
        self.enter_tasks(cx);
        let board = &self.dock.board;
        if cfg!(target_os = "macos") && board.columns.is_some() {
            if let Some(target) = board.selected.and_then(|key| board.visible_in(key)) {
                cx.focus_first_available(vec![target, "task-detail-title", "task-new"]);
            }
        }
        self.read_task_source(cx);
    }
    pub(in crate::dock) fn show_task_by_index(&mut self, index: u64, cx: &mut Context<Action>) {
        self.enter_tasks(cx);
        self.dock.board.reveal(index, cx);
        self.read_task_source(cx);
    }

    pub(super) fn read_task_source(&mut self, cx: &mut Context<Action>) {
        cx.cancel(LOAD);
        let board = &mut self.dock.board;
        board.source = None;
        board.source_loading = false;
        let (Some((key, id)), Some(path)) = (board.source_task(), self.dock.library.source.clone())
        else {
            return;
        };
        let id = id.to_owned();
        board.source_loading = true;
        cx.latest(LOAD, move || {
            let found = library::meetings(&path)
                .ok()
                .and_then(|meetings| meetings.into_iter().find(|m| m.id == id))
                .map(|m| {
                    let title = if m.title.trim().is_empty() {
                        "Untitled meeting".to_owned()
                    } else {
                        m.title
                    };
                    Arc::new(Preview {
                        key,
                        id,
                        title,
                        started: m.started_at_ms,
                    })
                });
            source(Change::Loaded(found))
        });
    }

    pub(super) fn task_source(&mut self, change: Change, cx: &mut Context<Action>) {
        let board = &self.dock.board;
        let (preview, result) = match change {
            Change::Loaded(found) => {
                self.dock.board.source =
                    found.filter(|p| board.source_task() == Some((p.key, p.id.as_str())));
                self.dock.board.source_loading = false;
                return;
            }
            Change::Open(p) => (p, None),
            Change::Follow(p, result) => (p, Some(result)),
        };
        if self.dock.open()
            || !board
                .source
                .as_ref()
                .is_some_and(|active| Arc::ptr_eq(active, &preview))
            || board.source_task() != Some((preview.key, preview.id.as_str()))
        {
            return;
        }
        if let Some(result) = result {
            if let Ok(data) = result {
                if self.open_source_meeting(data, &preview.id, preview.started, cx) {
                    self.dock.board.selected = None;
                    self.dock.board.source = None;
                    return;
                }
            }
            self.dock.board.source = None;
            cx.announce(UNAVAILABLE);
            cx.focus("task-detail-title");
        } else if let Some(path) = self.dock.library.source.clone() {
            let first = self.meeting_start_key();
            cx.latest(LOAD, move || {
                source(Change::Follow(preview, Results::all(&path, first)))
            });
        }
    }
}
