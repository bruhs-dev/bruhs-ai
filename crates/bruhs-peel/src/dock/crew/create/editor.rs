use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Picker {
    Role,
    Model,
    Effort,
}

impl Picker {
    pub(super) fn keys(self) -> (Key, Key, Key) {
        match self {
            Self::Role => ("crew-role", "crew-role-list", "Start from role"),
            Self::Model => ("crew-model", "crew-model-list", "Model"),
            Self::Effort => ("crew-effort", "crew-effort-list", "Effort"),
        }
    }
}

impl Profile {
    pub(super) fn picker(&self, picker: Picker, f: &Form) -> View<Action> {
        let (button_key, list_key, title) = picker.keys();
        let (selected, index) = match picker {
            Picker::Role => (
                self.role
                    .and_then(|i| self.roles.get(i))
                    .map_or("None", |r| r.name.as_str()),
                self.role.map_or(0, |i| i + 1),
            ),
            Picker::Effort => (
                self.effort.as_deref().unwrap_or("Default"),
                CLAUDE_EFFORTS
                    .iter()
                    .position(|&e| Some(e) == self.effort.as_deref())
                    .map_or(0, |i| i + 1),
            ),
            Picker::Model => (
                if f.model.is_empty() {
                    "Choose a model"
                } else {
                    f.model.as_str()
                },
                f.choices
                    .iter()
                    .position(|v| v == &f.model)
                    .unwrap_or_default(),
            ),
        };
        let open = self.open == Some(picker);
        let summary = picker == Picker::Model && f.new;
        let name = if summary {
            let effort = self
                .effort
                .as_ref()
                .map_or_else(String::new, |v| format!("   Effort: {v}"));
            format!("Model: {selected}{effort}")
        } else if picker == Picker::Role || !f.new {
            selected.to_owned()
        } else {
            format!("{title}   {selected}")
        };
        let toggle = change(Change::Expand((!open).then_some(picker)));
        let surface = if f.new {
            surface()
        } else {
            appearance::theme().window
        };
        let btn = if summary {
            button(button_key, name, toggle)
                .control_style(ControlStyle {
                    text: appearance::theme().secondary,
                    leading: true,
                    ..Default::default()
                })
                .height(24)
        } else {
            button(button_key, name, toggle)
                .control_style(ControlStyle {
                    leading: true,
                    trailing_caption: Some((
                        if open { "⌃" } else { "⌄" }.into(),
                        appearance::theme().secondary,
                    )),
                    ..appearance::outline(&appearance::theme(), surface)
                })
                .background(appearance::surface_ring(surface, if f.new { 5 } else { 6 }))
                .corner_radius(8)
                .height(32)
        }
        .enabled(picker != Picker::Model || !f.choices.is_empty())
        .expanded(open)
        .accessibility(format!("{title}, {selected}"));
        if !open {
            return btn;
        }
        let rows = match picker {
            Picker::Role => Rows::new(
                std::iter::once(Item::new(0, "None")).chain(
                    self.roles
                        .iter()
                        .enumerate()
                        .map(|(i, role)| Item::new(i as u64 + 1, role.name.as_str())),
                ),
            ),
            Picker::Effort => Rows::new(
                std::iter::once("Default")
                    .chain(CLAUDE_EFFORTS)
                    .enumerate()
                    .map(|(i, level)| Item::new(i as u64, level)),
            ),
            Picker::Model => Rows::new(
                f.choices
                    .iter()
                    .enumerate()
                    .map(|(i, model)| Item::new(i as u64, model.as_str())),
            ),
        }
        .expect("unique choice positions");
        let choose: fn(u64) -> Action = match picker {
            Picker::Role => |i| change(Change::Role(i)),
            Picker::Model => |i| change(Change::Model(i)),
            Picker::Effort => |i| change(Change::Effort(i)),
        };
        let list = list_box(list_key, title, rows, choose)
            .initial_selection(index as u64)
            .active_row(index as u64)
            .height(150);
        column([btn, list])
            .gap(4)
            .height(if summary { 178 } else { 186 })
    }

    pub(in crate::dock::crew) fn settings_review(
        &self,
        crew: &Crew,
        f: &Form,
        name: String,
    ) -> Result<Review, &'static str> {
        let gone = "This bruh was removed.";
        let agent = crew.agent().filter(|a| a.id == f.id).ok_or(gone)?;
        let state = crew.bruh().ok_or(gone)?;
        let mut settings = current_settings(&crew.snapshot, &f.id).ok_or(gone)?;
        if f.model != agent.model {
            if !f.choices.contains(&f.model) {
                return Err("Choose an available model.");
            }
            if clamp_level(settings.access.level, &f.model) != settings.access.level {
                return Err("Switch to Read only in Access before choosing this model.");
            }
        }
        if self.access.can_deliver && self.access.level != AccessLevel::Full {
            return Err("Delivery requires Full access.");
        }
        let provider = bruhs_models::agent::AgentProvider::for_model(&f.model);
        if self.access != state.access {
            if let Some(reason) = level_unavailable(self.access.level, provider) {
                return Err(reason);
            }
        }
        if self.computer != state.computer
            && computer_switch_off(self.access.level, provider, Some(crew.snapshot.protocol))
        {
            return Err("Choose a compatible model and access level before changing Computer.");
        }
        settings.access.clone_from(&self.access);
        settings.computer = self.computer;
        settings.name.clone_from(&name);
        settings.instructions.clone_from(&f.instructions);
        settings.model.clone_from(&f.model);
        settings.look.clone_from(&self.look);
        settings.effort.clone_from(&self.effort);
        let vault_summary = self.review_grants(&mut settings)?;
        let mut commands =
            settings_commands_for(Some(crew.snapshot.protocol), agent, state, &settings)
                .into_iter();
        let first = commands.next().ok_or("Nothing changed.")?;
        let mut review = Review::new(
            "Save bruh",
            format!(
                "{name}\n{}\n{}\nEffort · {}\nAccess · {}\nFace · {} · {} · {}{vault_summary}\n\nJob\n{}",
                f.model,
                if f.project.is_empty() {
                    "Private folder"
                } else {
                    &f.project
                },
                self.effort.as_deref().unwrap_or("Default"),
                format_args!(
                    "{}\n{}",
                    self.access.level.label(),
                    access::describe(&self.access, self.computer, provider)
                ),
                self.look.look.label(),
                self.look.face.label(),
                self.look.mouth.label(),
                f.instructions
            ),
            first,
        );
        for next in commands {
            let mut expected = settings.clone();
            expected.vault.clone_from(&state.vault);
            expected.computer = state.computer;
            match &next {
                ReactiveCommand::SetBruh { .. } => {
                    expected.look.clone_from(&state.look);
                    expected.access.clone_from(&state.access);
                    expected.effort.clone_from(&state.effort);
                }
                ReactiveCommand::SetComputer { .. } => {}
                ReactiveCommand::SetVault { .. } => expected.computer = settings.computer,
                _ => return Err("Refresh before saving these changes."),
            }
            review.follow_up.push((expected, next));
        }
        Ok(review)
    }
}
