use super::{Action, Context, Event, Panel, Sidebar};
use crate::{appearance, icons};
use bruhs_models::{agent::AgentProvider, logic::editor::EditorDefinition};
use peel::{
    button, column, label, list_box, row, ControlStyle, Dialog, Item, Key, Rect, Rows, View,
};
use std::sync::Arc;

type Editor = &'static EditorDefinition;
const JOB: &str = "open-checkout";
const PRIMARY: Key = "detail-open-editor";
const MENU: Key = "detail-editor-picker";
const CHOICES: Key = "detail-editors";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Origin {
    Primary,
    Menu,
    Shortcut(Key),
}

impl Origin {
    fn focus(self) -> Key {
        match self {
            Self::Primary => PRIMARY,
            Self::Menu => MENU,
            Self::Shortcut(key) => key,
        }
    }
}

#[derive(Clone)]
pub(crate) enum Command {
    Found(Vec<Editor>),
    Open(u64, Origin),
    Select(u64),
    Cancel,
    Finished(u64, Destination, Result<&'static str, String>),
}

#[derive(Clone, Copy)]
pub(crate) enum Destination {
    Editor(Editor),
    SystemTerminal,
}

fn action(command: Command) -> Action {
    Action::Panel(Event::FolderEditor(command))
}

fn editor_mark(id: &str) -> &'static peel::SvgIcon {
    use std::sync::LazyLock;
    static FOLDER: LazyLock<peel::SvgIcon> = LazyLock::new(|| appearance::icon(icons::FOLDER, ""));
    static EDIT: LazyLock<peel::SvgIcon> =
        LazyLock::new(|| appearance::icon(icons::SQUARE_PEN, ""));
    static KIRO: peel::SvgIcon = peel::SvgIcon {
        bytes: include_bytes!("../../../bruhs-desktop/assets/icons/kiro.svg"),
        alt: "",
    };
    match id {
        "finder" => &FOLDER,
        "cursor" => crate::model_picker::provider_mark(AgentProvider::Cursor),
        "antigravity" => crate::model_picker::provider_mark(AgentProvider::Antigravity),
        "kiro" => &KIRO,
        _ => &EDIT,
    }
}

fn full_color(icon: &peel::SvgIcon) -> bool {
    [AgentProvider::Cursor, AgentProvider::Antigravity]
        .into_iter()
        .any(|provider| std::ptr::eq(icon, crate::model_picker::provider_mark(provider)))
}

pub(super) fn picker_cell(item: &Item, theme: peel::Theme, side: u16) -> View<()> {
    row([
        label("folder-editor-icon", "")
            .control_style(ControlStyle {
                text: theme.body,
                preserve_svg_color: item.detail_icon.is_some_and(full_color),
                svg: item.detail_icon.map(|icon| icon.bytes),
                svg_size: Some(side),
                ..Default::default()
            })
            .width(side)
            .height(side),
        label("folder-editor-title", item.label.as_ref()).control_style(ControlStyle {
            text: theme.body,
            ..Default::default()
        }),
    ])
    .padding_xy(10, 0)
    .gap(10)
    .center_items()
}

struct Picker {
    source: Origin,
    row_height: u16,
    rows: Rows,
}

#[derive(Default)]
pub(super) struct State {
    scanning: bool,
    requested: Option<Origin>,
    installed: Option<Vec<Editor>>,
    picker: Option<Picker>,
    pending: Option<(u64, Arc<()>)>,
    generation: u64,
}

impl Panel {
    pub(super) fn change_folder(&mut self, cx: &mut Context<Action>) {
        let folder = &mut self.folder;
        folder.generation += 1;
        folder.picker = None;
        folder.requested = None;
        if folder.pending.take().is_some() {
            cx.cancel(JOB);
        }
    }

    fn folder_target(&self, source: Origin) -> Option<Editor> {
        let installed = self.folder.installed.as_ref()?;
        let find = |id: &str| installed.iter().copied().find(|e| e.id == id);
        if !matches!(source, Origin::Shortcut(_)) {
            if let Some(editor) = self.folder_opener.as_deref().and_then(find) {
                return Some(editor);
            }
        }
        self.editor_id.as_deref().and_then(find)
    }

    pub(crate) fn folder_picker_open(&self) -> bool {
        self.folder.picker.is_some()
    }

    pub(crate) fn folder_dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        let picker = self.folder.picker.as_ref()?;
        let width = (bounds.width - 16.).clamp(0., 266.);
        let count = u16::try_from(picker.rows.items().len().min(8)).expect("bounded");
        let height = (bounds.height - 16.).clamp(0., f64::from(picker.row_height * count + 12));
        let (x, y) = if picker.source == Origin::Menu {
            (
                (bounds.width - width - 23.).max(0.),
                (bounds.height - height - 8.).clamp(8., 164.),
            )
        } else {
            ((bounds.width - width) / 2., (bounds.height - height) / 2.)
        };
        let mut list = list_box(CHOICES, "Open with…", picker.rows.clone(), |id| {
            action(Command::Select(id))
        })
        .wrap_navigation();
        if let Some(editor) = self.folder_target(picker.source) {
            if let Some(item) = picker
                .rows
                .items()
                .iter()
                .find(|row| row.label.as_ref() == editor.label)
            {
                list = list.initial_selection(item.id);
            }
        }
        Some(Dialog {
            bounds: Rect {
                x,
                y,
                width,
                height,
            },
            body: column([list])
                .padding(6)
                .background(appearance::theme().surface)
                .corner_radius(12),
            dismiss: action(Command::Cancel),
        })
    }
}

