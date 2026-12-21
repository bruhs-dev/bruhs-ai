use super::{Action, Context, Event, Sidebar};
use crate::terminal;
use bruhs_models::logic::{
    keybindings::{chord_claimed, parse_chord, Chord},
    project_action::ProjectAction,
};
use peel::{Item, Rows, Shortcut};
use std::{collections::BTreeMap, sync::Arc};

mod hooks;
mod view;

const JOB: &str = "project-script";
const MAC: bool = cfg!(target_os = "macos");
pub(crate) type Book = BTreeMap<String, Vec<ProjectAction>>;
type Preferences = BTreeMap<String, String>;

#[derive(Clone, Copy)]
pub(crate) enum Field {
    Name,
    Command,
    Shortcut,
    Preview,
}

#[derive(Clone)]
pub(crate) enum Command {
    Add(u64),
    Menu(u64),
    Run(u64, String),
    Pick(u64),
    Edit(u64),
    New,
    Text(Field, String),
    AutoPreview,
    Create,
    Setup,
    Settle,
    Stop,
    HookVerified(u64, Result<String, String>),
    IdleDeadline,
    Save,
    Delete,
    Back,
    Close,
    Verified(u64, Result<String, String>),
}

fn action(c: Command) -> Action {
    Action::Panel(Event::Script(c))
}

struct Form {
    value: ProjectAction,
    error: Option<&'static str>,
    deleting: bool,
    existing: bool,
}

enum Popup {
    Menu(Rows, Vec<String>),
    Manage(Rows),
    Edit(Form),
}

struct Request {
    token: u64,
    scope: String,
    script: ProjectAction,
    remember: bool,
}

#[derive(Default)]
pub(crate) struct State {
    pub(crate) book: Option<Arc<Book>>,
    pub(crate) preferred: Option<Arc<Preferences>>,
    pub(crate) invalid: bool,
    pub(crate) suppress_preview: bool,
    generation: u64,
    popup: Option<Popup>,
    pending: Option<Request>,
    hooks: hooks::Hooks,
    bindings: BTreeMap<String, Vec<(Chord, String)>>,
}

fn chord(raw: &str) -> Option<Chord> {
    parse_chord(raw, MAC).filter(|c| {
        c.command
            || c.ctrl
            || c.alt
            || c.key
                .strip_prefix('f')
                .and_then(|s| s.parse::<u8>().ok())
                .is_some_and(|n| (1..=24).contains(&n))
    })
}

fn valid_url(raw: &str) -> bool {
    super::valid_preview_url(raw)
        && url::Url::parse(raw)
            .is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.host().is_some())
}

fn single_line(raw: &str) -> bool {
    !raw.trim().is_empty() && !raw.chars().any(char::is_control)
}

impl State {
    pub(crate) fn restore(&mut self, book: Option<Arc<Book>>, preferred: Option<Arc<Preferences>>) {
        self.book = book;
        self.preferred = preferred;
        self.rebind();
    }

    fn rebind(&mut self) {
        self.bindings.clear();
        self.hooks.configure(self.book.as_deref());
        for (scope, scripts) in self.book.iter().flat_map(|b| b.iter()) {
            for script in scripts {
                if let Some(c) = script.shortcut.as_deref().and_then(chord) {
                    self.bindings
                        .entry(scope.clone())
                        .or_default()
                        .push((c, script.id.clone()));
                }
            }
        }
    }

    pub(crate) fn open(&self) -> bool {
        self.popup.is_some()
    }

    pub(super) fn change_checkout(&mut self, cx: &mut Context<Action>) {
        if self.pending.take().is_some() {
            cx.cancel(JOB);
        }
        self.popup = None;
        self.generation += 1;
    }

    fn local(&self, scope: &str) -> &[ProjectAction] {
        self.book
            .as_ref()
            .and_then(|b| b.get(scope))
            .map_or(&[], Vec::as_slice)
    }

    fn visible(&self, scope: &str) -> impl Iterator<Item = &ProjectAction> {
        self.local("").iter().chain(self.local(scope))
    }

    fn primary(&self, scope: &str) -> Option<&ProjectAction> {
        self.preferred
            .as_ref()
            .and_then(|p| p.get(scope))
            .and_then(|id| self.visible(scope).find(|a| &a.id == id))
            .or_else(|| self.local(scope).first())
            .or_else(|| self.local("").first())
    }
}

