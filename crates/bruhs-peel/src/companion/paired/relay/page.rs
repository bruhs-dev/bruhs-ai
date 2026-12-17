use super::*;
use peel::{document, input, Key, TextBuffer, TextStyle};
use std::sync::Mutex;

#[cfg(test)]
mod tests;

const INPUT: Key = "relay-input";
const ADDRESS: Key = "relay-address";
const REMOVE_NOTE: &str = "This removes the saved relay and its token from this phone. Private connections may stop working away from home. Remote pairings keep their own settings.";
const DISCLOSURE: &str = "Use the same private relay as your computer. This phone saves its token in Keychain and uses it to sign in to the relay. The relay can see network addresses and timing. Remote pairings keep their own settings.";

type Prepared = Arc<Mutex<Option<Save>>>;

#[derive(Clone)]
pub struct Edit(Message);

#[derive(Clone)]
enum Message {
    Loaded(Arc<()>, Result<Profile, Error>),
    Address(String),
    Press(Arc<()>, Button),
    Entered(Arc<()>, Result<Option<Prepared>, Error>),
    Written(Arc<()>, Result<(), Error>),
}

#[derive(Clone, Copy)]
enum Button {
    Back,
    Retry,
    Enter,
    Remove,
    Cancel,
    Confirm,
}

enum Stage {
    Reading,
    Failed(Error),
    Edit(Option<Error>),
    Entering,
    Review(Save),
    Remove,
    Writing,
}

pub(in crate::companion::paired) struct Page {
    read: Read,
    profile: Option<Profile>,
    address: String,
    stage: Stage,
    generation: Arc<()>,
}

fn action(message: Message) -> Action {
    Action::Connection(Event::Relay(Edit(message)))
}

fn origin(text: &str) -> Result<&str, Error> {
    let value = text.trim();
    let address = value.strip_prefix("https://").ok_or(Error::Address)?;
    let address = address.strip_suffix('/').unwrap_or(address);
    if address.is_empty()
        || address.len() > 320
        || !address
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_:[]".contains(&b))
    {
        return Err(Error::Address);
    }
    Ok(value)
}

fn issue(error: Error) -> &'static str {
    match error {
        Error::Storage => "Couldn’t verify the saved relay. Unlock this phone and reload settings.",
        Error::Changed => "Relay settings changed. Reload before making changes.",
        Error::Unavailable => "Relay settings are unavailable. Try again later.",
        Error::Address => "Enter an HTTPS address without a path, credentials or query.",
        Error::Token => "Invalid relay token. Check it and try again.",
    }
}

impl Page {
    pub(in crate::companion::paired) fn new(read: Read, cx: &mut Context<Action>) -> Self {
        let mut page = Self {
            read,
            profile: None,
            address: String::new(),
            stage: Stage::Reading,
            generation: Arc::new(()),
        };
        page.load(cx);
        page
    }

    fn change(&mut self, stage: Stage) {
        self.generation = Arc::new(());
        self.stage = stage;
    }

    fn load(&mut self, cx: &mut Context<Action>) {
        self.change(Stage::Reading);
        let read = self.read.clone();
        let key = self.generation.clone();
        cx.latest(INPUT, move || action(Message::Loaded(key, read())));
        cx.focus("relay-back");
    }

    fn fail(&mut self, error: Error, cx: &mut Context<Action>) {
        self.profile = None;
        self.address.clear();
        self.change(Stage::Failed(error));
        cx.focus("relay-retry");
    }

    fn edit(&mut self, error: Option<Error>, cx: &mut Context<Action>) {
        self.change(Stage::Edit(error));
        cx.focus(ADDRESS);
    }

    pub(in crate::companion::paired) fn deactivate(&mut self, cx: &mut Context<Action>) {
        if matches!(
            self.stage,
            Stage::Entering | Stage::Review(_) | Stage::Remove
        ) {
            cx.cancel(INPUT);
            self.change(Stage::Edit(None));
        }
    }

