mod protocol;

use super::{History, Sidebar, StoredMessage};
use crate::{
    chat::{ExportWidget, WidgetSource},
    Action,
};
use bruhs_models::logic::rich_response::{
    widget_state_key, WidgetAction, WidgetEvent, WidgetState,
};
use bruhs_models::num::ToIntSaturating;
use peel::{Context, DocumentMedia, TextAction, TextBuffer, TextStyle};
use std::sync::{Arc, Weak};

const LOAD: &str = "chat-widget-load";
const EXPORT: &str = "chat-widget-html";
const SAVE: &str = "chat-widget-save";

/// Resolve a reply's source and saved values outside the UI thread.
pub trait WidgetHost: Send + Sync {
    fn load(&self, widget: &ExportWidget) -> Result<(String, WidgetState), String>;
    fn save(&self, key: &str, state: &WidgetState) -> Result<(), String>;
}

impl crate::chat::DesktopServices {
    /// Enable sandboxed, user-opened response widgets in a desktop chat.
    #[must_use]
    pub fn with_widgets(mut self, host: impl WidgetHost + 'static) -> Self {
        self.widgets = Some(Arc::new(host));
        self
    }
}

#[derive(Default)]
pub(crate) struct Widgets {
    pub(crate) host: Option<Arc<dyn WidgetHost>>,
    visible: Option<String>,
    generation: u64,
    writing: bool,
    pending: Option<Write>,
}

struct Write {
    id: u64,
    key: String,
    state: WidgetState,
}

#[derive(Default)]
pub(super) struct Slot {
    enabled: bool,
    open: Option<Open>,
}

#[derive(Clone)]
pub(crate) enum Command {
    Open(Arc<Target>),
    Close(u64),
    Expand(u64, Presentation),
    Reload(u64),
    ReloadNow(u64),
    Reset(u64),
    Source(u64),
    Export(u64),
    Destination(u64, Result<Vec<std::path::PathBuf>, String>),
    Exported(u64, Result<(), String>),
    Loaded(u64, Result<Arc<Loaded>, String>),
    Packet(u64, String),
    Saved(u64, Result<(), String>),
    Review(u64, Arc<WidgetAction>, bool),
}

pub(crate) struct Loaded {
    key: String,
    html: Arc<str>,
    document: Arc<[u8]>,
    state: WidgetState,
}

pub(crate) struct Target {
    message: usize,
    block: usize,
    owner: Weak<StoredMessage>,
    title: String,
    source: WidgetSource,
}

impl Target {
    fn current(&self, history: &History) -> bool {
        history
            .messages
            .get(self.message)
            .is_some_and(|m| !m.streaming && self.owner.ptr_eq(&Arc::downgrade(&m.data)))
    }

