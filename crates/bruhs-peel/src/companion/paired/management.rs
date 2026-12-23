use super::*;
use bruhs_ui::tokens::LYCHEE_300_DARK;
use peel::{document, ControlStyle, Key, Rgb, TextBuffer, TextStyle};
use std::sync::atomic::{AtomicU64, Ordering};

mod current;
#[cfg(test)]
mod tests;

#[derive(Clone)]
pub struct Edit(Message);

#[derive(Clone)]
enum Message {
    Select(u64),
    Press(Arc<()>, Button),
    Finished(Arc<()>, Result<(), Failure>),
}

#[derive(Clone, Copy)]
enum Button {
    Back,
    Review(Removal),
    Cancel,
    Confirm,
}

#[derive(Clone, Copy)]
enum Step {
    List,
    Options(usize),
    Review(usize, Removal),
    Pending(Removal),
    Failed(Removal, Failure),
}

#[derive(Clone)]
pub(in crate::companion) struct Page {
    rows: Rows,
    targets: Vec<Manage>,
    step: Step,
    token: Arc<()>,
}

fn action(message: Message) -> Action {
    Action::Connection(Event::Management(Edit(message)))
}

pub(super) fn display_origin(value: &str) -> Option<&str> {
    let address = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"))?;
    (!address.is_empty()
        && address.len() <= 320
        && !address.ends_with(':')
        && url::Url::parse(value).is_ok_and(|url| url.has_host())
        && address
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_:[]".contains(&b)))
    .then_some(value)
}

pub(in crate::companion) fn display_name(value: &str) -> &str {
    let value = value.trim();
    if value.is_empty()
        || value.len() > 320
        || value.contains(['?', '#', '@'])
        || value
            .split_whitespace()
            .any(|part| part.contains("://") && display_origin(part).is_none())
        || value.chars().any(|c| {
            c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
    {
        "Saved connection"
    } else {
        value
    }
}

impl Page {
    pub(super) fn new(hosts: &[Computer]) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let (items, targets): (Vec<_>, Vec<_>) = hosts
            .iter()
            .filter_map(|host| {
                let manage = host.manage.clone()?;
                let item = host.item(NEXT.fetch_add(1, Ordering::Relaxed));
                Some((item, manage))
            })
            .unzip();
        Self {
            rows: Rows::new(items).expect("unique saved connection identifiers"),
            targets,
            step: Step::List,
            token: Arc::new(()),
        }
    }

    pub(super) fn busy(&self) -> bool {
        matches!(self.step, Step::Pending(_))
    }

    fn advance(&mut self, step: Step, focus: Key, cx: &mut Context<Action>) {
        self.step = step;
        self.token = Arc::new(());
        cx.focus(focus);
    }

    fn press(&self, button: Button) -> Action {
        action(Message::Press(self.token.clone(), button))
    }

    fn control(&self, id: Key, caption: &str, button_action: Button) -> View<Action> {
        button(id, caption, self.press(button_action)).height(44)
    }

    pub(super) fn view(&self, mode: ThemeMode, bounds: peel::Rect) -> View<Action> {
        let back = || self.control("manage-back", "Back", Button::Back);
        let (index, review) = match self.step {
            Step::List if cfg!(target_os = "ios") => {
                return selection::managed_list(mode, bounds, &self.rows, back(), |id| {
                    action(Message::Select(id))
                });
            }
            Step::List => {
                return column([
                    back(),
                    heading("manage-title", "Saved connections"),
                    list_box(
                        "managed-hosts",
                        "Saved connections",
                        self.rows.clone(),
                        |id| action(Message::Select(id)),
                    ),
                ])
                .padding(16)
            }
            Step::Pending(kind) => {
                let text = match kind {
                    Removal::Forget => "Removing connection…",
                    Removal::Revoke => "Revoking access…",
                };
                return column([heading("removing", text)]).padding(16);
            }
            Step::Failed(kind, reason) => {
                let text = match (kind, reason) {
                    (Removal::Revoke, _) => "Couldn’t confirm revocation. Check paired devices on the computer and refresh saved connections before trying again.",
                    (Removal::Forget, Failure::Access) => "This connection changed. Check the refreshed list before removing it.",
                    (Removal::Forget, _) => "Couldn’t confirm removal. Unlock this phone and check the refreshed list before trying again.",
                };
                return column([
                    heading("manage-title", "Check connection"),
                    label("removal-error", text).height(150),
                    self.control("manage-back", "Refresh connections", Button::Back),
                ])
                .padding(16);
            }
            Step::Options(index) => (index, None),
            Step::Review(index, kind) => (index, Some(kind)),
        };
        let target = &self.rows.items()[index];
        let p = crate::appearance::prose_for(mode);
        let strong = TextStyle {
            font: p.strong,
            size: 16,
            ..p.body
        };
        let mut content = TextBuffer::default();
        content.push_styled(&target.label, strong);
        content.push_styled("\n", p.body);
        content.push_styled(
            target.detail.as_deref().unwrap_or_default(),
            TextStyle { size: 15, ..p.body },
        );
        let mut views = Vec::new();
        if let Some(kind) = review {
            let (title, hint) = match kind {
                Removal::Forget => ("Forget connection", "Access on the computer won’t change. You’ll need to reconnect to use it on this phone."),
                Removal::Revoke => ("Revoke access", "This ends this phone’s access on the computer. You’ll need to pair again."),
            };
            content.push_styled(
                "\n\nThis removes the connection, its drafts and queued work from this phone. ",
                TextStyle { size: 15, ..p.body },
            );
            content.push_styled(hint, TextStyle { size: 15, ..p.body });
            views.push(heading("manage-title", title));
            views.push(document(
                "managed-target",
                "Connection and removal details",
                content.snapshot().start_at_top(true),
            ));
            views.push(self.control("cancel-remove", "Cancel", Button::Cancel));
            let danger = match mode {
                ThemeMode::Dark => LYCHEE_300_DARK,
                ThemeMode::Light => p.palette.accent[1],
            };
            views.push(
                self.control("confirm-remove", title, Button::Confirm)
                    .control_style(ControlStyle {
                        text: TextStyle {
                            foreground: Some(Rgb::from_hex(danger)),
                            ..strong
                        },
                        centered: true,
                        fill: Some(Rgb::from_hex(p.palette.surface[2])),
                        radius: 8,
                        ..Default::default()
                    }),
            );
        } else {
            views.push(back());
            views.push(heading("manage-title", "Connection"));
            views.push(document(
                "managed-target",
                "Connection details",
                content.snapshot().start_at_top(true),
            ));
            if self.targets[index].revoke {
                views.push(self.control(
                    "revoke-pairing",
                    "Revoke this pairing",
                    Button::Review(Removal::Revoke),
                ));
            }
            views.push(self.control(
                "forget-connection",
                "Forget on this phone",
                Button::Review(Removal::Forget),
            ));
        }
        column(views).padding(16)
    }

    pub(super) fn update(&mut self, edit: Edit, foreground: bool, cx: &mut Context<Action>) {
        let press = match edit.0 {
            Message::Finished(token, result) => {
                let Step::Pending(kind) = self.step else {
                    return;
                };
                if !Arc::ptr_eq(&token, &self.token) {
                    return;
                }
                match result {
                    Ok(()) => {
                        self.step = Step::List;
                        cx.emit(Action::Connection(Event::List));
                    }
                    Err(reason) => self.advance(Step::Failed(kind, reason), "manage-back", cx),
                }
                return;
            }
            _ if !foreground || self.busy() => return,
            Message::Select(id) => {
                if let (Step::List, Some(index)) = (self.step, self.rows.position(id)) {
                    self.advance(Step::Options(index), "manage-back", cx);
                }
                return;
            }
            Message::Press(token, button) if Arc::ptr_eq(&token, &self.token) => button,
            Message::Press(..) => return,
        };
        match (self.step, press) {
            (Step::List | Step::Failed(..), Button::Back) => {
                cx.emit(Action::Connection(Event::List))
            }
            (Step::Options(index), Button::Back) => {
                self.advance(Step::List, "managed-hosts", cx);
                cx.select("managed-hosts", self.rows.items()[index].id);
            }
            (Step::Options(index), Button::Review(kind))
                if kind == Removal::Forget || self.targets[index].revoke =>
            {
                self.advance(Step::Review(index, kind), "cancel-remove", cx);
            }
            (Step::Review(index, kind), Button::Cancel) => {
                let key = match kind {
                    Removal::Forget => "forget-connection",
                    Removal::Revoke => "revoke-pairing",
                };
                self.advance(Step::Options(index), key, cx);
            }
            (Step::Review(index, kind), Button::Confirm) => {
                let remove = self.targets[index].remove.clone();
                let ticket = Arc::new(());
                let token = ticket.clone();
                if cx.submit("remove-connection", move || {
                    action(Message::Finished(token, remove(kind)))
                }) {
                    self.step = Step::Pending(kind);
                    self.token = ticket;
                    cx.focus("removing");
                } else {
                    self.advance(Step::Failed(kind, Failure::Unavailable), "manage-back", cx);
                }
            }
            _ => {}
        }
    }
}