impl Sidebar {
    pub(crate) fn scan_folder_editors(&mut self, cx: &mut Context<Action>) {
        let p = &mut self.panel;
        if self.trust.host.is_none()
            || p.root.is_none()
            || p.folder.scanning
            || p.folder.installed.is_some()
        {
            return;
        }
        if let Some(service) = p.service.clone() {
            p.folder.scanning = true;
            cx.latest("folder-editors", move || {
                action(Command::Found(service.editors()))
            });
        }
    }

    pub(crate) fn system_terminal_generation(&self) -> Option<u64> {
        let p = &self.panel;
        let thread = &self.threads[&self.current];
        if !p.service.as_ref()?.supports_system_terminal()
            || p.folder.pending.is_some()
            || p.folder.requested.is_some()
            || p.folder.picker.is_some()
            || self
                .live
                .as_ref()
                .is_some_and(|live| live.missing_project(thread))
        {
            return None;
        }
        if thread.project.is_some() {
            self.trust.host.as_ref()?;
            self.file_checkout().ok()?;
        } else {
            let path = thread.reply.project_path();
            if !path.is_empty() && self.live.as_ref()?.general_home.as_deref() != Some(path) {
                return None;
            }
        }
        Some(p.folder.generation)
    }

    pub(crate) fn open_system_terminal(&mut self, restore: Key, cx: &mut Context<Action>) {
        self.launch_folder(
            Origin::Shortcut(restore),
            Destination::SystemTerminal,
            false,
            cx,
        );
    }

    pub(crate) fn folder_editor_generation(&self) -> Option<u64> {
        let p = &self.panel;
        let folder = &p.folder;
        (p.available()
            && self.trust.host.is_some()
            && p.root.is_some()
            && !p.checkout.is_empty()
            && folder.requested.is_none()
            && folder.pending.is_none()
            && folder.picker.is_none()
            && (folder.scanning
                || folder
                    .installed
                    .as_ref()
                    .is_some_and(|items| !items.is_empty()))
            && self.file_checkout().is_ok())
        .then_some(folder.generation)
    }

    pub(crate) fn folder_editor_shortcut(&self, focus: Option<Key>) -> Option<Action> {
        (self.panel.available() && !self.dock.page.away()).then(|| {
            action(Command::Open(
                self.panel.folder.generation,
                Origin::Shortcut(focus.unwrap_or("draft")),
            ))
        })
    }

    pub(crate) fn folder_editor_row(&self) -> Option<View<Action>> {
        let p = &self.panel;
        if !self.appearance.detail_rows.open_in || p.root.is_none() || p.checkout.is_empty() {
            return None;
        }
        let installed = p.folder.installed.as_ref()?;
        let remembered = p.folder_target(Origin::Primary);
        let selected = remembered.or_else(|| installed.first().copied())?;
        let title =
            remembered.map_or_else(|| "Open…".to_owned(), |e| format!("Open in {}", e.label));
        let icon = editor_mark(selected.id);
        let commands = |key| action(Command::Open(p.folder.generation, key));
        let palette = appearance::prose().palette;
        let hover = appearance::overlay(
            peel::Rgb::from_hex(palette.surface[2]),
            peel::Rgb::from_hex(palette.text[0]),
            10,
        );
        let primary = button(PRIMARY, title, commands(Origin::Primary))
            .height(30)
            .control_style(ControlStyle {
                text: peel::TextStyle {
                    foreground: Some(peel::Rgb::from_hex(palette.text[0])),
                    ..appearance::small_label()
                },
                leading: true,
                svg: Some(icon.bytes),
                preserve_svg_color: full_color(icon),
                svg_size: Some(16),
                svg_spacing: 6,
                text_padding: Some((8, 0)),
                radius: 8,
                ..Default::default()
            })
            .enabled(p.folder.pending.is_none())
            .corner_radius(8)
            .hover_background(hover);
        if installed.len() == 1 {
            return Some(primary);
        }
        let menu = button(MENU, "Open with…", commands(Origin::Menu))
            .icon(appearance::icon(icons::CHEVRON_DOWN, "").bytes)
            .enabled(p.folder.pending.is_none())
            .expanded(
                p.folder
                    .picker
                    .as_ref()
                    .is_some_and(|picker| picker.source == Origin::Menu),
            )
            .width(32)
            .height(30)
            .corner_radius(8)
            .hover_background(hover);
        Some(row([primary, menu]).gap(0).height(30))
    }

