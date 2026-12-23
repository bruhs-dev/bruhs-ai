use super::{appearance, Action, MobileThreadSnapshot, ThemeMode, Transcript};
use crate::companion::{changes::Change, pages::TextSource, History, Inbox};
use bruhs_models::{
    logic::mobile_directory::thread_age,
    mobile::{MobileMessage, MobileScope, RESPONSE_BYTES},
    EpochMs,
};
use peel::*;
use std::{ops::Range, rc::Rc, time::Duration};

#[derive(Clone, PartialEq, Eq)]
struct Identity(usize, String);

impl From<&MobileMessage> for Identity {
    fn from(m: &MobileMessage) -> Self {
        Self(m.index, m.reference.clone())
    }
}

#[derive(Clone, Copy)]
enum Kind {
    Toggle,
    Copy,
    Quote,
    Expire,
}

#[derive(Clone)]
pub struct Message {
    id: Identity,
    kind: Kind,
}

fn event(id: &Identity, kind: Kind) -> Action {
    Action::Message(Message {
        id: id.clone(),
        kind,
    })
}

fn action_icon(text: TextStyle, image: Raster) -> ControlStyle {
    ControlStyle {
        text,
        image: Some(image),
        icon_only: true,
        svg_size: (crate::companion::phone::text_scale() > 1.)
            .then(|| crate::companion::phone::display(16)),
        ..Default::default()
    }
}

pub(super) struct Anchor {
    pub ordinal: usize,
    pub author: &'static str,
    pub body: Range<usize>,
    pub meta: Option<Range<usize>>,
    pub full_line: Option<Range<usize>>,
}

#[derive(Default)]
pub(super) struct Menu {
    pub phone: bool,
    pub anchors: Vec<Anchor>,
    targets: Rc<[TextAction<Action>]>,
    expanded: Option<Identity>,
    copied: Option<Identity>,
    quote: bool,
}

impl Menu {
    pub fn new(phone: bool, quote: bool) -> Self {
        Self {
            phone,
            quote,
            ..Self::default()
        }
    }

    pub fn reconcile(
        &mut self,
        previous: &MobileThreadSnapshot,
        next: &MobileThreadSnapshot,
        continued: bool,
    ) {
        let retain = |id: Identity, follow: bool| {
            if previous.thread.id != next.thread.id {
                return None;
            }
            let old = previous.messages.iter().find(|m| id.matches(m))?;
            if follow && continued && previous.messages.last().is_some_and(|m| id.matches(m)) {
                return next.messages.last().map(Identity::from);
            }
            let new = next.messages.iter().find(|m| id.matches(m))?;
            (old.text == new.text
                && old.role == new.role
                && old.byte_offset == new.byte_offset
                && old.at_ms == new.at_ms)
                .then_some(id)
        };
        self.expanded = self.expanded.take().and_then(|id| retain(id, true));
        self.copied = self.copied.take().and_then(|id| retain(id, false));
    }

    pub fn append(&mut self, page: &MobileThreadSnapshot, end: usize, mode: ThemeMode) {
        if let Some(last) = self.anchors.last_mut() {
            last.body.end = end;
            self.rebuild(page, mode, true);
        }
    }

    fn earlier_actions(
        &self,
        start: usize,
        anchor: &Anchor,
        expanded: bool,
        time: &str,
    ) -> Option<&[TextAction<Action>]> {
        let end = anchor
            .full_line
            .as_ref()
            .or(anchor.meta.as_ref())
            .unwrap_or(&anchor.body)
            .end;
        let previous = self.targets.get(start..)?;
        let count = previous.iter().take_while(|a| a.utf16.end <= end).count();
        let previous = &previous[..count];
        let first = previous.first()?;
        (first.utf16 == anchor.body
            && first.expanded == Some(expanded)
            && (time.is_empty() || previous.last()?.name == time))
            .then_some(previous)
    }

