use super::*;

impl Sidebar {
    pub(in crate::dock) fn life_event(&mut self, Edit(cmd): Edit, cx: &mut Context<Action>) {
        let visible = self.dock.page == Page::Life;
        let Some(path) = self.dock.library.source.as_deref() else {
            return;
        };
        let writable = self.dock.library.writable;
        let foreground = visible && !self.dock.open();
        let dashboard = self.has_finance_dashboard(self.panel.bounds);
        let life = &mut self.dock.life;
        if let Command::Saved(change, result) = cmd {
            if life.pending != Pending::Saving {
                return;
            }
            life.pending = Pending::Idle;
            if foreground && matches!(change, Change::Add(Kind::Csv)) {
                let message = match &result {
                    Ok((_, message)) | Err(message) => message,
                };
                cx.announce(message);
            }
            match result {
                Ok((data, message)) => {
                    if let Change::Add(kind) = change {
                        life.drafts.remove(&kind);
                    }
                    let deleted = match change {
                        Change::Delete(id) => life.deletion(id),
                        _ => None,
                    };
                    let keep =
                        if matches!(change, Change::Delete(_) | Change::DismissObservation(_)) {
                            life.selected
                                .and_then(|i| life.records.get(i)?.operation.clone())
                        } else {
                            None
                        };
                    life.data = Some(data);
                    if !matches!(change, Change::DismissObservation(_)) {
                        life.save_notice(message, change);
                    }
                    if !visible {
                        life.discard_view();
                        return;
                    }
                    self.show_life_records();
                    let life = &mut self.dock.life;
                    if let Some(op) = keep {
                        life.restore_record(op);
                    }
                    let target = match change {
                        Change::Add(kind) => life.entry_focus(kind),
                        Change::Access => "life-access",
                        Change::Amounts => "life-amounts",
                        Change::Delete(_) if !life.records.is_empty() => LIST,
                        Change::Delete(_) => FIRST,
                        Change::DismissObservation(_) if life.observations.is_some() => {
                            observations::LIST
                        }
                        Change::DismissObservation(_) | Change::Selected => "life-refresh",
                    };
                    if foreground {
                        if let Some(deleted) = deleted {
                            cx.announce(if matches!(deleted, Operation::DeleteAccount(_)) {
                                "Account deleted."
                            } else {
                                "Transaction deleted."
                            });
                        }
                        cx.focus_first_available(vec![target, FIRST, "life-refresh"]);
                    }
                }
                Err(message) => {
                    if foreground && matches!(change, Change::Delete(_)) {
                        cx.announce(&message);
                        cx.focus(LIST);
                    }
                    life.save_notice(message, change);
                    if foreground && matches!(change, Change::DismissObservation(_)) {
                        cx.announce(&life.notice);
                        cx.focus_first_available(vec!["life-notice-dismiss", "life-refresh"]);
                    }
                    if !visible {
                        life.discard_view();
                    } else if let Change::Add(kind) = change {
                        if foreground {
                            cx.focus_first_available(vec![
                                life.entry_focus(kind),
                                FIRST,
                                "life-refresh",
                            ]);
                        }
                    }
                }
            }
            return;
        }
        if !visible {
            return;
        }
        let cmd = match cmd {
            Command::Row(binding, id, ledger::DELETE) if foreground => {
                Command::Save(binding, Change::Delete(id))
            }
            Command::Primary(binding) if writable && binding == life.binding => {
                Command::Section(if life.kind.finance() {
                    Kind::Spend
                } else {
                    Kind::Workout
                })
            }
            other => other,
        };
        match cmd {
            Command::Loaded(result) if life.pending == Pending::Loading => {
                life.pending = Pending::Idle;
                life.data = result;
                self.dock.search.resolve_life(path, life);
                if life.data.is_some() {
                    self.show_life_records();
                } else {
                    life.notice = "Couldn’t read Life. Check the workspace and refresh.".into();
                }
            }
            Command::Prepared(thread, result) if life.pending == Pending::Preparing => {
                life.pending = Pending::Idle;
                match result {
                    Ok(text)
                        if thread == self.current
                            && !self.dock.open()
                            && self.can_append_workspace_prompt() =>
                    {
                        self.append_workspace_prompt(&text, cx)
                    }
                    Ok(_) => self
                        .dock
                        .life
                        .new_notice("Return to an idle chat and try again.".into(), "life-ask"),
                    Err(message) => self.dock.life.new_notice(message, "life-ask"),
                }
            }
            Command::Refresh if life.pending == Pending::Idle => life.load(path, cx),
            _ if !life.ready() => {}
            Command::DismissNotice(binding)
                if foreground
                    && cfg!(target_os = "macos")
                    && binding == life.notice_binding
                    && !life.notice.is_empty() =>
            {
                life.notice.clear();
                cx.focus_first_available(vec![life.notice_origin, FIRST, "life-refresh"]);
            }
            Command::ReviewObservation(id) if foreground && dashboard => {
                let Some(item) = life.observations.as_ref().and_then(|o| o.get(id)) else {
                    return;
                };
                let op = Operation::Dismiss(item.id.clone());
                life.panel = Panel::Insights;
                life.notice.clear();
                self.show_life_records();
                self.dock.life.restore_record(op);
                cx.focus_first_available(vec![LIST, "life-insights"]);
            }
            Command::Row(binding, id, observations::DISMISS)
                if foreground && dashboard && writable && binding == life.binding =>
            {
                let Some(item) = life.observations.as_ref().and_then(|o| o.get(id)).cloned() else {
                    return;
                };
                let data = life.data.clone().expect("loaded Life");
                if data
                    .insights(&self.life_tasks(), EpochMs::now().as_millis())
                    .contains(&item)
                {
                    self.dock
                        .life
                        .write(path, Change::DismissObservation(id), cx);
                } else {
                    self.show_life_records();
                    self.dock.life.new_notice(
                        "Observations changed. Review them again.".into(),
                        observations::LIST,
                    );
                }
            }
            Command::Section(kind) => {
                life.kind = kind;
                life.panel = Panel::Entries;
                life.notice.clear();
                self.show_life_records();
                if writable {
                    cx.focus(FIRST);
                }
            }
            Command::Panel(panel) => {
                life.panel = panel;
                life.notice.clear();
                self.show_life_records();
            }
            Command::PeerSelect(id) if foreground => {
                let (Some(kind), Some(index)) = (life.peer_kind(), life.peer_index(id)) else {
                    return;
                };
                life.kind = kind;
                self.show_life_records();
                let life = &mut self.dock.life;
                life.select(life.first + u64::try_from(index).expect("record index"));
                cx.focus(LIST);
            }
            Command::PeerSave(binding) if writable && foreground && binding == life.binding => {
                let Some(kind) = life.peer_kind() else { return };
                let path = path.to_owned();
                life.kind = kind;
                self.show_life_records();
                self.dock.life.write(&path, Change::Add(kind), cx);
            }
            Command::PeerField(index, value) if writable && foreground => {
                if let Some(kind) = life.peer_kind() {
                    life.set_field(kind, index, value);
                }
            }
            Command::CardField(kind, index, value)
                if writable && foreground && life.accepts_entry(kind) =>
            {
                life.set_field(kind, index, value);
            }
            Command::Field(index, value) if writable && life.panel == Panel::Entries => {
                life.set_field(life.kind, index, value);
            }
            Command::Focus(key) if writable && life.panel == Panel::Entries => cx.focus(key),
            Command::Select(id) => life.select(id),
            Command::Save(binding, change) if writable && foreground && binding == life.binding => {
                life.write(path, change, cx)
            }
            Command::Ask => {
                life.pending = Pending::Preparing;
                let before = life.data.clone().expect("loaded");
                let path = path.to_owned();
                let thread = self.current.clone();
                let tasks = self.life_tasks();
                cx.latest(READ, move || {
                    let result = match storage::read(&path) {
                        Ok(data) if data == *before => bruhs_models::life_agent_prompt(
                            &data,
                            &tasks,
                            EpochMs::now().as_millis(),
                        )
                        .map_err(|error| error.message().to_owned()),
                        _ => Err("Life changed. Refresh and review access before asking.".into()),
                    };
                    edit(Command::Prepared(thread, result))
                });
            }
            _ => {}
        }
    }
}

impl Life {
    fn new_notice(&mut self, message: String, origin: Key) {
        self.notice = message;
        self.notice_origin = origin;
        self.notice_binding = ButtonBinding::default();
    }

    fn save_notice(&mut self, message: String, change: Change) {
        let origin = match change {
            Change::Add(kind) => self.entry_focus(kind),
            Change::Delete(_) => LIST,
            Change::DismissObservation(_) => observations::LIST,
            _ => "life-refresh",
        };
        self.new_notice(message, origin);
    }

    fn set_field(&mut self, kind: Kind, index: usize, value: String) {
        if index < kind.form().fields.len() {
            let fields = self
                .drafts
                .entry(kind)
                .or_insert_with(|| vec![String::new(); INPUTS.len()]);
            fields[index] = value;
            if !cfg!(target_os = "macos") {
                self.notice.clear();
            }
        }
    }
}
