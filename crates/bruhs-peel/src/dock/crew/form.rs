use super::*;
use bruhs_models::Uuid;
use record::Request;

pub(super) struct Review {
    pub title: &'static str,
    pub summary: TextSnapshot,
    pub command: ReactiveCommand,
    #[cfg(target_os = "macos")]
    pub follow_up: Vec<(BruhSettings, ReactiveCommand)>,
}

impl Review {
    pub(super) fn new(title: &'static str, body: String, command: ReactiveCommand) -> Self {
        let mut text = TextBuffer::default();
        text.push(&body);
        Self {
            title,
            summary: text.snapshot().start_at_top(true),
            command,
            #[cfg(target_os = "macos")]
            follow_up: Vec::new(),
        }
    }
}

#[cfg(target_os = "macos")]
pub(super) struct Leads {
    pub first: u64,
    pub choices: Vec<(String, String)>,
}

pub(super) struct Form {
    pub id: String,
    pub new: bool,
    pub fields: RoomForm,
    #[cfg(target_os = "macos")]
    pub leads: Option<Leads>,
    pub room: bool,
    pub instructions: String,
    pub project: String,
    pub model: String,
    pub choices: Vec<String>,
    pub dirty: bool,
    pub discarding: bool,
    #[cfg(target_os = "macos")]
    room_save_failed: bool,
    #[cfg(target_os = "macos")]
    pending_room: Option<ReactiveCommand>,
    #[cfg(target_os = "macos")]
    pub profile: Option<create::Profile>,
}

impl Crew {
    pub(super) fn begin(
        &mut self,
        room: bool,
        new: bool,
        project: Option<String>,
        host: Arc<dyn AutomationHost>,
        cx: &mut Context<Action>,
    ) {
        let mut id = Uuid::new_v4().to_string();
        let mut fields = RoomForm::default();
        let mut instructions = String::new();
        let mut model = String::new();
        let mut path = project.unwrap_or_default();
        self.rev += 1;
        self.dialog_error = None;
        if room {
            if new_room_block(Some(self.snapshot.protocol), self.snapshot.bruhs.len()).is_some() {
                return;
            }
            if !new {
                let Some(r) = self.room() else { return };
                id.clone_from(&r.id);
                fields = room_form_for(Some(r), &self.snapshot.bruhs);
            }
        } else {
            if !new {
                let Some(agent) = self.agent() else { return };
                id.clone_from(&agent.id);
                fields.name.clone_from(&agent.name);
                instructions.clone_from(&agent.instructions);
                model.clone_from(&agent.model);
                path.clone_from(&agent.project_path);
            }
            #[cfg(target_os = "macos")]
            if !new && vault_ready(self.snapshot.protocol) {
                create::vault::request(host.clone(), self.rev, cx);
            }
            #[cfg(target_os = "macos")]
            if !new && apps_ready(self.snapshot.protocol) {
                create::plugins::request(host.clone(), self.rev, id.clone(), cx);
            }
            let check = path.clone();
            let agent = id.clone();
            let rev = self.rev;
            cx.latest(MODELS, move || {
                edit(Edit::Models(
                    rev,
                    service::models(host.as_ref(), &agent, &check).map(Arc::new),
                ))
            });
        }
        self.form = Some(Form {
            id,
            new,
            fields,
            #[cfg(target_os = "macos")]
            leads: None,
            room,
            instructions,
            model,
            project: path,
            choices: Vec::new(),
            dirty: false,
            discarding: false,
            #[cfg(target_os = "macos")]
            room_save_failed: false,
            #[cfg(target_os = "macos")]
            pending_room: None,
            #[cfg(target_os = "macos")]
            profile: if room || new {
                None
            } else {
                self.bruh()
                    .map(|state| create::Profile::existing(state, self.snapshot.protocol))
            },
        });
        cx.focus("crew-name");
    }