impl Sidebar {
    fn script_scope(&self) -> Option<&str> {
        let scope = self.threads[&self.current].reply.settings_path();
        (!scope.is_empty()
            && self.panel.root.is_some()
            && self.panel.available()
            && self.terminal.available()
            && self.trust.host.is_some()
            && self.live.as_ref().is_some_and(|l| !l.read_only_store())
            && !self.panel.scripts.invalid)
            .then_some(scope)
    }

    pub(crate) fn script_shortcut(&self, shortcut: Shortcut) -> Option<Action> {
        let state = &self.panel.scripts;
        if state.bindings.is_empty() || state.pending.is_some() || state.open() {
            return None;
        }
        let scope = self.script_scope()?;
        let mut scratch = [0; 4];
        let key = shortcut.key.name(&mut scratch)?;
        let (_, id) = ["", scope]
            .into_iter()
            .filter_map(|k| state.bindings.get(k))
            .flatten()
            .find(|(c, _)| {
                c.key == key
                    && c.command == (shortcut.primary && MAC)
                    && c.ctrl == (shortcut.primary && !MAC)
                    && c.alt == shortcut.alt
                    && c.shift == shortcut.shift
                    && !chord_claimed(self.keybindings.rules(), c, MAC)
            })?;
        Some(action(Command::Run(state.generation, id.clone())))
    }

    fn script_list(&mut self, scope: &str, menu: bool, cx: &mut Context<Action>) {
        let p = &mut self.panel;
        let s = &mut p.scripts;
        let mut ids = Vec::new();
        let primary = s.primary(scope);
        let mut items = Vec::new();
        if menu {
            use std::sync::LazyLock;
            static PLAY: LazyLock<peel::SvgIcon> =
                LazyLock::new(|| crate::appearance::icon(crate::icons::IconName::Play.path(), ""));
            static MANAGE: LazyLock<peel::SvgIcon> =
                LazyLock::new(|| crate::appearance::icon(crate::icons::WRENCH, ""));
            for a in s
                .visible(scope)
                .filter(|a| primary.is_none_or(|first| a.id != first.id))
            {
                p.serial += 1;
                ids.push(a.id.clone());
                items
                    .push(Item::new(p.serial, format!("Run {}", a.name)).detail_icons(&PLAY, None));
            }
            p.serial += 1;
            items.push(Item::new(p.serial, "Manage project scripts").detail_icons(&MANAGE, None));
        } else {
            if !self.layout.inline {
                self.details = None;
            }
            for a in s.local(scope) {
                p.serial += 1;
                items.push(Item::new(p.serial, format!("Edit {}", a.name)));
            }
        }
        let rows = Rows::new(items).expect("unique project script choices");
        if menu {
            let rows = rows.with_cells(30, |item, theme| {
                super::folder::picker_cell(item, theme, 14)
            });
            s.popup = Some(Popup::Menu(rows, ids));
            cx.focus("detail-script-options");
        } else {
            cx.focus(if rows.items().is_empty() {
                "script-new"
            } else {
                "script-list"
            });
            s.popup = Some(Popup::Manage(rows));
        }
    }

    fn edit_script(&mut self, value: Option<ProjectAction>, cx: &mut Context<Action>) {
        if !self.layout.inline {
            self.details = None;
        }
        let existing = value.is_some();
        let value = value.unwrap_or_else(|| ProjectAction {
            id: bruhs_models::Uuid::new_v4().to_string(),
            name: String::new(),
            command: String::new(),
            shortcut: None,
            preview_url: None,
            auto_open_preview: false,
            lifecycle: Default::default(),
        });
        self.panel.scripts.popup = Some(Popup::Edit(Form {
            value,
            existing,
            error: None,
            deleting: false,
        }));
        cx.focus("script-name");
    }

