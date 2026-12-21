use super::*;
use crate::appearance::{choices::Choices, Desktop};
use bruhs_models::theme::{self, Mode, Role, Tokens};
use bruhs_ui::tokens::ThemeFamily;
mod css;
mod import;
mod picker;
mod view;

const ADD: Key = "settings-add-theme";
const MANAGE: Key = "settings-theme-library";
const LIBRARY: Key = "theme-library";
const NAME: Key = "theme-editor-name";
const FILTER: Key = "theme-role-filter";
const CANCEL: Key = "theme-editor-cancel";
const ROLES: Key = "theme-roles";
const GUIDED: [Role; 2] = [Role::Canvas, Role::AccentFill];

#[derive(Clone)]
pub(crate) enum Event {
    New,
    Import(import::Edit),
    CopyPreset(ThemeFamily, Key),
    Library,
    Pick(u64),
    Edit,
    Duplicate,
    Remove,
    Confirm(u64),
    Back,
    Name(String),
    Mode(Mode),
    Color(Option<Role>, String),
    Advanced,
    CssToggle,
    CssEscape,
    Css(String),
    Filter(String),
    Role(u64),
    Swatch(Role, Key),
    Picker(picker::Change),
    Save(u64),
}

fn send(event: Event) -> Action {
    act(Change::Palette(event))
}

pub(super) fn actions() -> View<Action> {
    column([
        button(ADD, "Add theme", send(Event::New))
            .height(34)
            .control_style(ControlStyle {
                svg: Some(appearance::icon(icons::PLUS, "").bytes),
                svg_size: Some(16),
                text: appearance::theme().body,
                ..Default::default()
            }),
        button(MANAGE, "Manage themes", send(Event::Library)).height(32),
    ])
    .gap(6)
    .padding(4)
    .height(80)
}

pub(in crate::dock::settings) struct Editor {
    nonce: u64,
    origin: Key,
    page: Page,
    error: Option<String>,
}

enum Page {
    Library,
    Detail {
        file: theme::Theme,
        builtin: bool,
        confirm: bool,
    },
    Draft(Box<Draft>),
}

struct Draft {
    original: Option<theme::Theme>,
    file: theme::Theme,
    manual: Vec<Mode>,
    mode: Mode,
    preview: Desktop,
    advanced: bool,
    filter: String,
    role: Option<Role>,
    picker: Option<Box<picker::Picker>>,
    css_open: bool,
    import: Option<Box<import::Import>>,
}

fn nonce() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn available(role: Role) -> bool {
    role.slot().is_some()
        || matches!(
            role,
            Role::Ring
                | Role::SurfaceFloating
                | Role::Sidebar
                | Role::SidebarSelection
                | Role::SidebarLabel
                | Role::Field
                | Role::FieldPlaceholder
                | Role::Code
                | Role::Terminal
                | Role::TerminalCursor
                | Role::TerminalSelection
                | Role::TerminalScrollbar
                | Role::TerminalScrollbarHover
                | Role::TerminalText
                | Role::ChatBubble
        )
}

impl Draft {
    fn start(file: theme::Theme, manual: Vec<Mode>, editing: bool, current: Desktop) -> Page {
        let mode = current.palette_mode();
        let mode = if file.modes.contains_key(&mode) {
            mode
        } else {
            *file.modes.keys().next().expect("valid theme")
        };
        Page::Draft(Box::new(Self {
            original: editing.then(|| file.clone()),
            mode,
            preview: current.preview_file(mode, &file),
            file,
            advanced: manual.contains(&mode),
            manual,
            filter: String::new(),
            role: None,
            picker: None,
            css_open: false,
            import: None,
        }))
    }

