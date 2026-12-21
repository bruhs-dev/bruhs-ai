use super::*;
use model::{
    FormField as Field, FormKind as Kind, FormScope as Scope, FormSource as Source, VaultForm,
};

mod view;

const OPTIONS: Key = "vault-options";
const NAME: Key = "vault-name";
const SAVE: Key = "vault-save";
const CANCEL: Key = "vault-form-back";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Menu {
    Kind,
    Scope,
    Bruh,
    Source,
}

impl Menu {
    fn key(self) -> Key {
        match self {
            Self::Kind => "vault-kind",
            Self::Scope => "vault-scope",
            Self::Bruh => "vault-bruh",
            Self::Source => "vault-source",
        }
    }
    fn label(self) -> Key {
        match self {
            Self::Kind => model::FIELD_KIND,
            Self::Scope => model::FIELD_USED_BY,
            Self::Bruh => model::FIELD_BRUH,
            Self::Source => model::FIELD_STORED_IN,
        }
    }
    fn count(self, data: &VaultListing) -> usize {
        match self {
            Self::Kind => model::KIND_OPTIONS.len(),
            Self::Scope => model::SCOPE_OPTIONS.len() - usize::from(data.bruhs.is_empty()),
            Self::Bruh => data.bruhs.len(),
            Self::Source => model::SOURCE_OPTIONS.len(),
        }
    }
}

#[derive(Clone)]
pub(crate) enum Event {
    Menu(Menu),
    Choose(u64),
    Name(String),
    Project(String),
    Url(String),
    Username(String),
    Password(SecretText),
    Totp(SecretText),
    Remove,
    UserRef(String),
    PasswordRef(String),
    TotpRef(String),
    Value(SecretText),
    Reference(String),
}

fn form(event: Event) -> Action {
    act(Change::Form(event))
}

pub(super) struct Editor {
    pub(super) id: u64,
    pub(super) menu: Option<(Menu, u64)>,
    old: Option<VaultEntry>,
    draft: VaultForm,
    password: SecretText,
    value: SecretText,
    totp: SecretText,
    clear: u64,
}

impl Editor {
    pub(super) fn new(
        old: Option<VaultEntry>,
        state: &mut State,
        cx: &mut Context<Action>,
    ) -> Self {
        let draft = old.as_ref().map(model::form_for).unwrap_or_default();
        cx.focus_first_available(vec![
            NAME,
            "vault-username",
            "vault-username-ref",
            "vault-value",
            "vault-reference",
            CANCEL,
        ]);
        Self {
            id: state.reserve(1),
            menu: None,
            old,
            draft,
            password: SecretText::default(),
            value: SecretText::default(),
            totp: SecretText::default(),
            clear: 0,
        }
    }
    fn wipe(&mut self) {
        self.clear = self.clear.wrapping_add(1);
        self.value = SecretText::default();
        self.password = SecretText::default();
        self.totp = SecretText::default();
    }
    fn fields(&self) -> Vec<Field> {
        model::form_fields(self.draft.kind, self.draft.source)
    }
    pub(super) fn back(&mut self, cx: &mut Context<Action>) -> bool {
        if let Some((menu, _)) = self.menu.take() {
            cx.focus(menu.key());
            true
        } else {
            false
        }
    }
    fn can_choose(&self, menu: Menu, data: &VaultListing) -> bool {
        match menu {
            Menu::Kind | Menu::Scope => self.old.is_none(),
            Menu::Source => self.draft.kind == Kind::Login,
            Menu::Bruh => {
                self.old.is_none() && self.draft.scope == Scope::Bruh && !data.bruhs.is_empty()
            }
        }
    }
    fn can_remove(&self) -> bool {
        self.draft.source == Source::Saved && self.old.as_ref().is_some_and(service::has_totp)
    }
    pub(super) fn update(
        &mut self,
        event: Event,
        data: &VaultListing,
        state: &mut State,
        cx: &mut Context<Action>,
    ) {
        if let Some((menu, first)) = self.menu {
            if let Event::Choose(id) = event {
                if let Some(index) = id
                    .checked_sub(first)
                    .and_then(|i| usize::try_from(i).ok())
                    .filter(|&i| i < menu.count(data))
                {
                    match menu {
                        Menu::Kind => self.draft.kind = model::KIND_OPTIONS[index].0,
                        Menu::Scope => self.draft.scope = model::SCOPE_OPTIONS[index].0,
                        Menu::Source => self.draft.source = model::SOURCE_OPTIONS[index].0,
                        Menu::Bruh => self.draft.bruh.clone_from(&data.bruhs[index].agent_id),
                    }
                    self.draft.remove_totp = false;
                    self.back(cx);
                }
            }
            return;
        }
        let fields = self.fields();
        let creating = self.old.is_none();
        match event {
            Event::Menu(menu) if self.can_choose(menu, data) => {
                self.wipe();
                self.menu = Some((menu, state.reserve(menu.count(data))));
                cx.focus(OPTIONS);
            }
            Event::Name(value) if creating => self.draft.name = value,
            Event::Project(value) if creating && self.draft.scope == Scope::Project => {
                self.draft.project = value
            }
            Event::Url(value) if creating && fields.contains(&Field::SignIn) => {
                self.draft.url = value
            }
            Event::Username(value) if fields.contains(&Field::Username) => {
                self.draft.username = value
            }
            Event::Password(value) if fields.contains(&Field::Password) => self.password = value,
            Event::Value(value) if fields.contains(&Field::Value) => self.value = value,
            Event::Totp(value) if fields.contains(&Field::Totp) && !self.draft.remove_totp => {
                self.totp = value
            }
            Event::Remove if self.can_remove() => {
                self.draft.remove_totp = !self.draft.remove_totp;
                self.totp = SecretText::default();
            }
            Event::Reference(value) if fields.contains(&Field::Reference) => {
                self.draft.reference = value
            }
            Event::UserRef(value) if fields.contains(&Field::UsernameRef) => {
                self.draft.username_ref = value
            }
            Event::PasswordRef(value) if fields.contains(&Field::PasswordRef) => {
                self.draft.password_ref = value
            }
            Event::TotpRef(value) if fields.contains(&Field::TotpRef) => {
                self.draft.totp_ref = value
            }
            _ => {}
        }
    }
    pub(super) fn submit(&mut self) -> Result<Op, &'static str> {
        self.draft.value = std::mem::take(&mut self.value).into_unprotected();
        self.draft.password = std::mem::take(&mut self.password).into_unprotected();
        self.draft.totp = std::mem::take(&mut self.totp).into_unprotected();
        let result = if let Some(entry) = &self.old {
            model::form_update(&self.draft, entry)
                .map(|body| Op::Update(Box::new(entry.clone()), Box::new(body)))
        } else {
            model::form_create(&self.draft).map(|body| Op::Create(Box::new(body)))
        };
        for field in [
            &mut self.draft.value,
            &mut self.draft.password,
            &mut self.draft.totp,
        ] {
            drop(SecretText::new(std::mem::take(field)));
        }
        self.wipe();
        result
    }
}