    fn validate_script(&self, scope: &str, value: &ProjectAction) -> Result<(), &'static str> {
        if !single_line(&value.name) || !single_line(&value.command) {
            return Err("Enter a name and a single-line shell command.");
        }
        if let Some(raw) = &value.shortcut {
            let c = chord(raw).ok_or("Use a function key or include Command, Control or Alt.")?;
            if chord_claimed(self.keybindings.rules(), &c, MAC)
                || self.panel.scripts.visible(scope).any(|a| {
                    a.id != value.id && a.shortcut.as_deref().and_then(chord).as_ref() == Some(&c)
                })
            {
                return Err("That shortcut is already assigned here.");
            }
        }
        if value
            .preview_url
            .as_deref()
            .is_some_and(|url| !valid_url(url))
        {
            return Err("Enter a full HTTP or HTTPS preview URL.");
        }
        Ok(())
    }

    fn update_script(&mut self, scope: &str, remove: bool, cx: &mut Context<Action>) {
        let Some(Popup::Edit(form)) = &mut self.panel.scripts.popup else {
            return;
        };
        if remove {
            if !form.existing {
                return;
            }
            if !form.deleting {
                form.deleting = true;
                form.error = Some("Delete this script from the project?");
                return;
            }
        }
        let mut item = form.value.clone();
        item.name = item.name.trim().into();
        item.command = item.command.trim().into();
        let trim = |s: String| (!s.trim().is_empty()).then(|| s.trim().to_owned());
        item.shortcut = item.shortcut.and_then(trim);
        item.preview_url = item.preview_url.and_then(trim);
        item.auto_open_preview &= item.preview_url.is_some();
        if !remove {
            if let Err(error) = self.validate_script(scope, &item) {
                if let Some(Popup::Edit(form)) = &mut self.panel.scripts.popup {
                    form.error = Some(error);
                }
                return;
            }
        }
        let s = &mut self.panel.scripts;
        let entries = Arc::make_mut(s.book.get_or_insert_with(Default::default))
            .entry(scope.into())
            .or_default();
        if remove {
            entries.retain(|a| a.id != item.id);
            if let Some(pref) = &mut s.preferred {
                if pref.get(scope) == Some(&item.id) {
                    Arc::make_mut(pref).remove(scope);
                }
            }
        } else if let Some(old) = entries.iter_mut().find(|a| a.id == item.id) {
            *old = item;
        } else {
            entries.push(item);
        }
        s.rebind();
        s.generation += 1;
        self.script_list(scope, false, cx);
        self.schedule_checkpoint(cx, false);
    }

    fn launch_script(
        &mut self,
        scope: String,
        id: String,
        remember: bool,
        cx: &mut Context<Action>,
    ) {
        let checkout = self.file_checkout();
        let p = &mut self.panel;
        let s = &mut p.scripts;
        let Some(script) = s.visible(&scope).find(|a| a.id == id).cloned() else {
            return;
        };
        if s.pending.is_some() {
            return;
        }
        s.popup = None;
        if !self.layout.inline {
            self.details = None;
        }
        if !single_line(&script.command) || !single_line(&script.name) {
            return self.chat_feedback("Check the project script name and command.", cx);
        }
        p.serial += 1;
        let token = p.serial;
        s.pending = Some(Request {
            token,
            scope,
            script,
            remember,
        });
        if !cx.submit(JOB, move || {
            action(Command::Verified(
                token,
                checkout.and_then(|c| c.trusted_root().map(str::to_owned)),
            ))
        }) {
            s.pending = None;
            self.chat_feedback("A project script is already opening.", cx);
        }
    }

    fn finish_script(
        &mut self,
        token: u64,
        result: Result<String, String>,
        cx: &mut Context<Action>,
    ) {
        let s = &mut self.panel.scripts;
        if s.pending.as_ref().is_none_or(|r| r.token != token) {
            return;
        }
        let Some(Request {
            scope,
            script,
            remember,
            ..
        }) = s.pending.take()
        else {
            return;
        };
        if self.script_scope() != Some(&scope)
            || self.file_checkout().is_err()
            || !self.panel.scripts.visible(&scope).any(|a| a == &script)
        {
            return;
        }
        let cwd = match result {
            Ok(path) if path == self.panel.checkout => path,
            Ok(_) => return,
            Err(error) => return self.chat_feedback(&error, cx),
        };
        if remember {
            let prefs = self
                .panel
                .scripts
                .preferred
                .get_or_insert_with(Default::default);
            Arc::make_mut(prefs).insert(scope.clone(), script.id);
            self.schedule_checkpoint(cx, false);
        }
        self.terminal_event(
            terminal::Event::Script(
                terminal::Location {
                    cwd: Some(cwd),
                    project: std::path::Path::new(&scope)
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned()),
                    title: Some(script.name),
                    script: Some(script.command),
                    ..Default::default()
                },
                script
                    .lifecycle
                    .stop_on_settle
                    .then_some(self.threads[&self.current].key),
            ),
            cx,
        );
        if script.auto_open_preview && !self.panel.scripts.suppress_preview {
            if let Some(url) = script.preview_url.filter(|url| valid_url(url)) {
                #[cfg(target_os = "macos")]
                {
                    self.panel.preview.navigate(Some(url), cx);
                    self.show_tool(super::Tool::Preview, cx);
                }
                #[cfg(not(target_os = "macos"))]
                if let Some(service) = self.panel.service.clone() {
                    self.open_external_link(
                        self.threads[&self.current].key,
                        url.into(),
                        service,
                        cx,
                    );
                }
            }
        }
    }

    pub(super) fn script_event(&mut self, command: Command, cx: &mut Context<Action>) {
        match command {
            Command::HookVerified(token, result) => return self.finish_hook(token, result, cx),
            Command::IdleDeadline => return self.script_deadline(cx),
            _ => {}
        }
        if let Command::Verified(token, result) = command {
            return self.finish_script(token, result, cx);
        }
        let Some(scope) = self.script_scope().map(str::to_owned) else {
            return;
        };
        let state = &mut self.panel.scripts;
        if state.pending.is_some() {
            return;
        }
        match (&mut state.popup, command) {
            (None, Command::Add(g)) if g == state.generation => self.edit_script(None, cx),
            (None, Command::Menu(g)) if g == state.generation => self.script_list(&scope, true, cx),
            (None, Command::Run(g, id)) if g == state.generation => {
                self.launch_script(scope, id, false, cx)
            }
            (Some(Popup::Menu(rows, ids)), Command::Pick(id)) => {
                let Some(i) = rows.items().iter().position(|r| r.id == id) else {
                    return;
                };
                if let Some(id) = ids.get(i).cloned() {
                    self.launch_script(scope, id, true, cx);
                } else {
                    self.script_list(&scope, false, cx);
                }
            }
            (Some(Popup::Manage(rows)), Command::Edit(id)) => {
                let Some(i) = rows.items().iter().position(|r| r.id == id) else {
                    return;
                };
                let Some(item) = state.local(&scope).get(i).cloned() else {
                    return;
                };
                self.edit_script(Some(item), cx);
            }
            (Some(Popup::Manage(_)), Command::New) => self.edit_script(None, cx),
            (Some(Popup::Edit(form)), Command::Text(field, value)) => {
                form.error = None;
                form.deleting = false;
                match field {
                    Field::Name => form.value.name = value,
                    Field::Command => form.value.command = value,
                    Field::Shortcut => form.value.shortcut = Some(value),
                    Field::Preview => form.value.preview_url = Some(value),
                }
            }
            (Some(Popup::Edit(form)), Command::AutoPreview) => {
                form.value.auto_open_preview = !form.value.auto_open_preview;
                form.deleting = false;
                form.error = None;
            }
            (
                Some(Popup::Edit(form)),
                cmd @ (Command::Create | Command::Setup | Command::Settle | Command::Stop),
            ) => {
                let life = &mut form.value.lifecycle;
                match cmd {
                    Command::Create => {
                        life.run_on_worktree_create = !life.run_on_worktree_create;
                        life.wait_for_setup &= life.run_on_worktree_create;
                    }
                    Command::Setup if life.run_on_worktree_create => {
                        life.wait_for_setup = !life.wait_for_setup
                    }
                    Command::Settle => life.run_on_settle = !life.run_on_settle,
                    Command::Stop => life.stop_on_settle = !life.stop_on_settle,
                    _ => return,
                }
                form.error = None;
                form.deleting = false;
            }
            (Some(Popup::Edit(_)), Command::Save) => self.update_script(&scope, false, cx),
            (Some(Popup::Edit(_)), Command::Delete) => self.update_script(&scope, true, cx),
            (Some(Popup::Edit(_)), Command::Back) => self.script_list(&scope, false, cx),
            (Some(_), Command::Close) => {
                let menu = matches!(state.popup, Some(Popup::Menu(..)));
                state.popup = None;
                cx.focus(if menu {
                    "detail-script-picker"
                } else {
                    "details-toggle"
                });
            }
            _ => {}
        }
    }
}
