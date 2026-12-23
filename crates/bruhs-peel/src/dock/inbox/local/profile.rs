use super::*;
use crate::dock::library::{load, Content};

pub(crate) struct Origin {
    pub(in crate::dock) person: String,
    path: PathBuf,
    saved: Conversation,
    query: String,
    account: Option<Account>,
    page: usize,
    filter: InboxFilter,
}

impl Local {
    pub(super) fn linked_person(&self) -> Option<&PersonProfile> {
        let id = self.current()?.linked_person_id()?;
        self.data.people.iter().find(|p| p.id == id)
    }

    pub(super) fn lookup_person(&mut self, expected: Arc<PersonProfile>, cx: &mut Context<Action>) {
        let Some(record) = self.current().cloned() else {
            return;
        };
        let path = self.path.clone();
        let generation = self.generation;
        self.reply = record.draft_body().to_owned();
        self.loading = true;
        self.error = None;
        cx.latest(LOAD, move || {
            let result = load::linked_person(&path, &record, &expected);
            command(Command::PersonLoaded(generation, result.map(Arc::new)))
        });
    }

    pub(super) fn restore_profile_source(&mut self, origin: &Origin, cx: &mut Context<Action>) {
        if self.current() != Some(&origin.saved) || self.linked_person().is_none() {
            self.selected = None;
            self.error =
                Some("The conversation or its linked person changed. Select a conversation again.");
            cx.focus(QUERY);
            return;
        }
        self.show(&origin.saved.id, false, cx);
        cx.focus("local-open-person");
    }
}

impl Sidebar {
    pub(super) fn received_profile(
        &mut self,
        generation: u64,
        result: Result<Arc<Content>, ()>,
        cx: &mut Context<Action>,
    ) {
        let blocked = self.dock.open() || self.menu.is_some();
        let Some(local) = self.dock.inbox.local.as_mut() else {
            return;
        };
        if local.generation != generation || !local.loading {
            return;
        }
        local.loading = false;
        if blocked {
            return;
        }
        let target = result
            .ok()
            .filter(|_| self.dock.library.source.as_ref() == Some(&local.path));
        let (Some(data), Some(person), Some(saved)) =
            (target, local.linked_person(), local.current())
        else {
            local.error =
                Some("Couldn’t verify the linked person. Refresh the conversation and try again.");
            cx.focus("local-open-person");
            return;
        };
        let origin = Origin {
            person: person.id.clone(),
            saved: saved.clone(),
            path: local.path.clone(),
            query: local.query.clone(),
            account: local.account.clone(),
            page: local.page,
            filter: local.filter,
        };
        self.show_inbox_profile(Arc::new(origin), data, cx);
    }

    pub(in crate::dock) fn return_to_inbox(
        &mut self,
        origin: Arc<Origin>,
        cx: &mut Context<Action>,
    ) {
        if self.dock.library.source.as_ref() != Some(&origin.path) || self.dock.open() {
            return;
        }
        if let Err(error) = self.open_local_record(&origin.saved.id, cx) {
            cx.announce(&error);
            return;
        }
        if let Some(local) = self.dock.inbox.local.as_mut() {
            local.query.clone_from(&origin.query);
            local.account.clone_from(&origin.account);
            local.page = origin.page;
            local.filter = origin.filter;
            local.returning = Some(origin);
        }
    }
}
