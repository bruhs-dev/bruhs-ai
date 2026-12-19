use super::{routing::Route, Action, Context, Conversation, Live, Thread};
use crate::{appearance, model_picker, Sidebar};
use bruhs_models::{
    agent::{AgentProvider, PermissionMode},
    delivery::generation::{GenerationOptions, OptionKind},
    logic::commands::{classify_command, CommandKind},
    roles::{self as rules, ResolvedRole, RoleBook, RoleWrite},
};
use peel::{label, row, spacer, ControlStyle, Rgb, TextStyle, View};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

const NOTICE_TIMER: &str = "role-notice";
const NOTICE_VISIBLE: Duration = Duration::from_secs(8);
const CHIP_MAX_WIDTH: u16 = 128;
const CHIP_PADDING: u16 = 6;
const CHIP_HEIGHT: u16 = 20;
const CHIP_TEXT: u16 = 12;
const CHIP_LINE: u16 = 15;
const TITLE_GAP: u16 = 8;
const MONO_ADVANCE: (u32, u32) = (1240, 2000);
const TITLE_ROW: u16 = 24;

#[derive(Default)]
pub(crate) struct Settings {
    pub(crate) book: RoleBook,
    pub(crate) autocompact: Option<String>,
    pub(crate) effort: Option<String>,
    pub(crate) project_access: BTreeMap<String, PermissionMode>,
    pub(crate) overridden: BTreeSet<String>,
    notice: Option<Notice>,
    serial: u64,
}

struct Notice {
    key: u64,
    text: String,
    serial: u64,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(crate) struct ProjectDefaults {
    permissions: Option<String>,
}

impl Settings {
    pub(crate) fn read(
        book: Option<RoleBook>,
        autocompact: Option<&str>,
        effort: Option<&str>,
        defaults: Option<BTreeMap<String, ProjectDefaults>>,
    ) -> Self {
        let book = book.unwrap_or_default().sanitized();
        Self {
            overridden: book.by_project.keys().cloned().collect(),
            book,
            autocompact: bruhs_models::logic::compact::autocompact_flag(autocompact),
            effort: effort
                .and_then(bruhs_models::logic::run_place::claude_effort)
                .map(str::to_owned),
            project_access: defaults
                .unwrap_or_default()
                .into_iter()
                .filter_map(|(path, prefs)| {
                    Some((path, PermissionMode::parse_lossy(&prefs.permissions?)))
                })
                .collect(),
            notice: None,
            serial: 0,
        }
    }

    pub(crate) fn saved(&self) -> serde_json::Value {
        let roles: Vec<serde_json::Value> = self
            .book
            .roles
            .iter()
            .map(|role| {
                serde_json::json!({
                    "id": role.id,
                    "name": role.name,
                    "use_for": role.use_for,
                    "model": role.model,
                    "effort": role.effort,
                    "access": role.access,
                    "instructions": role.instructions,
                })
            })
            .collect();
        let by_project: serde_json::Map<String, serde_json::Value> = self
            .overridden
            .iter()
            .chain(self.book.by_project.keys())
            .map(|project| {
                let changes: Vec<serde_json::Value> = self
                    .book
                    .by_project
                    .get(project)
                    .into_iter()
                    .flatten()
                    .map(|change| {
                        serde_json::json!({
                            "role": change.role,
                            "model": change.model,
                            "effort": change.effort,
                            "access": change.access,
                            "instructions": change.instructions,
                        })
                    })
                    .collect();
                (project.clone(), serde_json::Value::Array(changes))
            })
            .collect();
        serde_json::json!({ "roles": roles, "by_project": by_project })
    }
}

#[derive(Default)]
pub(crate) struct Assigned {
    pub(crate) id: Option<String>,
    resolved: Option<ResolvedRole>,
    pub(crate) session_stamp: Option<String>,
    next_session_stamp: Option<Option<String>>,
}

impl Assigned {
    pub(crate) fn restored(id: Option<String>, stamp: Option<String>) -> Self {
        Self {
            id: id.filter(|id| !id.trim().is_empty()),
            session_stamp: stamp.filter(|stamp| !stamp.is_empty()),
            ..Self::default()
        }
    }

    pub(crate) fn resolve(&mut self, book: &RoleBook, project: &str) {
        self.resolved = self.id.as_deref().and_then(|id| book.resolve(id, project));
    }

