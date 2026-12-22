use super::*;

impl Sidebar {
    pub(in crate::dock) fn life_event(&mut self, Edit(cmd): Edit, cx: &mut Context<Action>) {
        let visible = self.dock.page == Page::Life;
        let Some(path) = self.dock.library.source.as_deref() else {
            return;
        };
        let writable = self.dock.library.writable;
        let foreground = visible && !self.dock.open();
        let life = &mut self.dock.life;
        if let Command::Saved(change, result) = cmd {
            if life.pending != Pending::Saving {
                return;
            }
            life.pending = Pending::Idle;
            if foreground && life.kind == Kind::Csv && matches!(change, Change::Add) {
                let message = match &result {
                    Ok((_, message)) | Err(message) => message,
                };
                cx.announce(message);
            }
            match result {
                Ok((data, message)) => {
                    if matches!(change, Change::Add) {
                        life.drafts.remove(&life.kind);
                    }
                    life.data = Some(data);
                    life.notice = message;
                    let target = match change {
                        Change::Add => FIRST,
                        Change::Access => "life-access",
                        Change::Amounts => "life-amounts",
                        Change::Selected => "life-refresh",
                    };
                    if visible {
                        self.show_life_records();
                        if !self.dock.open() {
                            cx.focus(target);
                        }
                    } else {
                        life.discard_view();
                    }
                }
                Err(message) => {
                    life.notice = message;
                    if !visible {
                        life.discard_view();
                    } else if matches!(change, Change::Add) && !self.dock.open() {
                        cx.focus(FIRST);
                    }
                }
            }
            return;
        }
        if !visible {
            return;
        }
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
                    Ok(_) => self.dock.life.notice = "Return to an idle chat and try again.".into(),
                    Err(message) => self.dock.life.notice = message,
                }
            }
            Command::Refresh if life.pending == Pending::Idle => life.load(path, cx),
            _ if !life.ready() => {}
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
            Command::Field(index, value)
                if writable && life.panel == Panel::Entries && index < INPUTS.len() =>
            {
                let fields = life
                    .drafts
                    .entry(life.kind)
                    .or_insert_with(|| vec![String::new(); INPUTS.len()]);
                fields[index] = value;
                life.notice.clear();
            }
            Command::Focus(key) if writable && life.panel == Panel::Entries => cx.focus(key),
            Command::Select(id) => life.select(id),
            Command::Save(binding, change) if writable && binding == life.binding => {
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
