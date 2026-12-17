use super::*;

#[derive(Default)]
pub(super) struct Keys {
    next: u64,
    pub values: Vec<u64>,
}
impl Keys {
    pub fn extend(&mut self, len: usize) {
        while self.values.len() < len {
            self.values.push(self.next);
            self.next += 1;
        }
        debug_assert_eq!(self.values.len(), len);
    }
    pub fn index(&self, id: u64) -> Option<usize> {
        self.values.binary_search(&id).ok()
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Remove {
    Project(u64),
    Task(u64),
    Cancel,
    Confirm,
}

pub(super) struct Confirmation {
    target: Remove,
    prompt: String,
}

impl Confirmation {
    pub(super) fn dialog(&self, bounds: Rect) -> Dialog<Action> {
        let task = matches!(self.target, Remove::Task(_));
        let dismiss = edit(Edit::Remove(Remove::Cancel));
        let theme = appearance::theme();
        let width = (bounds.width - 24.).clamp(0., 448.);
        let height = (bounds.height - 24.).clamp(0., if task { 204. } else { 174. });
        let mut body = vec![
            row([
                label(
                    "remove-heading",
                    if task {
                        "Delete task"
                    } else {
                        "Delete project"
                    },
                )
                .control_style(ControlStyle {
                    text: theme.body,
                    ..Default::default()
                }),
                button("remove-close", "Close", dismiss.clone())
                    .width(54)
                    .control_style(ControlStyle {
                        svg: Some(appearance::icon(icons::CLOSE, "").bytes),
                        icon_only: true,
                        text: theme.secondary,
                        ..Default::default()
                    }),
            ])
            .center_items()
            .height(30),
            label("remove-prompt", &self.prompt)
                .height(42)
                .control_style(ControlStyle {
                    text: theme.body,
                    wrap_label: true,
                    ..Default::default()
                }),
        ];
        if task {
            body.push(
                label(
                    "remove-warning",
                    bruhs_models::logic::task_detail::DELETE_TASK_NOTE,
                )
                .height(22),
            );
        }
        body.push(
            row([
                spacer(),
                button("remove-cancel", "Cancel", dismiss.clone()).width(86),
                appearance::destructive(
                    "remove-confirm",
                    "Delete",
                    edit(Edit::Remove(Remove::Confirm)),
                )
                .width(78),
            ])
            .gap(8)
            .height(32),
        );
        Dialog {
            bounds: Rect {
                x: (bounds.width - width) / 2.,
                y: (bounds.height - height) / 2.,
                width,
                height,
            },
            body: column(body)
                .gap(12)
                .padding(16)
                .background(peel::Rgb::from_hex(appearance::prose().palette.surface[2]))
                .corner_radius(14),
            dismiss,
        }
    }
}

impl Sidebar {
    pub(super) fn remove_work(&mut self, action: Remove, cx: &mut Context<Action>) {
        let b = &mut self.dock.board;
        let (target, confirmed) = match action {
            Remove::Confirm | Remove::Cancel => {
                let Some(dialog) = b.confirmation.take() else {
                    return;
                };
                if matches!(action, Remove::Cancel) {
                    cx.focus(if matches!(dialog.target, Remove::Task(_)) {
                        "task-delete"
                    } else {
                        "task-projects"
                    });
                    return;
                }
                (dialog.target, true)
            }
            _ => (action, false),
        };
        let (project, indices, prompt) = match target {
            Remove::Project(key) => {
                let Some(i) = b.projects.keys.index(key) else {
                    return;
                };
                let p = &b.projects.records[i];
                if b.projects.linked(&p.id) {
                    return;
                }
                let indices: Vec<_> = b
                    .items
                    .iter()
                    .enumerate()
                    .filter_map(|(i, t)| (t.project_id.as_ref() == Some(&p.id)).then_some(i))
                    .collect();
                let count = indices.len();
                let suffix = if count == 1 { "" } else { "s" };
                (
                    Some(i),
                    indices,
                    format!("Delete project \"{}\" and {count} task{suffix}?", p.name),
                )
            }
            Remove::Task(key) => {
                let Some(i) = b.keys.index(key) else { return };
                (
                    None,
                    vec![i],
                    bruhs_models::logic::task_detail::delete_task_prompt(&b.items[i].title),
                )
            }
            _ => return,
        };
        if !confirmed && !indices.is_empty() {
            b.confirmation = Some(Confirmation { target, prompt });
            cx.focus("remove-cancel");
            return;
        }
        let removed = project.map(|i| {
            let p = Arc::make_mut(&mut b.projects.records).remove(i);
            b.projects.keys.values.remove(i);
            if b.projects.selected.as_ref() == Some(&p.id) {
                b.projects.selected = None;
            }
            (i, p.id)
        });
        if let Some(copy) = &mut self.workspace_copy {
            copy.remove_work(removed, &indices, &b.items, b.projects.selected.clone(), cx);
        }
        let mut removed = indices.into_iter().peekable();
        let mut index = 0;
        let mut write = 0;
        Arc::make_mut(&mut b.items).retain(|_| {
            let keep = removed.next_if_eq(&index).is_none();
            if keep {
                b.keys.values[write] = b.keys.values[index];
                write += 1;
            }
            index += 1;
            keep
        });
        b.keys.values.truncate(write);
        b.projects.refresh(&b.items);
        b.refresh();
        cx.focus(if b.projects.picker.is_some() || project.is_some() {
            if b.projects.records.is_empty() {
                "task-all"
            } else {
                "task-projects"
            }
        } else if b.rows.items().is_empty() {
            "task-new"
        } else {
            b.target()
        });
        self.schedule_checkpoint(cx, false);
    }
}
