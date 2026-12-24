use super::*;

const MAC: bool = cfg!(target_os = "macos");
const LABEL_INSET: u16 = 2;
const RINGED_CLOSE_SIZE: u16 = 30;
const ACTION_WIDTH: u16 = 65;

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
        let controls = appearance::controls();
        let theme = controls.theme;
        let prose = controls.prose;
        let ink = |index: usize| Some(peel::Rgb::from_hex(prose.palette.text[index]));
        let width = (bounds.width - 24.).clamp(0., 448.);
        let height = (bounds.height - 24.).clamp(0., if task { 184. } else { 150. });
        let header = row([
            column([
                spacer().height(6),
                label(
                    "remove-heading",
                    if task {
                        "Delete task"
                    } else {
                        "Delete project"
                    },
                )
                .control_style(ControlStyle {
                    text: peel::TextStyle {
                        font: prose.heading,
                        size: 16,
                        foreground: ink(0),
                        ..theme.body
                    },
                    ..Default::default()
                }),
            ])
            .gap(0),
            button("remove-close", "Close", dismiss.clone())
                .width(if cfg!(target_os = "macos") {
                    RINGED_CLOSE_SIZE
                } else {
                    54
                })
                .height(RINGED_CLOSE_SIZE)
                .control_style(ControlStyle {
                    svg: Some(appearance::icon(icons::CLOSE, "").bytes),
                    svg_size: Some(16),
                    icon_only: true,
                    text: peel::TextStyle {
                        foreground: ink(3),
                        ..theme.secondary
                    },
                    ..Default::default()
                }),
            spacer().width(LABEL_INSET),
        ])
        .gap(0)
        .padding_xy(16 - LABEL_INSET, 10)
        .height(20 + RINGED_CLOSE_SIZE);
        let mut body = vec![
            spacer().exact_height(if MAC { 0.5 } else { 3. }),
            label("remove-prompt", &self.prompt)
                .height(22)
                .control_style(ControlStyle {
                    text: peel::TextStyle {
                        font: prose.code,
                        size: 14,
                        foreground: ink(0),
                        ..theme.body
                    },
                    line_height: MAC.then_some(22.),
                    wrap_label: true,
                    ..Default::default()
                }),
        ];
        if task {
            body.push(spacer().exact_height(if MAC { 15.5 } else { 16. }));
            body.push(
                label(
                    "remove-warning",
                    bruhs_models::logic::task_detail::DELETE_TASK_NOTE,
                )
                .height(18)
                .control_style(ControlStyle {
                    text: peel::TextStyle {
                        foreground: ink(2),
                        ..appearance::small_action()
                    },
                    line_height: MAC.then_some(18.),
                    ..Default::default()
                }),
            );
        }
        body.push(spacer().height(if MAC { 16 } else { 13 }));
        body.push(
            row([
                row([
                    spacer(),
                    controls
                        .small_button(
                            "remove-cancel",
                            "Cancel",
                            None,
                            dismiss.clone(),
                            bruhs_ui::controls::ButtonStyle::Ghost,
                            controls.modal_surface(),
                        )
                        .width(ACTION_WIDTH),
                    appearance::destructive(
                        "remove-confirm",
                        "Delete",
                        edit(Edit::Remove(Remove::Confirm)),
                    )
                    .width(ACTION_WIDTH),
                ])
                .gap(8),
                spacer().width(LABEL_INSET),
            ])
            .gap(0)
            .height(28),
        );
        let body = column([header, column(body).gap(0).padding_xy(16 - LABEL_INSET, 16)]).gap(0);
        Dialog {
            bounds: Rect {
                x: (bounds.width - width) / 2.,
                y: (bounds.height - height) / 2.,
                width,
                height,
            },
            body: appearance::modal_panel(body),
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