    fn matches(&self, message: usize, block: usize, source: &WidgetSource) -> bool {
        self.message == message
            && self.block == block
            && match (&self.source, source) {
                (WidgetSource::Html(_), WidgetSource::Html(_)) => true,
                (WidgetSource::Artifact(a), WidgetSource::Artifact(b)) => a == b,
                _ => false,
            }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Presentation {
    Inline,
    Expanded,
    FullScreen,
}

struct Open {
    target: Arc<Target>,
    id: u64,
    nonce: String,
    page: Option<Page>,
    error: Option<String>,
    proposal: Option<Arc<WidgetAction>>,
    waiting: bool,
    presentation: Presentation,
}

struct Page {
    key: String,
    html: Arc<str>,
    document: Arc<[u8]>,
    source: bool,
    height: u16,
    state: WidgetState,
    ready: bool,
    reload_pending: bool,
}

impl History {
    pub(super) fn widget_controls(
        &self,
        buffer: &mut TextBuffer,
        actions: &mut Vec<TextAction<Action>>,
        at: (usize, usize),
        title: &str,
        source: WidgetSource,
        note: TextStyle,
    ) -> bool {
        if !self.widget.enabled {
            return false;
        }
        let open = self
            .widget
            .open
            .as_ref()
            .filter(|o| o.target.matches(at.0, at.1, &source) && o.target.current(self));
        let Some(open) = open else {
            let target = Arc::new(Target {
                message: at.0,
                block: at.1,
                title: title.to_owned(),
                owner: Arc::downgrade(&self.messages[at.0].data),
                source,
            });
            link(
                buffer,
                actions,
                note,
                title,
                "Open widget",
                Command::Open(target),
            );
            return false;
        };
        open.append(buffer, actions, note, None)
    }
}

fn link(
    buffer: &mut TextBuffer,
    actions: &mut Vec<TextAction<Action>>,
    note: TextStyle,
    title: &str,
    label: &str,
    command: Command,
) {
    buffer.push_styled("  ", note);
    let start = buffer.snapshot().utf16_len();
    buffer.push_styled(
        label,
        TextStyle {
            underline: true,
            ..note
        },
    );
    actions.push(TextAction::new(
        start..buffer.snapshot().utf16_len(),
        format!("{label} · {title}"),
        Action::Widget(command),
    ));
}

impl Open {
    fn append(
        &self,
        buffer: &mut TextBuffer,
        actions: &mut Vec<TextAction<Action>>,
        note: TextStyle,
        expanded_height: Option<u16>,
    ) -> bool {
        let open = self;
        let title = &open.target.title;
        let mut link = |buffer: &mut TextBuffer, label: &str, command: Command| {
            link(buffer, actions, note, title, label, command)
        };
        if let Some(error) = &open.error {
            buffer.push_styled("\n", note);
            buffer.push_styled(error, note);
        }
        let Some(page) = &open.page else {
            link(buffer, "Close widget", Command::Close(open.id));
            if open.error.is_none() {
                buffer.push_styled("  Loading…", note);
            }
            return false;
        };
        if let Some(proposal) = &open.proposal {
            buffer.push_styled("\nSuggested draft\n", note);
            buffer.push_styled(&proposal.message, note);
            buffer.push_styled("\n", note);
            link(
                buffer,
                "Add to draft",
                Command::Review(open.id, proposal.clone(), true),
            );
            link(
                buffer,
                "Dismiss",
                Command::Review(open.id, proposal.clone(), false),
            );
        }
        if expanded_height.is_none() {
            link(
                buffer,
                "Expand",
                Command::Expand(open.id, Presentation::Expanded),
            );
        }
        if open.presentation != Presentation::FullScreen {
            link(
                buffer,
                "Fullscreen",
                Command::Expand(open.id, Presentation::FullScreen),
            );
        }
        if page.reload_pending {
            link(buffer, "Reload now", Command::ReloadNow(open.id));
            buffer.push_styled(
                "  Waiting for widget state. Reload now uses the latest captured values.\n",
                note,
            );
        } else {
            link(buffer, "Reload", Command::Reload(open.id));
        }
        link(buffer, "Reset saved values", Command::Reset(open.id));
        link(buffer, "Save HTML", Command::Export(open.id));
        link(
            buffer,
            if page.source {
                "Hide source"
            } else {
                "Show source"
            },
            Command::Source(open.id),
        );
        buffer.push_styled("  ", note);
        let start = buffer.snapshot().utf16_len();
        buffer.push_widget(
            "Close widget",
            TextStyle {
                underline: true,
                ..note
            },
            DocumentMedia {
                bytes: page.document.clone(),
                resources: None,
                height: expanded_height.unwrap_or(page.height),
                gap: 8,
                mime: "text/html",
            },
            "reply",
            open.id,
            title,
        );
        actions.push(TextAction::new(
            start..buffer.snapshot().utf16_len(),
            format!("Close widget · {title}"),
            Action::Widget(Command::Close(open.id)),
        ));
        if page.reload_pending {
            buffer.request_widget_state("reply", open.id);
        }
        if page.source {
            buffer.push_styled("\n", note);
            crate::appearance::prose().append_code_block(buffer, Some("html"), &page.html);
        }
        true
    }
}

impl Loaded {
    fn prepare(
        html: Arc<str>,
        key: String,
        state: WidgetState,
        nonce: &str,
    ) -> Result<Arc<Self>, String> {
        let shell = protocol::document(&html, &state, nonce)?;
        Ok(Arc::new(Self {
            key,
            html,
            document: shell.into_bytes().into(),
            state,
        }))
    }
}

impl Widgets {
    fn restart(
        &mut self,
        open: &mut Open,
        reset: bool,
        appearance: crate::appearance::Desktop,
        cx: &mut Context<Action>,
    ) {
        let Some(page) = open.page.take() else { return };
        self.generation = self.generation.wrapping_add(1);
        open.id = self.generation;
        open.nonce = bruhs_models::Uuid::new_v4().to_string();
        open.error = None;
        open.proposal = None;
        let id = open.id;
        let state = if reset {
            self.pending = Some(Write {
                id,
                key: page.key.clone(),
                state: WidgetState::default(),
            });
            self.flush(cx);
            WidgetState::default()
        } else {
            page.state
        };
        let nonce = open.nonce.clone();
        cx.latest(LOAD, move || {
            let _theme = appearance.enter();
            Action::Widget(Command::Loaded(
                id,
                Loaded::prepare(page.html, page.key, state, &nonce),
            ))
        });
    }

    fn flush(&mut self, cx: &mut Context<Action>) {
        if self.writing {
            return;
        }
        let (Some(host), Some(write)) = (self.host.clone(), self.pending.take()) else {
            return;
        };
        self.writing = cx.submit(SAVE, move || {
            let result = host.save(&write.key, &write.state);
            Action::Widget(Command::Saved(write.id, result))
        });
    }
}

impl Sidebar {
    pub(crate) fn widget_full_screen(&self) -> bool {
        self.threads
            .get(&self.current)
            .and_then(|thread| thread.reply.widget.open.as_ref())
            .is_some_and(|open| open.presentation == Presentation::FullScreen)
    }

    pub(crate) fn widget_dialog(&self, bounds: peel::Rect) -> Option<peel::Dialog<Action>> {
        use peel::{button, column, document, row, spacer, ControlStyle, Dialog, Rect};
        let history = &self.threads.get(&self.current)?.reply;
        let open = history
            .widget
            .open
            .as_ref()
            .filter(|o| o.presentation != Presentation::Inline && o.target.current(history))?;
        let dismiss = Action::Widget(Command::Expand(open.id, Presentation::Inline));
        let bounds = Rect {
            x: 12.,
            y: 44.,
            width: (bounds.width - 24.).max(0.),
            height: (bounds.height - 56.).max(0.),
        };
        let fill = crate::appearance::theme().window;
        let mut text = TextBuffer::default();
        let mut actions = Vec::new();
        let note = crate::appearance::small_label();
        text.push_styled(&open.target.title, note);
        open.append(
            &mut text,
            &mut actions,
            note,
            Some((bounds.height - 128.).max(80.).to_u16_saturating()),
        );
        let body = column([
            row([
                spacer(),
                button("widget-collapse", "Close expanded view", dismiss.clone())
                    .width(180)
                    .height(28),
            ])
            .height(28),
            document("reply", "Expanded interactive response", text.snapshot())
                .text_actions(actions.into())
                .control_style(ControlStyle {
                    fill: Some(fill),
                    ..Default::default()
                }),
        ])
        .padding(10)
        .background(fill)
        .corner_radius(8)
        .accessibility_group("widget-expanded", "Expanded interactive response");
        Some(Dialog {
            bounds,
            body,
            dismiss,
        })
    }

    pub(crate) fn reconcile_widgets(&mut self, cx: &mut Context<Action>) {
        let widgets = &mut self.layout.widgets;
        let Some(host) = widgets.host.clone().filter(|_| cfg!(target_os = "macos")) else {
            return;
        };
        let visible = self.dock.page == crate::dock::Page::Chat;
        if !visible || widgets.visible.as_ref() != Some(&self.current) {
            if let Some(previous) = widgets.visible.take() {
                cx.cancel(LOAD);
                if let Some(thread) = self.threads.get_mut(&previous) {
                    if thread.reply.widget.open.take().is_some() {
                        thread.reply.invalidate();
                    }
                }
            }
            if !visible {
                return;
            }
            widgets.visible = Some(self.current.clone());
        }
        let Some(thread) = self.threads.get_mut(&self.current) else {
            return;
        };
        let history = &mut thread.reply;
        if !history.widget.enabled {
            history.widget.enabled = true;
            history.invalidate();
        }
        if history
            .widget
            .open
            .as_ref()
            .is_some_and(|o| !o.target.current(history))
        {
            cx.cancel(LOAD);
            history.widget.open = None;
            history.invalidate();
        }
        let Some(open) = history
            .widget
            .open
            .as_mut()
            .filter(|o| o.waiting && !widgets.writing)
        else {
            return;
        };
        open.waiting = false;
        let id = open.id;
        let target = &open.target;
        let started = history.messages[target.message]
            .started_at_ms
            .unwrap_or_default();
        let request = super::export::widget(
            &self.current,
            started,
            target.message,
            target.block,
            target.source.clone(),
        );
        let appearance = self.appearance;
        let nonce = open.nonce.clone();
        cx.latest(LOAD, move || {
            let result = host.load(&request).and_then(|(html, state)| {
                let _theme = appearance.enter();
                let key = widget_state_key(&request.scope, &html);
                Loaded::prepare(html.into(), key, state, &nonce)
            });
            Action::Widget(Command::Loaded(id, result))
        });
    }

    pub(crate) fn widget_command(&mut self, command: Command, cx: &mut Context<Action>) {
        let widgets = &mut self.layout.widgets;
        if let Command::Saved(_, _) = &command {
            widgets.writing = false;
            widgets.flush(cx);
        }
        if self.dock.page != crate::dock::Page::Chat || widgets.host.is_none() {
            return;
        }
        let Some(thread) = self.threads.get_mut(&self.current) else {
            return;
        };
        let history = &mut thread.reply;
        if let Command::Open(target) = command {
            if !history.widget.enabled || !target.current(history) {
                return;
            }
            cx.cancel(LOAD);
            widgets.generation = widgets.generation.wrapping_add(1);
            history.widget.open = Some(Open {
                target,
                id: widgets.generation,
                nonce: bruhs_models::Uuid::new_v4().to_string(),
                page: None,
                proposal: None,
                error: None,
                waiting: true,
                presentation: Presentation::Inline,
            });
            history.invalidate();
            return;
        }
        let Some(open) = history.widget.open.as_mut() else {
            return;
        };
        let mut draft = None;
        match command {
            Command::Close(id) if open.id == id => {
                if open.presentation != Presentation::Inline {
                    cx.focus("reply");
                }
                cx.cancel(LOAD);
                history.widget.open = None;
            }
            Command::Expand(id, mode)
                if open.id == id && (mode == Presentation::Inline || open.page.is_some()) =>
            {
                if open.presentation == mode {
                    return;
                }
                open.presentation = mode;
                cx.focus(if mode != Presentation::Inline {
                    "widget-collapse"
                } else {
                    "reply"
                });
            }
            Command::Source(id) if open.id == id => {
                let Some(page) = open.page.as_mut() else {
                    return;
                };
                page.source = !page.source;
            }
            Command::Reload(id) if open.id == id => {
                let Some(page) = open.page.as_mut() else {
                    return;
                };
                if page.ready {
                    page.reload_pending = true;
                } else {
                    widgets.restart(open, false, self.appearance, cx);
                }
            }
            Command::ReloadNow(id)
                if open.id == id && open.page.as_ref().is_some_and(|p| p.reload_pending) =>
            {
                widgets.restart(open, false, self.appearance, cx);
            }
            Command::Reset(id) if open.id == id => {
                widgets.restart(open, true, self.appearance, cx);
            }
            Command::Export(id) if open.id == id && open.page.is_some() => {
                if cx.save_file("widget.html", move |paths| {
                    Action::Widget(Command::Destination(id, paths.map_err(|e| e.to_string())))
                }) {
                    return;
                }
                open.error = Some("The save dialog is unavailable.".into());
            }
            Command::Destination(id, destination) if open.id == id => {
                let Some(page) = &open.page else { return };
                open.error = Some(match destination {
                    Ok(mut paths) => {
                        let Some(path) = paths.pop() else { return };
                        let html = page.html.clone();
                        let theme = protocol::theme();
                        if cx.submit(EXPORT, move || {
                            let source =
                                bruhs_models::logic::rich_response::standalone_widget_document(
                                    &html,
                                    &WidgetState::default(),
                                    &theme,
                                );
                            let result =
                                crate::workspace_copy::install(&path, source.as_bytes(), false)
                                    .map_err(|e| e.to_string());
                            Action::Widget(Command::Exported(id, result))
                        }) {
                            return;
                        }
                        "Another widget is being saved.".into()
                    }
                    Err(error) => error,
                });
            }
            Command::Exported(id, result) if open.id == id => match result {
                Ok(()) => {
                    cx.announce("Widget HTML saved.");
                    return;
                }
                Err(error) => open.error = Some(format!("Could not save HTML. {error}")),
            },
            Command::Loaded(id, result) if open.id == id && open.page.is_none() => match result {
                Ok(loaded) => {
                    open.page = Some(Page {
                        key: loaded.key.clone(),
                        source: false,
                        html: loaded.html.clone(),
                        state: loaded.state.clone(),
                        document: loaded.document.clone(),
                        height: 360,
                        ready: false,
                        reload_pending: false,
                    })
                }
                Err(error) => open.error = Some(error),
            },
            Command::Packet(id, packet) if open.id == id => {
                let Some(page) = open.page.as_mut() else {
                    return;
                };
                match protocol::event(&packet, &open.nonce) {
                    Some(WidgetEvent::Resize { height }) => {
                        let next = height.ceil().to_u16_saturating();
                        if next == page.height {
                            return;
                        }
                        page.height = next;
                    }
                    Some(WidgetEvent::Ready) => {
                        page.ready = true;
                        return;
                    }
                    Some(WidgetEvent::State { state }) => {
                        if page.state != state {
                            page.state = state.clone();
                            widgets.pending = Some(Write {
                                id,
                                key: page.key.clone(),
                                state,
                            });
                            widgets.flush(cx);
                        }
                        if !page.reload_pending {
                            return;
                        }
                        widgets.restart(open, false, self.appearance, cx);
                    }
                    Some(WidgetEvent::Action { action }) => open.proposal = Some(Arc::new(action)),
                    Some(WidgetEvent::Error { message }) => open.error = Some(message),
                    _ => return,
                }
            }
            Command::Saved(id, Err(error)) if open.id == id => {
                open.error = Some(format!("Could not save widget values. {error}"));
            }
            Command::Review(id, proposal, add)
                if open.id == id
                    && open
                        .proposal
                        .as_ref()
                        .is_some_and(|p| Arc::ptr_eq(p, &proposal)) =>
            {
                open.proposal = None;
                if add {
                    open.presentation = Presentation::Inline;
                    draft = Some(if thread.draft.trim().is_empty() {
                        proposal.message.clone()
                    } else {
                        format!("{}\n\n{}", thread.draft, proposal.message)
                    });
                }
            }
            _ => return,
        }
        history.invalidate();
        if let Some(text) = draft {
            let end = text.len();
            self.edit_draft(text, Some(end), cx);
            cx.focus_at("draft", end);
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests;