    fn save_review(&self) -> Result<Review, &'static str> {
        let form = self.form.as_ref().ok_or("No changes to review.")?;
        let name = form.fields.name.trim().to_owned();
        if name.is_empty() {
            return Err("Enter a name.");
        }
        if form.room {
            let eligible: Vec<_> = self
                .snapshot
                .bruhs
                .iter()
                .map(|b| b.agent_id.as_str())
                .collect();
            let existing = if form.new { None } else { self.room() };
            let command = room_command(existing, &form.id, &form.fields, &eligible)?
                .ok_or("Nothing changed.")?;
            let (ReactiveCommand::CreateRoom { room } | ReactiveCommand::UpdateRoom { room }) =
                &command
            else {
                unreachable!()
            };
            let members = members_line(room, &self.snapshot.bruhs);
            let lead = room.lead.as_deref().map_or_else(
                || NO_LEAD.to_string(),
                |id| author_name(id, &self.snapshot.bruhs),
            );
            return Ok(Review::new(
                if form.new { CREATE_ROOM } else { "Save room" },
                format!("{name}\n\nMembers\n{members}\n\nLead\n{lead}"),
                command,
            ));
        }
        #[cfg(target_os = "macos")]
        if let Some(create) = &form.profile {
            return if form.new {
                create.review(form, name)
            } else {
                create.settings_review(self, form, name)
            };
        }
        if form.instructions.trim().is_empty() {
            return Err("Describe the bruh’s job.");
        }
        if !form.choices.contains(&form.model) {
            return Err("Choose an available model.");
        }
        let draft = BruhDraft {
            name: name.clone(),
            instructions: form.instructions.clone(),
            model: form.model.clone(),
            effort: None,
        };
        let (command, access) = if form.new {
            (
                create_command(
                    form.id.clone(),
                    &draft,
                    BruhLook::default(),
                    Some(form.project.clone()),
                ),
                BruhAccess::default(),
            )
        } else {
            let mut settings =
                current_settings(&self.snapshot, &form.id).ok_or("This bruh was removed.")?;
            settings.name = draft.name;
            settings.instructions = draft.instructions;
            settings.model = draft.model;
            if clamp_level(settings.access.level, &settings.model) != settings.access.level {
                return Err("Switch to Read only in Access before choosing this model.");
            }
            let state = self.bruh().ok_or("This bruh was removed.")?;
            let agent = self.agent().ok_or("This bruh was removed.")?;
            let changed = settings_commands(agent, state, &settings)
                .into_iter()
                .next()
                .ok_or("Nothing changed.")?;
            (changed, state.access.clone())
        };
        let project = if form.project.is_empty() {
            "No project"
        } else {
            &form.project
        };
        let summary = format!(
            "{name}\n{}\n{project}\nAccess · {}\n\nInstructions\n{}",
            form.model,
            access.level.label(),
            form.instructions
        );
        Ok(Review::new(
            if form.new { "Create bruh" } else { "Save bruh" },
            summary,
            command,
        ))
    }
    pub(super) fn deletable(&self) -> Option<&Room> {
        let form = self.form.as_ref()?;
        if !form.room || form.new || form.dirty || !rooms_ready(self.snapshot.protocol) {
            return None;
        }
        let room = self.room()?;
        self.snapshot
            .rooms
            .iter()
            .find(|r| r.room.id == form.id && r.room.id == room.id && r.working.is_empty())
            .map(|r| &r.room)
    }
    fn review_action(&self, intent: Intent) -> Result<Review, &'static str> {
        use ReactiveCommand::*;
        let unavailable = "This action is no longer available.";
        if let Intent::Permission(choice) = intent {
            return self.permission_review(choice);
        }
        if matches!(intent, Intent::DeleteRoom) {
            let room = self.deletable().ok_or(unavailable)?;
            let draft = if self.draft().is_empty() {
                ""
            } else {
                "\nThis also discards your unsent draft."
            };
            return Ok(Review::new(
                DELETE_ROOM,
                format!(
                    "{}\nRoom ID   ·   {}\n\n{DELETE_ROOM_CONFIRM}{draft}",
                    room.name, room.id
                ),
                DeleteRoom {
                    id: room.id.clone(),
                },
            ));
        }
        if matches!(intent, Intent::Save) {
            return self.save_review();
        }
        if matches!(intent, Intent::ResumeAll) {
            let paused: Vec<_> = self
                .snapshot
                .bruhs
                .iter()
                .filter(|b| b.status == BruhStatus::Paused)
                .map(|b| b.name.as_str())
                .collect();
            if paused.is_empty() {
                return Err(unavailable);
            }
            return Ok(Review::new(
                "Resume all",
                format!(
                    "Allow these paused bruhs to work again.\n\n{}",
                    paused.join(", ")
                ),
                ResumeAll,
            ));
        }
        if matches!(intent, Intent::StopAll) && !self.snapshot.bruhs.is_empty() {
            let names = self
                .snapshot
                .bruhs
                .iter()
                .map(|b| b.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            return Ok(Review::new(
                "Stop all",
                format!("Pause every bruh and cancel running work.\n\n{names}"),
                StopAll,
            ));
        }
        if let Some(room) = self
            .room()
            .filter(|_| matches!(intent, Intent::Send) && self.block().is_none())
        {
            let recipients = service::addressed(room, self.draft(), &self.snapshot);
            let names = recipients
                .iter()
                .map(|id| {
                    let name = author_name(id, &self.snapshot.bruhs);
                    if self
                        .snapshot
                        .bruhs
                        .iter()
                        .any(|b| b.agent_id != *id && b.name.eq_ignore_ascii_case(&name))
                    {
                        format!("{name} (@{id})")
                    } else {
                        name
                    }
                })
                .collect::<Vec<_>>();
            let note = if names.is_empty() {
                "No bruh will be asked to reply.".to_string()
            } else {
                format!("Hand work to {}", names.join(", "))
            };
            let command = room_post(&room.id, self.draft(), &[]).ok_or("Write a message first.")?;
            return Ok(Review::new(
                "Post",
                format!("{}\n{note}\n\n{}", room.name, self.draft()),
                command,
            ));
        }
        let b = self.bruh().ok_or(unavailable)?;
        let agent_id = b.agent_id.clone();
        let who = format!("{} · {}", b.name, b.access.level.label());
        match intent {
            Intent::Answer(rev, slot) if self.rev == rev && self.tab == Tab::Chat => {
                let item = self.inline.get(slot).ok_or(unavailable)?;
                let message = self
                    .answers
                    .get(&item.id)
                    .filter(|s| !s.trim().is_empty())
                    .ok_or(unavailable)?;
                Ok(Review::new(
                    "Answer",
                    format!("{who}\n\n{}\n\nReply\n{message}", record::card(item)),
                    AnswerOutbox {
                        id: item.id.clone(),
                        message: message.clone(),
                    },
                ))
            }
            Intent::Stop => {
                if b.status == BruhStatus::Paused {
                    Ok(Review::new(
                        "Resume",
                        format!("Allow {who} to work again."),
                        ResumeBruh { agent_id },
                    ))
                } else {
                    Ok(Review::new(
                        "Stop",
                        format!("Pause {who} and cancel its running work."),
                        StopBruh { agent_id },
                    ))
                }
            }
            Intent::Send
                if self.tab == Tab::Chat
                    && !self.draft().trim().is_empty()
                    && self.block().is_none() =>
            {
                let message = self.draft().to_owned();
                Ok(Review::new(
                    "Send",
                    format!("{who}\n\n{message}"),
                    Chat {
                        agent_id,
                        message,
                        run_id: None,
                    },
                ))
            }
            Intent::Decide(approve) if self.tab == Tab::Memory => {
                let proposals = self.proposals();
                let p = proposals.get(self.index).ok_or(unavailable)?;
                let current = &self.agent().ok_or(unavailable)?.memory;
                let warning = if imports::memory_proposal_drops(current, p.memory) {
                    imports::MEMORY_CHANGED
                } else {
                    ""
                };
                let title = if approve {
                    imports::APPROVE_MEMORY
                } else {
                    "Decline memory"
                };
                let summary = format!(
                    "{who}\n{warning}\n{}\n\n{}\n{}\n\nCurrent memory\n{current}",
                    imports::PROPOSED_HINT,
                    imports::PROPOSED_MEMORY,
                    p.memory
                );
                Ok(Review::new(
                    title,
                    summary,
                    DecideProposal {
                        id: p.proposal_id.to_string(),
                        approve,
                    },
                ))
            }
            Intent::Decide(approve) => match self.request().ok_or(unavailable)? {
                Request::Run(run) => {
                    let id = run.id.clone();
                    Ok(Review::new(
                        if approve { "Run" } else { "Dismiss" },
                        format!("{who}\n\n{}", run.prompt),
                        if approve {
                            ApproveRun { id }
                        } else {
                            CancelRun { id }
                        },
                    ))
                }
                Request::Item(item) => {
                    let id = item.id.clone();
                    let mut detail = format!("{who}\n\n{}", record::card(item));
                    let (title, command) = if item.approval.is_some() {
                        (
                            if approve { "Approve" } else { "Decline" },
                            DecideApproval { id, approve },
                        )
                    } else if approve
                        && self.question().is_some()
                        && !self.draft().trim().is_empty()
                    {
                        detail.push_str(&format!("\n\nReply\n{}", self.draft()));
                        (
                            "Answer",
                            AnswerOutbox {
                                id,
                                message: self.draft().to_owned(),
                            },
                        )
                    } else if !approve {
                        ("Dismiss", DismissOutbox { id })
                    } else {
                        return Err(unavailable);
                    };
                    Ok(Review::new(title, detail, command))
                }
            },
            _ => Err(unavailable),
        }
    }
    pub(super) fn prepare(&mut self, intent: Intent, cx: &mut Context<Action>) {
        self.dialog_error = None;
        match self.review_action(intent) {
            Ok(review) => {
                self.review_id += 1;
                self.review = Some(review);
                cx.focus("crew-cancel");
            }
            Err(e) if self.form.is_some() => self.dialog_error = Some(e.into()),
            Err(e) => self.error = Some(e.into()),
        }
    }
    pub(super) fn close(&mut self, cx: &mut Context<Action>) {
        cx.cancel(MODELS);
        #[cfg(target_os = "macos")]
        cx.cancel(create::vault::READ_VAULT);
        #[cfg(target_os = "macos")]
        cx.cancel(create::plugins::READ_APPS);
        self.review = None;
        #[cfg(target_os = "macos")]
        if self.form.as_ref().is_some_and(|f| f.room_save_failed) {
            self.refresh_needed = true;
            self.error = Some("Refresh Crew to check the last room change.".into());
        }
        self.form = None;
        self.dialog_error = None;
        if self.refresh_needed {
            cx.focus("crew-refresh");
        } else {
            self.focus(cx);
        }
    }
    fn saved(
        &mut self,
        result: Result<Arc<ReactiveSnapshot>, String>,
        host: Arc<dyn AutomationHost>,
        cx: &mut Context<Action>,
    ) {
        self.saving = false;
        let command = self.review.take().map(|review| review.command);
        #[cfg(target_os = "macos")]
        let command = command.or_else(|| self.form.as_mut()?.pending_room.take());
        let Some(command) = command else {
            return;
        };
        #[cfg(target_os = "macos")]
        if let Some(form) = self.form.as_mut().filter(|f| f.room) {
            form.room_save_failed = result.is_err();
            if let Err(reason) = result {
                cx.announce(&reason);
                self.dialog_error = Some(reason);
                cx.focus("crew-name");
                return;
            }
        }
        self.close(cx);
        match result {
            Ok(snapshot) => {
                use ReactiveCommand::*;
                match command {
                    DeleteRoom { id } => {
                        self.drafts.remove(&Target::Room(id));
                        self.selected = None;
                    }
                    CreateRoom { room } => {
                        self.tab = Tab::Chat;
                        self.selected = Some(Target::Room(room.id));
                    }
                    CreateBruh { agent, .. } => {
                        self.tab = Tab::Chat;
                        self.selected = Some(Target::Bruh(agent.id));
                    }
                    Chat { .. } | PostRoom { .. } => {
                        if let Some(target) = &self.selected {
                            self.drafts.remove(target);
                        }
                    }
                    AnswerOutbox { id, .. } | DismissOutbox { id } => {
                        self.answers.remove(&id);
                    }
                    _ => {}
                }
                self.install(snapshot, host, cx);
            }
            Err(error) => {
                self.error = Some(error);
                self.refresh_needed = true;
                cx.focus("crew-refresh");
            }
        }
    }
    #[cfg(target_os = "macos")]
    fn submit_room(&mut self, host: Arc<dyn AutomationHost>, cx: &mut Context<Action>) {
        let Some(form) = self.form.as_mut().filter(|f| f.room && !f.discarding) else {
            return;
        };
        form.leads = None;
        let existing = if form.new {
            None
        } else {
            let Some(current) = self.snapshot.rooms.iter().find(|r| r.room.id == form.id) else {
                self.close(cx);
                return;
            };
            Some(&current.room)
        };
        let eligible: Vec<_> = self
            .snapshot
            .bruhs
            .iter()
            .map(|b| b.agent_id.as_str())
            .collect();
        let command = match room_command(existing, &form.id, &form.fields, &eligible) {
            Ok(Some(command)) => command,
            Ok(None) => {
                self.close(cx);
                return;
            }
            Err(reason) => {
                self.dialog_error = Some(reason.into());
                cx.announce(reason);
                return;
            }
        };
        let state = self.snapshot.clone();
        let pending = command.clone();
        let rev = self.rev + 1;
        if cx.submit(SAVE, move || {
            edit(Edit::Saved(
                rev,
                service::commit(host.as_ref(), &state, command),
            ))
        }) {
            self.rev = rev;
            self.saving = true;
            self.dialog_error = None;
            form.pending_room = Some(pending);
        }
    }

    pub(super) fn modal_event(
        &mut self,
        event: Edit,
        host: Arc<dyn AutomationHost>,
        cx: &mut Context<Action>,
    ) {
        if self.saving {
            if let Edit::Saved(id, result) = event {
                if id == self.rev {
                    self.saved(result, host, cx);
                }
            }
            return;
        }
        #[cfg(target_os = "macos")]
        if let Some(form) = self.form.as_mut().filter(|f| !f.new) {
            if let Some(profile) = form.profile.as_mut() {
                match event {
                    Edit::VaultReady(rev, result) if rev == self.rev => {
                        profile.grants.receive(&form.id, result);
                        return;
                    }
                    Edit::RetryVault
                        if self.review.is_none() && !form.discarding && profile.grants.retry() =>
                    {
                        create::vault::request(host, self.rev, cx);
                        return;
                    }
                    _ => {}
                }
            }
        }
        if self.review.is_some() {
            match event {
                Edit::Cancel => {
                    let deleting = self.review.take().is_some_and(|review| {
                        matches!(review.command, ReactiveCommand::DeleteRoom { .. })
                    });
                    if deleting {
                        cx.focus("crew-delete-room");
                    } else if self.form.is_some() {
                        cx.focus("crew-name");
                    } else {
                        self.close(cx);
                    }
                }
                Edit::Confirm(id) if id == self.review_id => {
                    let Some(review) = self.review.as_ref() else {
                        return;
                    };
                    let command = review.command.clone();
                    #[cfg(target_os = "macos")]
                    let follow_up = review.follow_up.clone();
                    #[cfg(target_os = "macos")]
                    let listing = self
                        .form
                        .as_ref()
                        .and_then(|form| form.profile.as_ref())
                        .and_then(create::Profile::reviewed_entries);
                    let state = self.snapshot.clone();
                    #[cfg(target_os = "macos")]
                    if self.form.as_ref().is_some_and(|f| f.room) {
                        self.rev += 1;
                    }
                    let rev = self.rev;
                    self.saving = cx.submit(SAVE, move || {
                        #[cfg(target_os="macos")]
                        if let ReactiveCommand::SetVault{agent_id,entries}=command{
                            let result=current_settings(&state,&agent_id).ok_or_else(||"This bruh was removed.".to_owned()).and_then(|expected|create::vault::save(host.as_ref(),&state,&expected,&agent_id,entries,listing.as_deref()));
                            return edit(Edit::Saved(rev,result))
                        }
                        let result = service::commit(host.as_ref(), &state, command);
                        #[cfg(target_os = "macos")]
                        let result = result.and_then(|fresh| {
                            follow_up
                                .into_iter()
                                .try_fold(fresh, |snapshot, (expected, next)| {
                                    if let ReactiveCommand::SetVault{agent_id,entries}=next {
                                        return create::vault::save(host.as_ref(),&state,&expected,&agent_id,entries,listing.as_deref()).map_err(|_| "Earlier changes were saved. Couldn’t confirm Vault access. Refresh before trying again.".to_owned())
                                    }
                                    service::finish_settings(
                                        host.as_ref(),
                                        &state,
                                        &snapshot,
                                        &expected,
                                        next,
                                    )
                                })
                        });
                        edit(Edit::Saved(rev, result))
                    });
                }
                _ => {}
            }
            return;
        }
        #[cfg(target_os = "macos")]
        if let Edit::SubmitRoom(rev) = event {
            if rev == self.rev {
                self.submit_room(host, cx);
            }
            return;
        }
        let Some(form) = &mut self.form else { return };
        #[cfg(target_os = "macos")]
        if form.room && !form.discarding {
            if matches!(event, Edit::Name(_) | Edit::Member(..) | Edit::Review(_)) {
                form.leads = None;
            }
            if let Some(Leads { first, choices }) = &form.leads {
                match event {
                    Edit::ChooseLead(id) => {
                        let Some((id, _)) = id
                            .checked_sub(*first)
                            .and_then(|index| usize::try_from(index).ok())
                            .and_then(|index| choices.get(index))
                        else {
                            return;
                        };
                        let lead = (!id.is_empty()).then(|| id.clone());
                        if form.fields.lead != lead {
                            form.fields.lead = lead;
                            form.dirty = true;
                            self.dialog_error = None;
                        }
                    }
                    Edit::Lead | Edit::Cancel => {}
                    _ => return,
                }
                form.leads = None;
                cx.focus("crew-lead");
                return;
            }
            if matches!(event, Edit::Lead) {
                let choices = lead_choices(&form.fields, &self.snapshot.bruhs);
                let first = self.lead_cursor;
                self.lead_cursor += u64::try_from(choices.len()).expect("room lead count");
                form.leads = Some(Leads { first, choices });
                cx.focus("crew-leads");
                return;
            }
        }
        #[cfg(target_os = "macos")]
        if let Edit::Profile(change) = event {
            if !form.discarding && create::apply(form, change, cx) {
                self.dialog_error = None;
            }
            return;
        }
        #[cfg(target_os = "macos")]
        if matches!(event, Edit::Cancel) && form.profile.as_ref().is_some_and(|c| c.open.is_some())
        {
            create::apply(form, create::Change::Expand(None), cx);
            return;
        }
        match event {
            Edit::Models(id, result) if id == self.rev => match result {
                Ok(choices) => {
                    form.choices = Arc::unwrap_or_clone(choices);
                    if form.new && form.model.is_empty() {
                        #[cfg(target_os = "macos")]
                        if form.profile.is_some() {
                            form.model = create::default_model(form);
                            return;
                        }
                        form.model.clone_from(&form.choices[0]);
                    }
                }
                Err(e) => self.dialog_error = Some(e),
            },
            Edit::Cancel if form.discarding => {
                form.discarding = false;
                cx.focus("crew-name");
            }
            Edit::Cancel if form.dirty => {
                form.discarding = true;
                cx.focus("crew-cancel");
            }
            Edit::Cancel => self.close(cx),
            Edit::Discard if form.discarding => self.close(cx),
            _ if form.discarding => {}
            Edit::Review(intent @ (Intent::Save | Intent::DeleteRoom)) => self.prepare(intent, cx),
            _ => {
                match event {
                    Edit::Name(name) => form.fields.name = name,
                    Edit::Instructions(value) if !form.room => form.instructions = value,
                    Edit::Member(i, desired) if form.room => {
                        let Some(b) = usize::try_from(i)
                            .ok()
                            .and_then(|n| self.snapshot.bruhs.get(n))
                        else {
                            return;
                        };
                        if desired == Some(form.fields.members.contains(&b.agent_id)) {
                            return;
                        }
                        form.fields.toggle_member(&b.agent_id);
                    }
                    #[cfg(not(target_os = "macos"))]
                    Edit::Lead if form.room => {
                        let choices = lead_choices(&form.fields, &self.snapshot.bruhs);
                        let pos = choices
                            .iter()
                            .position(|(id, _)| Some(id) == form.fields.lead.as_ref())
                            .unwrap_or_default();
                        let id = &choices[(pos + 1) % choices.len()].0;
                        form.fields.lead = (!id.is_empty()).then(|| id.clone());
                    }
                    Edit::NextModel if !form.choices.is_empty() => {
                        let i = form
                            .choices
                            .iter()
                            .position(|id| id == &form.model)
                            .map_or(0, |i| (i + 1) % form.choices.len());
                        form.model.clone_from(&form.choices[i]);
                        #[cfg(target_os = "macos")]
                        if let Some(create) = form.profile.as_mut() {
                            create.effort = None;
                        }
                    }
                    _ => return,
                }
                self.dialog_error = None;
                form.dirty = true;
            }
        }
    }
}