    pub fn rebuild(&mut self, page: &MobileThreadSnapshot, mode: ThemeMode, continued: bool) {
        if !self.phone {
            return;
        }
        let theme = appearance::theme_for(mode);
        let muted = Rgb::from_hex(appearance::prose_for(mode).palette.text[3]);
        let now = EpochMs::now().as_millis();
        let mut targets = Vec::with_capacity(self.anchors.len() * 2);
        for anchor in &self.anchors {
            let m = &page.messages[anchor.ordinal];
            let id = Identity::from(m);
            let expanded = self.expanded.as_ref() == Some(&id);
            let copied = self.copied.as_ref() == Some(&id);
            let time = if expanded || anchor.meta.is_none() {
                String::new()
            } else if copied {
                "Copied".into()
            } else {
                let mut time = m.at_ms.map(|at| thread_age(at, now)).unwrap_or_default();
                if !time.is_empty() && time != "Now" {
                    time.push_str(" ago");
                }
                time
            };
            if continued && anchor.ordinal + 1 < page.messages.len() {
                if let Some(previous) = self.earlier_actions(targets.len(), anchor, expanded, &time)
                {
                    targets.extend_from_slice(previous);
                    continue;
                }
            }
            let status = if m.streaming { ", streaming" } else { "" };
            let label = format!("{}{status}, {}. Message actions", anchor.author, m.text);
            let mut body = TextAction::new(anchor.body.clone(), label, event(&id, Kind::Toggle));
            body.expanded = Some(expanded);
            targets.push(body);
            let Some(line) = &anchor.meta else { continue };
            let trailing = m.role == "user";
            if let Some(full) = &anchor.full_line {
                targets.push(
                    TextAction::new(
                        full.clone(),
                        full_title(m),
                        open_message(u64::try_from(m.index).expect("index fits u64")),
                    )
                    .button(InlineButton {
                        width: None,
                        offset: 0,
                        trailing: false,
                        style: appearance::outline(&theme, theme.window),
                    }),
                );
            }
            if expanded {
                let mut icon = |name: &str, kind, image, offset| {
                    targets.push(
                        TextAction::new(line.clone(), name, event(&id, kind)).button(
                            InlineButton {
                                width: Some(44),
                                offset,
                                trailing,
                                style: action_icon(theme.secondary, image),
                            },
                        ),
                    );
                };
                icon(
                    "Copy message",
                    Kind::Copy,
                    asset!("copy"),
                    if trailing && self.quote { 44 } else { 0 },
                );
                if self.quote {
                    icon(
                        "Quote message",
                        Kind::Quote,
                        asset!("message-square"),
                        if trailing { 0 } else { 44 },
                    );
                }
            } else if !time.is_empty() {
                let label = format!("{time}, message options");
                let width = u16::try_from(time.len()).unwrap_or(12) * 8 + 32;
                targets.push(
                    TextAction::new(line.clone(), time, event(&id, Kind::Toggle)).button(
                        InlineButton {
                            width: Some(width),
                            offset: 0,
                            trailing,
                            style: ControlStyle {
                                text: TextStyle {
                                    foreground: Some(muted),
                                    ..theme.secondary
                                },
                                image: Some(if copied {
                                    asset!("check")
                                } else {
                                    asset!("ellipsis")
                                }),
                                trailing: true,
                                accessibility_label: Some(label),
                                ..Default::default()
                            },
                        },
                    ),
                );
            }
        }
        self.targets = targets.into();
    }
}

pub(super) fn partial(m: &MobileMessage) -> bool {
    m.byte_offset > 0 || m.full_bytes > m.text.len()
}

fn full_title(m: &MobileMessage) -> String {
    format!("Full message {}", m.index.saturating_add(1))
}

fn open_message(index: u64) -> Action {
    Action::Changes(Change::Message(index))
}

impl Transcript {
    pub(in crate::companion) fn full_message(&self, key: u64) -> Option<TextSource> {
        let index = usize::try_from(key).ok()?;
        let m = self
            .page
            .messages
            .iter()
            .find(|m| m.index == index && partial(m))?;
        Some(TextSource::Message {
            index,
            reference: m.reference.clone(),
        })
    }

    pub(in crate::companion) fn full_links(&self) -> Option<View<Action>> {
        if !self.page.messages.iter().any(partial) {
            return None;
        }
        let rows = Rows::new(self.page.messages.iter().enumerate().filter_map(|(i, m)| {
            if !partial(m)
                || self
                    .menu
                    .anchors
                    .iter()
                    .any(|a| a.ordinal == i && a.full_line.is_some())
            {
                return None;
            }
            Some(Item::new(u64::try_from(m.index).ok()?, full_title(m)))
        }))
        .ok()?;
        let count = u16::try_from(rows.items().len().min(3)).ok()?;
        (count > 0).then(|| {
            list_box("full-messages", "Full messages", rows, open_message).height(44 * count)
        })
    }

