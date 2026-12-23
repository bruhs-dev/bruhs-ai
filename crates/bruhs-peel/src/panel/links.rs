use super::{preferences, valid_preview_url, Action, Backend, Context, Event, Panel, Sidebar};
use peel::{TextAction, TextSnapshot};
use std::sync::Arc;

const OPEN: &str = "reply-link";
#[cfg(target_os = "macos")]
const LOAD: &str = "reply-link-settings";

#[derive(Clone)]
pub(crate) enum Change {
    Follow(u64, Arc<str>),
    #[cfg(target_os = "macos")]
    Loaded(u64, Arc<str>, preferences::Page),
    Opened(u64, bool),
}

fn action(change: Change) -> Action {
    Action::Panel(Event::Link(change))
}

fn target(raw: &str) -> Option<Arc<str>> {
    if raw.len() > 8192 || raw.contains(['\\', '\0']) || raw.chars().any(char::is_control) {
        return None;
    }
    let url = url::Url::parse(raw).ok()?;
    match url.scheme() {
        "http" | "https" if valid_preview_url(url.as_str()) => {}
        "mailto" if !url.path().is_empty() && url.cannot_be_a_base() => {}
        _ => return None,
    }
    Some(Arc::from(url.as_str()))
}

pub(crate) fn reply_links(owner: u64, text: &TextSnapshot, actions: &mut Vec<TextAction<Action>>) {
    append_links(text, actions, |url| action(Change::Follow(owner, url)));
}

pub(crate) fn append_links(
    text: &TextSnapshot,
    actions: &mut Vec<TextAction<Action>>,
    follow: impl Fn(Arc<str>) -> Action,
) {
    let before = actions.len();
    for link in text.links() {
        if let Some(url) = target(&link.target) {
            actions.push(TextAction::new(
                link.utf16,
                format!("Open {url}"),
                follow(url),
            ));
        }
    }
    if before > 0 && actions.len() != before {
        actions.sort_by_key(|a| a.utf16.start);
    }
}

impl Panel {
    pub(crate) fn restore_browser(&mut self, saved: Option<&serde_json::value::RawValue>) {
        self.preview.configure(preferences::page(saved));
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn browser_source(&mut self, source: std::path::PathBuf) {
        self.preview.defer(source);
    }
}

impl Sidebar {
    pub(super) fn follow_link(
        &mut self,
        change: Change,
        service: Arc<dyn Backend>,
        cx: &mut Context<Action>,
    ) {
        let thread = &self.threads[&self.current];
        let (owner, url) = match &change {
            Change::Follow(owner, url) => (*owner, url),
            #[cfg(target_os = "macos")]
            Change::Loaded(owner, url, _) => (*owner, url),
            Change::Opened(owner, ok) => {
                if !ok && thread.key == *owner {
                    self.chat_feedback("Couldn’t open the link.", cx);
                }
                return;
            }
        };
        if owner != thread.key
            || !thread.reply.actions().iter().any(|entry| {
                matches!(&entry.action, Action::Panel(Event::Link(Change::Follow(key, current)))
                if *key == owner && Arc::ptr_eq(current, url))
            })
        {
            return;
        }
        let url = url.clone();
        #[cfg(target_os = "macos")]
        cx.cancel(LOAD);
        if !self.panel.external_pulls {
            if let Some(target) = super::PullTarget::parse(&url) {
                self.open_pull(owner, target, service, cx);
                return;
            }
        }
        #[cfg(target_os = "macos")]
        {
            if !url.starts_with("mailto:") {
                let preview = &mut self.panel.preview;
                if let Change::Loaded(_, _, settings) = change {
                    if matches!(preview.link_settings(), Ok(Some(_))) {
                        preview.configure(settings);
                    }
                }
                match preview.link_settings() {
                    Ok(Some(path)) => {
                        let path = path.to_owned();
                        cx.latest(LOAD, move || {
                            action(Change::Loaded(owner, url, preferences::read(&path)))
                        });
                        return;
                    }
                    Err(message) => {
                        self.chat_feedback(message, cx);
                        return;
                    }
                    Ok(None) if preview.open_links_in_app => {
                        preview.navigate(Some(url.to_string()), cx);
                        self.show_tool(super::Tool::Preview, cx);
                        return;
                    }
                    Ok(None) => {}
                }
            }
        }
        self.open_external_link(owner, url, service, cx);
    }

    pub(super) fn open_external_link(
        &mut self,
        owner: u64,
        url: Arc<str>,
        service: Arc<dyn Backend>,
        cx: &mut Context<Action>,
    ) {
        if !cx.submit(OPEN, move || {
            let result = if url.starts_with("mailto:") {
                service.open_mail(&url)
            } else {
                service.open_preview(&url)
            };
            action(Change::Opened(owner, result.is_ok()))
        }) {
            self.chat_feedback("A link is already opening.", cx);
        }
    }
}