    fn request_folder_editor(&mut self, source: Origin, cx: &mut Context<Action>) {
        if self.panel.root.is_none() || self.panel.checkout.is_empty() {
            return self.chat_feedback("No project to open", cx);
        }
        if self.panel.folder.scanning {
            self.panel.folder.requested = Some(source);
            return;
        }
        if source != Origin::Menu {
            if let Some(target) = self.panel.folder_target(source) {
                return self.launch_folder(source, Destination::Editor(target), false, cx);
            }
        }
        let p = &mut self.panel;
        let Some(installed) = p.folder.installed.as_ref().filter(|list| !list.is_empty()) else {
            return self.chat_feedback("No supported editors found", cx);
        };
        let (row_height, icon) = if source == Origin::Menu {
            (32, 16)
        } else {
            (44, 26)
        };
        let rows = Rows::new(installed.iter().map(|e| {
            p.serial += 1;
            Item::new(p.serial, e.label).detail_icons(editor_mark(e.id), None)
        }))
        .expect("distinct editor choices")
        .with_cells(row_height - 2, move |item, theme| {
            picker_cell(item, theme, icon)
        });
        p.folder.picker = Some(Picker {
            source,
            row_height,
            rows,
        });
        cx.focus(CHOICES);
    }

    pub(super) fn folder_event(&mut self, command: Command, cx: &mut Context<Action>) {
        let p = &mut self.panel;
        match command {
            Command::Found(installed) => {
                p.folder.installed = Some(installed);
                p.folder.scanning = false;
                if let Some(source) = p.folder.requested.take() {
                    self.request_folder_editor(source, cx);
                }
            }
            Command::Open(generation, source)
                if p.folder.generation == generation
                    && (matches!(source, Origin::Shortcut(_)) || self.details.is_some())
                    && p.folder.pending.is_none()
                    && p.folder.picker.is_none() =>
            {
                self.request_folder_editor(source, cx);
            }
            Command::Select(id) => {
                let Some(picker) = &p.folder.picker else {
                    return;
                };
                let Some(index) = picker.rows.position(id) else {
                    return;
                };
                let Some(&target) = p.folder.installed.as_ref().and_then(|list| list.get(index))
                else {
                    return;
                };
                let source = picker.source;
                p.folder.picker = None;
                self.launch_folder(source, Destination::Editor(target), true, cx);
            }
            Command::Cancel => {
                if let Some(picker) = p.folder.picker.take() {
                    cx.focus(picker.source.focus());
                }
            }
            Command::Finished(serial, destination, result) => {
                if p.folder
                    .pending
                    .as_ref()
                    .is_none_or(|(id, _)| *id != serial)
                {
                    return;
                }
                p.folder.pending = None;
                let notice = match result {
                    Ok(name) => format!("Opened in {name}"),
                    Err(error) => match destination {
                        Destination::Editor(_) => format!("Open in editor failed: {error}"),
                        Destination::SystemTerminal => format!("Could not open Terminal: {error}"),
                    },
                };
                self.chat_feedback(&notice, cx);
            }
            _ => {}
        }
    }

    fn launch_folder(
        &mut self,
        source: Origin,
        destination: Destination,
        remember: bool,
        cx: &mut Context<Action>,
    ) {
        let Some(service) = self.panel.service.clone() else {
            return;
        };
        let checkout = match destination {
            Destination::SystemTerminal if self.threads[&self.current].project.is_none() => {
                Ok(None)
            }
            _ => self.file_checkout().map(Some),
        };
        let owner = Arc::new(());
        let pending = Arc::downgrade(&owner);
        let p = &mut self.panel;
        p.serial += 1;
        let serial = p.serial;
        if !cx.submit(JOB, move || {
            let result = checkout.and_then(|checkout| {
                let selected = || {
                    pending
                        .upgrade()
                        .ok_or("The checkout is no longer selected.")
                };
                selected()?;
                let root = checkout
                    .as_ref()
                    .map(super::file::Checkout::trusted_root)
                    .transpose()?;
                selected()?;
                match destination {
                    Destination::Editor(editor) => {
                        service.open_folder(root.ok_or("No project to open")?, editor.id)
                    }
                    Destination::SystemTerminal => {
                        service.open_system_terminal(root).map(|()| "Terminal")
                    }
                }
            });
            action(Command::Finished(serial, destination, result))
        }) {
            return self.chat_feedback("An editor is already opening.", cx);
        }
        p.folder.pending = Some((serial, owner));
        if let (true, Destination::Editor(editor)) = (remember, destination) {
            p.folder_opener = Some(editor.id.into());
            p.editor_id = Some(editor.id.into());
            self.schedule_checkpoint(cx, false);
        }
        if let Origin::Shortcut(key) = source {
            cx.focus(key);
        } else {
            if self.details_modal() {
                self.details = None;
            }
            cx.focus("details-toggle");
        }
    }
}