    pub(in crate::companion) fn interactive(&self, online: bool) -> View<Action> {
        let view = self.document_view(online);
        if self.menu.phone {
            static LATEST: ScrollToEnd = ScrollToEnd {
                name: "Jump to latest",
                icon: asset!("chevron-down"),
                distance: 60,
            };
            view.control_style(ControlStyle {
                text_padding: Some((5, 16)),
                scroll_to_end: Some(&LATEST),
                ..Default::default()
            })
            .text_actions(self.menu.targets.clone())
        } else {
            view
        }
    }

    pub(in crate::companion) fn streaming_actions(&self) -> Option<View<Action>> {
        let id = self.menu.expanded.as_ref()?;
        self.page
            .messages
            .iter()
            .find(|m| m.streaming && id.matches(m))?;
        let text = appearance::theme_for(self.mode).secondary;
        let action = |key, name: &str, kind, image| {
            button(key, name, event(id, kind))
                .width(44)
                .height(44)
                .control_style(action_icon(text, image))
        };
        let mut buttons = vec![
            spacer().width(16),
            action("copy-message", "Copy message", Kind::Copy, asset!("copy")),
        ];
        if self.menu.quote {
            buttons.push(action(
                "quote-message",
                "Quote message",
                Kind::Quote,
                asset!("message-square"),
            ));
        }
        buttons.push(spacer());
        Some(row(buttons).gap(0).height(44))
    }
}

impl Identity {
    fn matches(&self, m: &MobileMessage) -> bool {
        self.0 == m.index && self.1 == m.reference
    }
}

fn quoted(draft: &str, text: &str) -> Option<String> {
    let mut out = draft.to_owned();
    if !out.is_empty() {
        out.push_str("\n\n");
    }
    for line in text.lines() {
        out.push_str("> ");
        out.push_str(line);
        out.push('\n');
        if out.len() >= RESPONSE_BYTES {
            return None;
        }
    }
    out.push('\n');
    Some(out)
}

impl Inbox {
    pub(in crate::companion) fn can_quote(&self) -> bool {
        self.pages.allowed(MobileScope::Prompt)
            && self
                .pages
                .connection
                .as_ref()
                .is_some_and(|c| c.drafts.is_some())
    }

    pub(in crate::companion) fn message_action(
        &mut self,
        message: Message,
        cx: &mut Context<Action>,
    ) {
        let can_quote = self.can_quote() && !self.commands.busy();
        let Some(History::Ready(page)) = &mut self.history else {
            return;
        };
        let Message { id, kind } = message;
        let menu = &mut page.menu;
        let Some(m) = page.page.messages.iter().find(|m| id.matches(m)) else {
            return;
        };
        let expanded = menu.expanded.as_ref() == Some(&id);
        match kind {
            Kind::Toggle => menu.expanded = (!expanded).then_some(id),
            Kind::Copy if expanded => {
                #[cfg(all(target_os = "ios", not(test)))]
                peel::copy_text(&m.text);
                menu.expanded = None;
                cx.after(
                    "message-copy",
                    Duration::from_millis(1500),
                    event(&id, Kind::Expire),
                );
                menu.copied = Some(id);
            }
            Kind::Expire if menu.copied.as_ref() == Some(&id) => menu.copied = None,
            Kind::Quote if expanded && can_quote => {
                let Some(drafts) = self
                    .pages
                    .connection
                    .as_ref()
                    .and_then(|c| c.drafts.as_ref())
                else {
                    return;
                };
                let current = drafts
                    .values
                    .get(&page.page.thread.id)
                    .map_or("", String::as_str);
                menu.expanded = None;
                if let Some(next) = quoted(current, &m.text) {
                    cx.emit(Action::Draft(next));
                    cx.focus("message");
                } else {
                    self.media_error = Some("This would exceed the 32 KiB prompt limit.");
                }
            }
            _ => return,
        }
        menu.rebuild(&page.page, page.mode, false);
    }
}

#[cfg(test)]
#[path = "message_tests.rs"]
mod tests;