    fn roles(&self) -> impl Iterator<Item = (u64, Role)> + '_ {
        let query = self.filter.trim().to_ascii_lowercase();
        Role::ALL
            .into_iter()
            .enumerate()
            .filter_map(move |(index, role)| {
                let name = format!(
                    "{} {} {} {}",
                    role.group().label(),
                    role.label(),
                    role.id(),
                    role.id().replace('-', " ")
                );
                (available(role) && name.to_ascii_lowercase().contains(&query))
                    .then_some((index as u64, role))
            })
    }

    fn color(&mut self, role: Role, value: &str) {
        let mode = self.mode;
        if self.advanced && !self.manual.contains(&mode) {
            self.manual.push(mode);
        }
        let colors = self.file.modes.entry(mode).or_default();
        if value.is_empty() {
            colors.remove(&role);
        } else {
            colors.insert(role, value.to_owned());
            if colors
                .values()
                .any(|token| bruhs_models::css_color::parse(token).is_err())
            {
                return;
            }
            let reference = (*ThemeFamily::Bruhs.palette(mode.into())).into();
            if self.manual.contains(&mode) {
                let derived = theme::derive(mode, colors, &reference);
                for (other, token) in colors.iter_mut() {
                    if *other != role {
                        if let Some(readable) = derived.get(other) {
                            token.clone_from(readable);
                        }
                    }
                }
            } else {
                let guided: Tokens = colors
                    .iter()
                    .filter(|(r, _)| GUIDED.contains(r))
                    .map(|(r, v)| (*r, v.clone()))
                    .collect();
                *colors = theme::derive(mode, &guided, &reference);
            }
        }
        self.preview = self.preview.preview_file(mode, &self.file);
    }

    fn update(&mut self, event: Event, cx: &mut Context<Action>) {
        match event {
            Event::Name(name) => self.file.name = name,
            Event::Mode(mode) => {
                self.mode = mode;
                self.preview = self.preview.preview_file(mode, &self.file);
            }
            Event::CssToggle => {
                self.css_open = !self.css_open;
                cx.focus(if self.css_open {
                    "theme-css"
                } else {
                    "theme-css-toggle"
                });
            }
            Event::Css(value) if self.css_open => {
                self.file.css = value;
                self.preview = self.preview.preview_file(self.mode, &self.file);
            }
            Event::Advanced => {
                self.advanced = !self.advanced;
                if self.advanced {
                    cx.focus(FILTER);
                }
            }
            Event::Filter(query) if self.advanced => {
                self.filter = query;
                self.role = None;
                if let Some((id, _)) = self.roles().next() {
                    cx.select(ROLES, id);
                }
            }
            Event::Role(id) if self.advanced => {
                let selected = self.roles().find(|(i, _)| *i == id);
                if let Some((_, role)) = selected {
                    self.role = Some(role);
                    cx.focus("theme-role-value");
                }
            }
            Event::Color(Some(role), value) if GUIDED.contains(&role) => {
                self.color(role, value.trim())
            }
            Event::Color(None, value) if self.advanced => {
                if let Some(role) = self.role {
                    self.color(role, value.trim());
                }
            }
            _ => {}
        }
    }
}

impl Sidebar {
    pub(crate) fn render_appearance(&self) -> Desktop {
        if matches!(self.dock.overlay, Overlay::Settings(_)) {
            if let Some(editor) = self.dock.settings.palette.as_ref() {
                if let Page::Draft(draft) = &editor.page {
                    return draft.preview;
                }
            }
        }
        self.appearance
    }

