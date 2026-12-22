use super::super::setup::layout::Style;
use super::*;
use bruhs_models::num::ToIntSaturating;
use peel::{document, input, row, spacer, ControlStyle, Key, Rect, TextBuffer, TextStyle};
use std::sync::Mutex;

#[cfg(test)]
mod tests;

const INPUT: Key = "relay-input";
const ADDRESS: Key = "relay-address";
const REMOVE_NOTE: &str = "This removes the saved relay and its token from this phone. Private connections may stop working away from home. Remote pairings keep their own settings.";
const HELP: &str = "Use the same relay as your computers. It can see connection addresses and timing for all paired computers using Bruhs Connect. Your relay token stays in Keychain.";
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

fn origin(text: &str) -> Result<String, Error> {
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
    let url = url::Url::parse(value).map_err(|_| Error::Address)?;
    Ok(url.origin().ascii_serialization())
}

fn issue(error: Error) -> &'static str {
    match error {
        Error::Storage => "Couldn’t verify the saved relay. Unlock this phone and reload settings.",
        Error::Changed => "Relay settings changed. Reload before making changes.",
        Error::Unavailable => "Relay settings are unavailable. Try again later.",
        Error::Address => "Use HTTPS without a path, login or query.",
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

    pub(in crate::companion::paired) fn view(&self, mode: ThemeMode, bounds: Rect) -> View<Action> {
        let scale = crate::companion::phone::text_scale();
        let pane_width = (488. * scale).round().to_u16_saturating().clamp(488, 704);
        let style = Style::for_pane(mode, bounds, scale, pane_width);
        let back = || style.back("relay-back", self.press(Button::Back));
        let button = |key, name, choice| {
            style.choice(
                key,
                name,
                self.press(choice),
                matches!(choice, Button::Enter | Button::Retry | Button::Confirm),
            )
        };
        let cancel = || button("relay-cancel", "Cancel", Button::Cancel);
        let heading = |title| style.title("relay", title, false);
        let title = heading("Private relay");
        let p = crate::appearance::prose_for(mode);
        let details = |key, origin: Option<&str>, note: &str, warning: Option<View<Action>>| {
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
            let text = text.snapshot().start_at_top(true);
            let help = key == "relay-help";
            let height = if help && bounds.height >= 540. && style.scaled(15) == 15 {
                let width = (bounds.width.min(f64::from(pane_width)) - 48.).max(1.);
                let lines =
                    crate::companion::conversation::review_lines(&text.text(), width, 16, 12);
                Some(20 * lines + 52)
            } else {
                None
            };
            let details = document(key, "Relay details", text);
            if !help {
                return details.flex_basis(110);
            }
            let details = details.control_style(ControlStyle {
                fill: Some(crate::appearance::theme_for(mode).window),
                ..Default::default()
            });
            let details = match warning {
                Some(message) => column([details.flex_basis(54), message]).gap(8),
                None => details,
            };
            match height {
                Some(height) if f64::from(height) + 350. <= bounds.height => details.height(height),
                _ => details.flex_basis(110),
            }
        };
        let views = match self.stage {
            Stage::Reading => vec![
                back(),
                title,
                style.note("relay-loading", "Loading relay settings…"),
            ],
            Stage::Failed(error) => vec![
                back(),
                title,
                style.note("relay-error", issue(error)),
                button("relay-retry", "Reload settings", Button::Retry),
            ],
            Stage::Edit(error) => {
                let ready = !self.address.trim().is_empty();
                let size = style.scaled(16).min(25);
                let mut field = input(ADDRESS, "HTTPS relay address", &self.address, |value| {
                    action(Message::Address(value))
                })
                .height((size * 2 + 8).max(44))
                .control_style(ControlStyle {
                    text: style.text(0, size),
                    accessibility_label: Some("HTTPS relay address".into()),
                    ..Default::default()
                })
                .on_cancel(self.press(Button::Back));
                if ready {
                    field = field.on_submit(self.press(Button::Enter));
                }
                let mut views = vec![back(), title];
                let label = (bounds.height >= 540.)
                    .then(|| style.note("relay-address-label", "Relay address"));
                let mut actions = Vec::new();
                let theme = crate::appearance::theme_for(mode);
                let outline = if error.is_some() {
                    peel::Rgb::from_hex(p.palette.accent[4])
                } else {
                    crate::appearance::card_ring(theme.window)
                };
                actions.push(
                    column([row([field])
                        .padding_xy(12, 0)
                        .background(theme.surface)
                        .corner_radius(7)])
                    .height((size * 2 + 8).max(44) + 2)
                    .padding(1)
                    .background(outline)
                    .corner_radius(8),
                );
                actions.push(
                    button("relay-enter-token", "Enter relay token", Button::Enter).enabled(ready),
                );
                if self.saved().is_some() {
                    actions.push(button("relay-remove", "Remove relay", Button::Remove));
                }
                let warning = error.map(|e| style.note("relay-error", issue(e)));
                let fixed = views.iter().chain(&label).chain(&actions);
                let occupied: f64 = fixed.map(|v| v.natural_height() + 8.).sum();
                let room = (bounds.height - 32. - occupied).max(110.);
                match warning {
                    Some(message) if room < message.natural_height() + 8. + 54. => {
                        let height = room
                            .max(message.natural_height())
                            .round()
                            .to_u16_saturating();
                        views.push(column([message]).height(height));
                        actions.push(details("relay-help", None, HELP, None));
                    }
                    warning => views.push(details("relay-help", None, HELP, warning)),
                }
                views.extend(label);
                views.extend(actions);
                views
            }
            Stage::Entering => vec![
                title,
                style.note("relay-loading", "Waiting for secure entry…"),
                cancel(),
            ],
            Stage::Review(_) => vec![
                heading("Save private relay?"),
                details("relay-review", Some(&self.address), DISCLOSURE, None),
                cancel(),
                button("relay-save", "Save relay", Button::Confirm),
            ],
            Stage::Remove => vec![
                heading("Remove private relay?"),
                details("relay-review", self.saved(), REMOVE_NOTE, None),
                cancel(),
                button("relay-confirm-remove", "Remove relay", Button::Confirm),
            ],
            Stage::Writing => vec![title, style.note("relay-busy", "Updating relay settings…")],
        };
        let form = column(views)
            .gap(8)
            .scroll_y_fit("relay-form")
            .scroll_label("Private relay");
        row([
            spacer(),
            column([form]).padding(16).width(pane_width),
            spacer(),
        ])
        .gap(0)
    }

    fn enter(&mut self, cx: &mut Context<Action>) {
        let Some(profile) = &self.profile else { return };
        let pending = origin(&self.address).and_then(|address| {
            let wait = (profile.present)(&address)?;
            Ok((address, wait))
        });
        match pending {
            Ok((address, wait)) => {
                self.address = address;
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
        cx.announce(issue(error));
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
