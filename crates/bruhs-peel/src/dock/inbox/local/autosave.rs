use super::*;

pub(super) struct Save {
    job: Arc<Submission>,
    waiting: bool,
    again: Option<String>,
    next: Option<Command>,
}

impl Local {
    pub(super) fn busy(&self) -> bool {
        self.pending.is_some() || self.saving.as_ref().is_some_and(|s| s.next.is_some())
    }

    pub(super) fn intercept(&mut self, cmd: &Command, cx: &mut Context<Action>) -> bool {
        if let Command::BlurSaved(generation) = cmd {
            if self.saving.as_ref().is_some_and(|save| save.waiting) {
                self.dispatch_blur(cx);
            } else if *generation == self.generation {
                self.saved_on_blur(cx);
            }
            return true;
        }
        if self.saving.is_some() && self.busy() {
            return true;
        }
        if let Command::Blur(generation) = cmd {
            if *generation == self.generation
                && self.writable
                && self.menu == Menu::None
                && !self.loading
                && !self.failed
                && self.pending.is_none()
                && self.error.is_none()
            {
                if let Some(save) = &mut self.saving {
                    save.again = Some(self.reply.clone());
                } else if self.dirty() {
                    self.save_on_blur(self.reply.clone(), None, cx);
                }
            }
            return true;
        }
        let Some(save) = &mut self.saving else {
            return false;
        };
        match cmd {
            Command::Reply(_)
            | Command::Query(_)
            | Command::Filter(_)
            | Command::Account(_)
            | Command::Turn(_)
            | Command::ClearSearch
            | Command::ShowAll
            | Command::Wake => return false,
            Command::Open(id)
                if self
                    .rows
                    .position(*id)
                    .is_none_or(|i| self.selected.as_ref() == self.ids.get(i)) => {}
            Command::OpenPerson(id) if *id != self.generation => {}
            Command::Open(_)
            | Command::Save
            | Command::Back
            | Command::Log
            | Command::Archive(_)
            | Command::More(_)
            | Command::OpenPerson(_)
            | Command::Person
            | Command::Ask
            | Command::Import
            | Command::Connected => save.next = Some(cmd.clone()),
            _ => {}
        }
        true
    }

    fn save_on_blur(&mut self, body: String, next: Option<Command>, cx: &mut Context<Action>) {
        let Some(before) = self.current() else { return };
        let mut updated = before.clone();
        updated.upsert_draft(body, now());
        let job = Arc::new(Submission::new(
            self.path.clone(),
            Change::Replace {
                before: Box::new(before.clone()),
                next: Some(Box::new(updated)),
            },
        ));
        self.saving = Some(Save {
            job,
            waiting: false,
            again: None,
            next,
        });
        self.dispatch_blur(cx);
    }

    fn dispatch_blur(&mut self, cx: &mut Context<Action>) {
        let save = self.saving.as_mut().expect("queued save");
        let job = save.job.clone();
        let generation = self.generation;
        save.waiting = !cx.submit(BLUR, move || {
            let _ = job.finish();
            command(Command::BlurSaved(generation))
        });
    }

    fn saved_on_blur(&mut self, cx: &mut Context<Action>) {
        let Some(mut save) = self.saving.take() else {
            return;
        };
        let snapshot = match save.job.finish() {
            Ok(data) => data,
            Err(error) => {
                self.error = Some(error);
                return;
            }
        };
        let old = std::mem::replace(&mut self.data, snapshot);
        let target = if let Some(Command::Open(id)) = &save.next {
            self.rows.position(*id).map(|index| self.ids[index].clone())
        } else {
            None
        };
        if target
            .as_ref()
            .is_some_and(|id| old.get(id) != self.data.get(id))
        {
            self.error = Some("The selected conversation changed. Choose it again.");
            save.next = None;
        }
        if matches!(save.next, Some(Command::OpenPerson(_)))
            && self
                .linked_person()
                .is_none_or(|person| !old.people.contains(person))
        {
            self.error = Some("The linked person changed. Choose the contact again.");
            save.next = None;
        }
        if let Some(body) = save.again.filter(|body| {
            self.current()
                .is_some_and(|record| record.draft_body() != *body)
        }) {
            self.save_on_blur(body, save.next, cx);
            return;
        }
        self.rebuild(cx);
        let Some(mut next) = save.next else { return };
        if let Some(id) = target {
            let Some(index) = self.ids.iter().position(|item| item == &id) else {
                self.error = Some("The selected conversation changed. Choose it again.");
                return;
            };
            next = Command::Open(self.rows.items()[index].id);
        }
        cx.emit(command(next));
    }

    pub(super) fn flush_blur(&mut self) -> Result<(), &'static str> {
        if let Some(save) = self.saving.take() {
            self.data = save.job.finish()?;
        }
        Ok(())
    }
}