    pub(super) fn palette_event(&mut self, event: Event, cx: &mut Context<Action>) {
        if !cfg!(target_os = "macos") || !matches!(self.dock.overlay, Overlay::Settings(_)) {
            return;
        }
        let choices = &mut self.layout.themes;
        let settings = &mut self.dock.settings;
        let Some(editor) = settings.palette.as_mut() else {
            if !settings.appearance_active() {
                return;
            }
            let origin = match &event {
                Event::Library => MANAGE,
                Event::CopyPreset(_, key) => *key,
                _ => ADD,
            };
            let page = match event {
                Event::CopyPreset(family, _) => {
                    let mut file = Choices::preset_palette(family);
                    file.name.push_str(" copy");
                    file.id.clear();
                    cx.focus(NAME);
                    Draft::start(file, Vec::new(), false, self.appearance)
                }
                Event::New => {
                    let (file, manual) = choices.new_palette();
                    cx.focus(NAME);
                    Draft::start(file, manual, false, self.appearance)
                }
                Event::Library => {
                    cx.focus(LIBRARY);
                    Page::Library
                }
                _ => return,
            };
            settings.choosing_theme = None;
            settings.palette = Some(Box::new(Editor {
                nonce: nonce(),
                origin,
                page,
                error: None,
            }));
            return;
        };
        if let Page::Draft(draft) = &mut editor.page {
            if draft.import.is_some()
                || (draft.picker.is_none() && matches!(event, Event::Import(_)))
            {
                if draft.import_event(event, choices, cx) {
                    settings.palette = None;
                    cx.focus(MANAGE);
                    self.apply_theme(cx);
                }
                return;
            }
            if draft.picker.is_some() || matches!(event, Event::Swatch(..) | Event::Picker(_)) {
                draft.picker_event(event, self.panel.bounds.width, cx);
                return;
            }
        }
        if let Page::Draft(draft) = &editor.page {
            if draft.css_open && matches!(event, Event::CssEscape) {
                cx.focus("theme-css-toggle");
                return;
            }
        }
        editor.error = None;
        let result = match (&mut editor.page, event) {
            (Page::Detail { confirm: true, .. }, Event::Back) => {
                if let Page::Detail { confirm, .. } = &mut editor.page {
                    *confirm = false;
                }
                cx.focus("theme-remove");
                return;
            }
            (Page::Detail { .. }, Event::Back) => {
                editor.page = Page::Library;
                cx.focus(LIBRARY);
                return;
            }
            (_, Event::Back) => {
                cx.focus(editor.origin);
                settings.palette = None;
                return;
            }
            (Page::Library, Event::Pick(id)) => {
                let Ok(index) = usize::try_from(id) else {
                    return;
                };
                let (file, builtin) = if let Some(family) = ThemeFamily::ALL.get(index) {
                    (Choices::preset_palette(*family), true)
                } else if let Some(theme) = choices.installed().get(index - ThemeFamily::ALL.len())
                {
                    (theme.clone(), false)
                } else {
                    return;
                };
                editor.page = Page::Detail {
                    file,
                    builtin,
                    confirm: false,
                };
                cx.focus("theme-duplicate");
                return;
            }
            (
                Page::Detail {
                    file,
                    builtin,
                    confirm: false,
                },
                action @ (Event::Duplicate | Event::Edit),
            ) => {
                let editing = matches!(action, Event::Edit);
                if editing && (*builtin || file.managed) {
                    return;
                }
                let mut copy = file.clone();
                let manual = if *builtin || file.managed {
                    vec![]
                } else {
                    copy.modes.keys().copied().collect()
                };
                if !editing {
                    copy.name.push_str(" copy");
                    copy.id.clear();
                    copy.collection = None;
                    copy.managed = false;
                }
                editor.page = Draft::start(copy, manual, editing, self.appearance);
                editor.nonce = nonce();
                cx.focus(NAME);
                return;
            }
            (
                Page::Detail {
                    file,
                    builtin: false,
                    confirm,
                },
                Event::Remove,
            ) if !file.managed => {
                *confirm = true;
                editor.nonce = nonce();
                cx.focus(CANCEL);
                return;
            }
            (
                Page::Detail {
                    file,
                    builtin: false,
                    confirm: true,
                },
                Event::Confirm(id),
            ) if editor.nonce == id => choices.change_palette(Some(file), None),
            (Page::Draft(draft), Event::Save(id)) if editor.nonce == id => {
                choices.change_palette(draft.original.as_ref(), Some(&draft.file))
            }
            (Page::Draft(draft), event) => {
                draft.update(event, cx);
                return;
            }
            _ => return,
        };
        match result {
            Ok(()) => {
                settings.palette = None;
                cx.focus(MANAGE);
                self.apply_theme(cx);
            }
            Err(message) => editor.error = Some(message),
        }
    }
}
