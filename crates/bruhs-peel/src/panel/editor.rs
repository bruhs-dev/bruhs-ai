use super::{appearance, Action, Backend, Context, Event, Item, Panel, Rows, Sidebar};
use bruhs_models::{logic::editor::EditorDefinition, num::ToFloatLossy};
use peel::{column, label, list_box, Dialog, Rect};
use std::sync::Arc;

const JOB: &str = "panel-editor";
type Target = &'static EditorDefinition;

#[derive(Clone)]
pub(crate) enum Command {
    Files(u64),
    Open(u64),
    OpenWith(u64),
    Found(u64, Vec<Target>),
    Pick(u64),
    Cancel,
    Finished(u64, String, Result<&'static str, String>),
}

fn action(command: Command) -> Action {
    Action::Panel(Event::Editor(command))
}

struct Picker {
    file: u64,
    targets: Vec<Target>,
    rows: Rows,
}

#[derive(Default)]
pub(super) struct Editor {
    picker: Option<Picker>,
    files: bool,
    launching: Option<(u64, Arc<()>)>,
    pub(super) status: Option<String>,
}

impl Editor {
    pub(super) fn clear(&mut self, cx: &mut Context<Action>) {
        cx.cancel(JOB);
        *self = Self::default();
    }
}

impl Panel {
    pub(crate) fn choosing_editor(&self) -> bool {
        self.editor.files
            || self.editor.picker.is_some()
            || self.database.editing()
            || self.api.editing()
    }

    pub(super) fn editor_dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        let (title, rows, pick): (_, _, fn(u64) -> Action) =
            if let Some(picker) = &self.editor.picker {
                ("Open with…", picker.rows.clone(), |id| {
                    action(Command::Pick(id))
                })
            } else if self.editor.files {
                ("Open in editor", self.rows.clone(), |id| {
                    action(Command::Open(id))
                })
            } else {
                return None;
            };
        let width = bounds.width.min(360.);
        let height = bounds
            .height
            .min((rows.items().len().to_f64_lossy() * 44. + 64.).min(464.));
        Some(Dialog {
            bounds: Rect {
                x: (bounds.width - width) / 2.,
                y: (bounds.height - height) / 2.,
                width,
                height,
            },
            body: column([
                label("panel-editor-title", title).height(28),
                list_box("panel-editor-choices", title, rows, pick).wrap_navigation(),
            ])
            .padding(12)
            .background(appearance::theme().surface)
            .corner_radius(10),
            dismiss: action(Command::Cancel),
        })
    }
}

impl Sidebar {
    pub(super) fn editor_command(
        &mut self,
        command: Command,
        service: Arc<dyn Backend>,
        cx: &mut Context<Action>,
    ) {
        let p = &mut self.panel;
        if p.editor.launching.is_some() && !matches!(command, Command::Finished(..)) {
            return;
        }
        let (file, editor) = match command {
            Command::Files(first) => {
                if p.changes.target(first).is_none() {
                    return;
                }
                p.editor.clear(cx);
                p.editor.files = true;
                cx.focus("panel-editor-choices");
                return;
            }
            Command::Open(file) => (file, p.editor_id.clone()),
            Command::OpenWith(file) => (file, None),
            Command::Found(file, targets) => {
                if p.changes.target(file).is_none() {
                    return;
                }
                if targets.is_empty() {
                    p.editor.status = Some("No supported editors found".into());
                    return;
                }
                let rows: Vec<_> = targets
                    .iter()
                    .map(|target| {
                        p.serial += 1;
                        Item::new(p.serial, target.label)
                    })
                    .collect();
                p.editor.status = None;
                p.editor.picker = Some(Picker {
                    file,
                    targets,
                    rows: Rows::new(rows).expect("distinct editor ids"),
                });
                cx.focus("panel-editor-choices");
                return;
            }
            Command::Pick(id) => {
                let Some(picker) = &p.editor.picker else {
                    return;
                };
                let Some(index) = picker.rows.position(id) else {
                    return;
                };
                (picker.file, Some(picker.targets[index].id.to_owned()))
            }
            Command::Cancel => {
                p.editor.clear(cx);
                cx.focus("panel-review");
                return;
            }
            Command::Finished(file, id, result) => {
                if p.editor
                    .launching
                    .as_ref()
                    .is_none_or(|(pending, _)| *pending != file)
                {
                    return;
                }
                p.editor.launching = None;
                let remember = result.is_ok() && p.editor_id.as_ref() != Some(&id);
                p.editor.status = Some(match result {
                    Ok(label) => format!("Opened in {label}"),
                    Err(error) => format!("Open in editor failed: {error}"),
                });
                if remember {
                    p.editor_id = Some(id);
                    self.schedule_checkpoint(cx, false);
                }
                return;
            }
        };
        let Some((path, line)) = p.changes.target(file) else {
            return;
        };
        if p.choosing_editor() {
            cx.focus("panel-review");
        }
        p.editor.clear(cx);
        if p.root.is_none() {
            p.editor.status = Some("Open a project thread to open this file.".into());
            return;
        }
        let Some(id) = editor else {
            p.editor.status = Some("Finding editors…".into());
            cx.latest(JOB, move || action(Command::Found(file, service.editors())));
            return;
        };
        let path = path.to_owned();
        let checkout = self.file_checkout();
        let owner = Arc::new(());
        let pending = Arc::downgrade(&owner);
        let p = &mut self.panel;
        if cx.submit(JOB, move || {
            let result = checkout.and_then(|checkout| {
                let selected = || pending.upgrade().ok_or("The file is no longer selected.");
                selected()?;
                let root = checkout.file_root()?;
                selected()?;
                service.open_editor(root, &path, line, &id)
            });
            action(Command::Finished(file, id, result))
        }) {
            p.editor.launching = Some((file, owner));
            p.editor.status = Some("Opening…".into());
        } else {
            p.editor.status = Some("An editor is already opening.".into());
        }
    }
}