    fn saved(&self) -> Option<&str> {
        self.profile.as_ref()?.origin.as_deref()
    }

    fn press(&self, button: Button) -> Action {
        action(Message::Press(self.generation.clone(), button))
    }

    fn button(&self, key: Key, name: &str, choice: Button) -> View<Action> {
        button(key, name, self.press(choice)).height(44)
    }

    pub(in crate::companion::paired) fn view(&self, mode: ThemeMode) -> View<Action> {
        let back = || self.button("relay-back", "Back", Button::Back);
        let cancel = || self.button("relay-cancel", "Cancel", Button::Cancel);
        let title = heading("relay", "Private relay");
        let p = crate::appearance::prose_for(mode);
        let details = |key, origin: Option<&str>, note: &str| {
            let mut text = TextBuffer::default();
            if let Some(origin) = origin {
                text.push_styled(
                    origin,
                    TextStyle {
                        font: p.strong,
                        size: 16,
                        ..p.body
                    },
                );
                text.push("\n\n");
            }
            text.push_styled(note, TextStyle { size: 15, ..p.body });
            document(key, "Relay details", text.snapshot().start_at_top(true))
        };
        let views = match self.stage {
            Stage::Reading => vec![
                back(),
                title,
                label("relay-loading", "Loading relay settings…"),
            ],
            Stage::Failed(error) => vec![
                back(),
                title,
                label("relay-error", issue(error)).height(96),
                self.button("relay-retry", "Reload settings", Button::Retry),
            ],
            Stage::Edit(error) => {
                let mut views = vec![
                    back(),
                    title,
                    details("relay-help", self.saved(), DISCLOSURE),
                    label("relay-address-label", "HTTPS relay address"),
                    input(ADDRESS, "https://relay.example", &self.address, |value| {
                        action(Message::Address(value))
                    })
                    .height(44)
                    .on_cancel(self.press(Button::Back)),
                ];
                if let Some(error) = error {
                    views.push(label("relay-error", issue(error)).height(70));
                }
                views.push(
                    self.button("relay-enter-token", "Enter relay token", Button::Enter)
                        .enabled(!self.address.trim().is_empty()),
                );
                if self.saved().is_some() {
                    views.push(self.button("relay-remove", "Remove relay", Button::Remove));
                }
                views
            }
            Stage::Entering => vec![
                title,
                label("relay-loading", "Waiting for secure entry…"),
                cancel(),
            ],
            Stage::Review(_) => vec![
                heading("relay", "Save private relay?"),
                details("relay-review", Some(&self.address), DISCLOSURE),
                cancel(),
                self.button("relay-save", "Save relay", Button::Confirm),
            ],
            Stage::Remove => vec![
                heading("relay", "Remove private relay?"),
                details("relay-review", self.saved(), REMOVE_NOTE),
                cancel(),
                self.button("relay-confirm-remove", "Remove relay", Button::Confirm),
            ],
            Stage::Writing => vec![title, label("relay-busy", "Updating relay settings…")],
        };
        column(views).padding(16)
    }

    fn enter(&mut self, cx: &mut Context<Action>) {
        let Some(profile) = &self.profile else { return };
        let pending = origin(&self.address).and_then(|address| (profile.present)(address));
        match pending {
            Ok(wait) => {
                self.address = self.address.trim().to_owned();
                self.change(Stage::Entering);
                let key = self.generation.clone();
                cx.latest(INPUT, move || {
                    let result =
                        wait().map(|save| save.map(|save| Arc::new(Mutex::new(Some(save)))));
                    action(Message::Entered(key, result))
                });
                cx.focus("relay-cancel");
            }
            Err(error) => self.entry_failure(error, cx),
        }
    }

    fn entry_failure(&mut self, error: Error, cx: &mut Context<Action>) {
        match error {
            Error::Address | Error::Token | Error::Unavailable => self.edit(Some(error), cx),
            Error::Changed | Error::Storage => self.fail(error, cx),
        }
    }