    pub(super) fn session_started(&mut self) {
        if let Some(stamp) = self.next_session_stamp.take() {
            self.session_stamp = stamp;
        }
    }
}

#[derive(Clone)]
pub(crate) enum Event {
    Expire(u64),
}

pub(super) struct TurnRole {
    pub(super) instructions: Option<String>,
    pub(super) effort: Option<String>,
    pub(super) autocompact: Option<String>,
    pub(super) options: GenerationOptions,
    pub(super) kiro: bruhs_models::agent_extensions::KiroSelection,
}

pub(super) fn drafts_role_command(thread: &Thread) -> bool {
    let provider = AgentProvider::for_model(&thread.model.id);
    matches!(
        classify_command(thread.draft.trim(), provider),
        CommandKind::Role(_)
    )
}

pub(super) fn narrowed(mode: PermissionMode, state: &Conversation) -> PermissionMode {
    rules::narrow_access(
        mode,
        state.role.resolved.as_ref().and_then(|role| role.access),
    )
}

impl Conversation {
    pub(super) fn role_route(&mut self, model: &str, instructions: Option<&str>) -> Route {
        let mut route = self.route(model);
        let stamp = rules::instructions_stamp(instructions);
        let started_over = self.import_history || self.desktop_history;
        if !started_over && self.session.is_some() && self.role.session_stamp != stamp {
            route.fresh = true;
            route.session = None;
            route.carry = true;
        }
        self.role.next_session_stamp = route.session.is_none().then_some(stamp);
        route
    }
}

impl Live {
    pub(crate) fn resolved_role(&self, key: u64) -> Option<&ResolvedRole> {
        self.conversations.get(&key)?.role.resolved.as_ref()
    }

    pub(crate) fn resolved_role_name(&self, key: u64) -> Option<&str> {
        self.resolved_role(key).map(|role| role.name.as_str())
    }

    pub(crate) fn has_role(&self, key: u64) -> bool {
        self.conversations
            .get(&key)
            .is_some_and(|c| c.role.id.is_some())
    }

    pub(crate) fn turn_access(&self, thread: &Thread) -> PermissionMode {
        rules::narrow_access(
            self.access_for(thread).mode(),
            self.resolved_role(thread.key).and_then(|role| role.access),
        )
    }

    pub(super) fn turn_role(&self, thread: &Thread) -> TurnRole {
        let role = self.resolved_role(thread.key);
        let mut options = thread.model.options.clone();
        let role_effort = role.and_then(|role| role.effort.clone());
        let spec = thread
            .model
            .metadata
            .as_ref()
            .and_then(|model| model.options.iter().find(|o| o.kind == OptionKind::Effort));
        let kiro = self.kiro.turn(&thread.model);
        let effort = role_effort
            .clone()
            .or_else(|| options.configured(OptionKind::Effort).map(str::to_owned))
            .or_else(|| {
                self.roles
                    .effort
                    .clone()
                    .filter(|value| spec.is_some_and(|spec| spec.accepts(value)))
            })
            .filter(|value| value != "default");
        let effort = match &kiro {
            Some(kiro) => kiro.effort.clone(),
            None => effort,
        };
        if role_effort.is_some() {
            options.clear(OptionKind::Effort);
        }
        TurnRole {
            instructions: role
                .map(|role| role.instructions.clone())
                .filter(|text| !text.trim().is_empty()),
            effort,
            autocompact: self
                .roles
                .autocompact
                .clone()
                .filter(|_| AgentProvider::for_model(&thread.model.id) == AgentProvider::Claude),
            options,
            kiro: kiro.unwrap_or_default(),
        }
    }

    pub(crate) fn role_notice(&self, key: u64) -> Option<&str> {
        self.roles
            .notice
            .as_ref()
            .filter(|notice| notice.key == key)
            .map(|notice| notice.text.as_str())
    }

    fn show_role_notice(&mut self, key: u64, text: String, cx: &mut Context<Action>) {
        self.roles.serial += 1;
        let serial = self.roles.serial;
        cx.announce(&text);
        self.roles.notice = Some(Notice { key, text, serial });
        cx.after(
            NOTICE_TIMER,
            NOTICE_VISIBLE,
            Action::Role(Event::Expire(serial)),
        );
    }
}

impl Sidebar {
    pub(crate) fn resolve_roles(&mut self) {
        let Some(live) = self.live.as_mut() else {
            return;
        };
        let Live {
            conversations,
            roles,
            ..
        } = live;
        for thread in self.threads.values().chain(self.archive.threads.values()) {
            let Some(state) = conversations.get_mut(&thread.key) else {
                continue;
            };
            let project = thread
                .project
                .map_or("", |index| self.projects[index].name.as_str());
            state.role.resolve(&roles.book, project);
        }
    }

    pub(crate) fn assign_role(&mut self, key: u64, role: Option<ResolvedRole>) {
        let Some(live) = self.live.as_mut() else {
            return;
        };
        let state = live.conversations.entry(key).or_default();
        state.role.id = role.as_ref().map(|role| role.id.clone());
        state.role.resolved = role;
    }