    fn write(&mut self, cx: &mut Context<Action>) {
        let work: Save = match std::mem::replace(&mut self.stage, Stage::Writing) {
            Stage::Remove => {
                let Some(profile) = self.profile.as_ref().filter(|p| p.origin.is_some()) else {
                    self.fail(Error::Changed, cx);
                    return;
                };
                let clear = profile.clear.clone();
                Box::new(move || clear())
            }
            Stage::Review(save) => save,
            previous => {
                self.stage = previous;
                return;
            }
        };
        self.generation = Arc::new(());
        let key = self.generation.clone();
        if cx.submit("relay-write", move || action(Message::Written(key, work()))) {
            cx.focus("relay-busy");
        } else {
            self.fail(Error::Changed, cx);
        }
    }

    pub(in crate::companion::paired) fn update(
        &mut self,
        edit: Edit,
        foreground: bool,
        cx: &mut Context<Action>,
    ) -> bool {
        match edit.0 {
            Message::Loaded(key, result)
                if Arc::ptr_eq(&key, &self.generation) && matches!(self.stage, Stage::Reading) =>
            {
                match result {
                    Ok(profile) => {
                        if profile
                            .origin
                            .as_deref()
                            .is_some_and(|value| origin(value).is_err())
                        {
                            self.fail(Error::Storage, cx);
                            return false;
                        }
                        self.address = profile.origin.clone().unwrap_or_default();
                        self.profile = Some(profile);
                        self.change(Stage::Edit(None));
                        if foreground {
                            cx.focus(ADDRESS)
                        }
                    }
                    Err(error) => self.fail(error, cx),
                }
            }
            Message::Written(key, result)
                if Arc::ptr_eq(&key, &self.generation) && matches!(self.stage, Stage::Writing) =>
            {
                match result {
                    Ok(()) => return true,
                    Err(error) => self.fail(error, cx),
                }
            }
            _ if !foreground => return false,
            Message::Address(value) if matches!(self.stage, Stage::Edit(_)) => {
                if value.len() > 512
                    || value.contains(['@', '?', '#'])
                    || value.chars().any(char::is_control)
                {
                    self.address.clear();
                    self.edit(Some(Error::Address), cx);
                } else {
                    self.address = value;
                    self.change(Stage::Edit(None));
                }
            }
            Message::Press(key, button) if Arc::ptr_eq(&key, &self.generation) => {
                match (&self.stage, button) {
                    (Stage::Reading | Stage::Failed(_) | Stage::Edit(_), Button::Back) => {
                        cx.cancel(INPUT);
                        return true;
                    }
                    (Stage::Failed(_), Button::Retry) => self.load(cx),
                    (Stage::Edit(_), Button::Enter) => self.enter(cx),
                    (Stage::Edit(_), Button::Remove) if self.saved().is_some() => {
                        self.change(Stage::Remove);
                        cx.focus("relay-cancel");
                    }
                    (Stage::Entering | Stage::Review(_) | Stage::Remove, Button::Cancel) => {
                        let remove = matches!(self.stage, Stage::Remove);
                        cx.cancel(INPUT);
                        self.change(Stage::Edit(None));
                        cx.focus(if remove { "relay-remove" } else { ADDRESS });
                    }
                    (Stage::Review(_) | Stage::Remove, Button::Confirm) => self.write(cx),
                    _ => {}
                }
            }
            Message::Entered(key, result)
                if Arc::ptr_eq(&key, &self.generation) && matches!(self.stage, Stage::Entering) =>
            {
                match result {
                    Ok(None) => self.edit(None, cx),
                    Ok(Some(ready)) => {
                        let save = ready.lock().ok().and_then(|mut slot| slot.take());
                        if let Some(save) = save {
                            self.change(Stage::Review(save));
                            cx.focus("relay-cancel");
                        } else {
                            self.fail(Error::Changed, cx);
                        }
                    }
                    Err(error) => self.entry_failure(error, cx),
                }
            }
            _ => {}
        }
        false
    }
}