    pub(crate) fn project_default_access(
        &self,
        project: Option<usize>,
    ) -> Option<model_picker::Access> {
        let path = &self.projects.get(project?)?.path;
        let mode = self.live.as_ref()?.roles.project_access.get(path)?;
        Some(model_picker::Access::from_mode(*mode))
    }

    pub(crate) fn role_event(&mut self, event: Event) {
        let Event::Expire(serial) = event;
        if let Some(live) = self.live.as_mut() {
            if live
                .roles
                .notice
                .as_ref()
                .is_some_and(|n| n.serial == serial)
            {
                live.roles.notice = None;
            }
        }
    }

    pub(super) fn submit_role(&mut self, cx: &mut Context<Action>) -> bool {
        if self.live.is_none() {
            return false;
        }
        let thread = &self.threads[&self.current];
        let provider = AgentProvider::for_model(&thread.model.id);
        let CommandKind::Role(argument) = classify_command(thread.draft.trim(), provider) else {
            return false;
        };
        if self
            .live
            .as_ref()
            .is_some_and(|live| live.command_notice(thread).is_some())
        {
            return true;
        }
        self.threads
            .get_mut(&self.current)
            .expect("active thread")
            .draft
            .clear();
        self.apply_role(&argument, cx);
        true
    }

    pub(crate) fn apply_role(&mut self, argument: &str, cx: &mut Context<Action>) {
        let thread = &self.threads[&self.current];
        let project = self.project_name(thread).to_owned();
        let Some(live) = self.live.as_mut() else {
            return;
        };
        let thread = self.threads.get_mut(&self.current).expect("active thread");
        let state = live.conversations.entry(thread.key).or_default();
        let command = rules::role_command(
            &live.roles.book,
            &project,
            state.role.id.as_deref(),
            argument,
        );
        let changed = match command.write {
            RoleWrite::Keep => false,
            RoleWrite::Set(role) => {
                if let Some(model) = role.model.as_ref().filter(|m| **m != thread.model.id) {
                    thread.model = model_picker::Selection::new(model.clone());
                    live.kiro.forget();
                    cx.emit(super::account_model_changed());
                }
                state.role.id = Some(role.id.clone());
                state.role.resolved = Some(role);
                true
            }
            RoleWrite::Remove => {
                state.role.id = None;
                state.role.resolved = None;
                true
            }
        };
        let key = thread.key;
        live.show_role_notice(key, command.notice, cx);
        if changed {
            self.refresh();
            self.schedule_checkpoint(cx, false);
        }
    }

    pub(crate) fn with_role_chip(
        &self,
        thread: &Thread,
        title: View<Action>,
        pen: View<Action>,
    ) -> View<Action> {
        let title = title.width(title_width(&thread.title));
        let Some(name) = self
            .live
            .as_ref()
            .and_then(|live| live.resolved_role_name(thread.key))
        else {
            return row([title, pen, spacer()])
                .gap(TITLE_GAP)
                .center_items()
                .height(TITLE_ROW);
        };
        let palette = appearance::prose().palette;
        let text = TextStyle {
            size: CHIP_TEXT,
            foreground: Some(Rgb::from_hex(palette.text[2])),
            ..appearance::theme().body
        };
        let fill = appearance::overlay(
            appearance::theme().window,
            Rgb::from_hex(palette.surface[2]),
            60,
        );
        let width = chip_width(name);
        let chip = row([label("role-chip", name)
            .width(width)
            .height(CHIP_LINE)
            .control_style(ControlStyle {
                text,
                centered: true,
                accessibility_label: Some(format!("Role: {name}. /role changes it.")),
                ..ControlStyle::default()
            })])
        .width(width)
        .no_shrink()
        .height(CHIP_HEIGHT)
        .center_items()
        .background(fill)
        .corner_radius(4);
        row([title, chip, pen, spacer()])
            .gap(TITLE_GAP)
            .center_items()
            .height(TITLE_ROW)
    }
}

fn advance(chars: usize, size: u16) -> u16 {
    let chars = u32::try_from(chars).unwrap_or(u32::MAX);
    let em = chars.saturating_mul(u32::from(size));
    let width = em.saturating_mul(MONO_ADVANCE.0).div_ceil(MONO_ADVANCE.1) + 1;
    u16::try_from(width).unwrap_or(u16::MAX)
}

fn chip_width(name: &str) -> u16 {
    advance(name.chars().count(), CHIP_TEXT)
        .saturating_add(2 * CHIP_PADDING)
        .min(CHIP_MAX_WIDTH)
}

fn title_width(title: &str) -> u16 {
    advance(title.chars().count(), appearance::theme().body.size).saturating_add(2)
}
