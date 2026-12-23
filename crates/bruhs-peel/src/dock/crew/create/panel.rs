use super::*;
use access::Choice;
use bruhs_models::agent::AgentProvider;
use bruhs_models::num::ToIntSaturating;

pub(super) fn title(id: Key, text: Key) -> View<Action> {
    label(id, text)
        .control_style(ControlStyle {
            text: peel::TextStyle {
                size: 14,
                ..appearance::theme().heading
            },
            ..Default::default()
        })
        .height(20)
}

pub(super) fn section(fields: impl IntoIterator<Item = View<Action>>) -> View<Action> {
    let theme = appearance::theme();
    let ring = appearance::surface_ring(theme.window, 10);
    let inner = column(fields)
        .padding(12)
        .gap(10)
        .background(theme.window)
        .corner_radius(7);
    let height = inner.natural_height();
    column([inner])
        .gap(0)
        .padding(1)
        .background(ring)
        .corner_radius(8)
        .height(height.to_u16_saturating().saturating_add(2))
}

impl Profile {
    pub(super) fn permission(&mut self, choice: Choice, model: &str, protocol: u32) -> bool {
        let provider = AgentProvider::for_model(model);
        match choice {
            Choice::Level(level) if level_unavailable(level, provider).is_none() => {
                if self.access.level == level {
                    return false;
                }
                self.access.level = level;
                if level != AccessLevel::Full {
                    self.access.can_deliver = false;
                }
            }
            Choice::Send => self.access.send_as_me = !self.access.send_as_me,
            Choice::Deliver if self.access.level == AccessLevel::Full => {
                self.access.can_deliver = !self.access.can_deliver
            }
            Choice::Computer
                if !computer_switch_off(self.access.level, provider, Some(protocol)) =>
            {
                self.computer = !self.computer
            }
            _ => return false,
        }
        true
    }

    fn permissions(&self, f: &Form, protocol: u32, narrow: bool) -> View<Action> {
        let theme = appearance::theme();
        let controls = appearance::controls();
        let provider = AgentProvider::for_model(&f.model);
        let current = self.access.level;
        let level = |key, level: AccessLevel| {
            let allowed = level_unavailable(level, provider).is_none();
            let selected = current == level;
            button(
                key,
                level.label(),
                change(Change::Permission(Choice::Level(level))),
            )
            .control_style(ControlStyle {
                centered: true,
                text: theme.body,
                ..Default::default()
            })
            .background(if selected {
                theme.selection
            } else {
                theme.surface
            })
            .corner_radius(6)
            .toggled(selected)
            .enabled(allowed)
            .height(28)
        };
        let choices = row([
            level("crew-profile-read", AccessLevel::ReadOnly),
            level("crew-profile-ask", AccessLevel::Ask),
            level("crew-profile-full", AccessLevel::Full),
        ])
        .gap(2)
        .padding(2)
        .height(32)
        .center_items()
        .background(theme.surface)
        .corner_radius(8);
        let switch = |key, name, value, enabled, choice| {
            controls.switch(
                key,
                name,
                (value, enabled),
                change(Change::Permission(choice)),
                theme.window,
                theme.surface,
            )
        };
        let line = |id, name, control| {
            row([
                label(id, name).control_style(ControlStyle {
                    text: theme.body,
                    ..Default::default()
                }),
                control,
            ])
            .gap(10)
            .height(24)
            .center_items()
        };
        let computer_block = computer_switch_reason(current, provider, Some(protocol), false);
        let mut content = vec![title("crew-what", "What it may do"), choices];
        if let Some(reason) = level_unavailable(AccessLevel::Ask, provider) {
            content.push(wrapped(
                "crew-level-reason",
                reason,
                if narrow { 60 } else { 36 },
            ));
        }
        content.extend([
            line(
                "crew-profile-send-title",
                "Send as me",
                switch(
                    "crew-profile-send",
                    "Send as me",
                    self.access.send_as_me,
                    true,
                    Choice::Send,
                ),
            ),
            wrapped(
                "crew-profile-send-note",
                SEND_AS_ME_HINT,
                if narrow { 92 } else { 54 },
            ),
            line(
                "crew-profile-deliver-title",
                "Can deliver",
                switch(
                    "crew-profile-deliver",
                    "Can deliver",
                    self.access.can_deliver,
                    current == AccessLevel::Full,
                    Choice::Deliver,
                ),
            ),
            wrapped(
                "crew-profile-deliver-note",
                access::DELIVERY,
                if narrow { 92 } else { 54 },
            ),
            line(
                "crew-profile-computer-title",
                "Computer",
                switch(
                    "crew-profile-computer",
                    "Computer",
                    self.computer,
                    computer_block.is_none(),
                    Choice::Computer,
                ),
            ),
            wrapped(
                "crew-profile-computer-note",
                access::BROWSER,
                if narrow { 108 } else { 54 },
            ),
        ]);
        if let Some(reason) = computer_block {
            content.push(wrapped(
                "crew-profile-computer-block",
                reason,
                if narrow { 54 } else { 36 },
            ));
        }
        section(content)
    }

    pub(in crate::dock::crew) fn panel(&self, crew: &Crew, f: &Form, narrow: bool) -> View<Action> {
        let theme = appearance::theme();
        let field = || ControlStyle {
            fill: Some(appearance::surface_ring(theme.window, 6)),
            ..appearance::outline(&theme, theme.window)
        };
        let submit = edit(Edit::Review(Intent::Save));
        let who = section([
            title("crew-identity", "Who it is"),
            title("crew-label", "Name"),
            peel::input("crew-name", "", &f.fields.name, |s| edit(Edit::Name(s)))
                .height(32)
                .on_submit(submit.clone())
                .control_style(ControlStyle {
                    accessibility_label: Some("Name".into()),
                    ..field()
                }),
            title("crew-job-label", "Job"),
            peel::editor(
                "crew-job",
                "What this bruh does",
                crew.rev,
                &f.instructions,
                |s| edit(Edit::Instructions(s)),
            )
            .height(118)
            .control_style(ControlStyle {
                accessibility_label: Some("Job".into()),
                text_padding: Some((10, 8)),
                ..field()
            }),
        ]);
        let chooser = |id, name, picker| {
            let h = if self.open == Some(picker) { 186 } else { 32 };
            column([title(id, name), self.picker(picker, f)])
                .gap(4)
                .height(h + 24)
        };
        let pair = [
            chooser("crew-model-label", "Model", Picker::Model),
            chooser("crew-effort-label", "Effort", Picker::Effort),
        ];
        let wide = self.open.is_some();
        let controls = if narrow {
            column(pair).gap(10).height(if wide { 276 } else { 122 })
        } else {
            row(pair).gap(12).height(if wide { 210 } else { 56 })
        };
        let mut parts = vec![
            who,
            section([title("crew-how", "How it runs"), controls]),
            self.permissions(f, crew.snapshot.protocol, narrow),
            self.vault_section(&f.model, narrow),
            self.plugins_section(&f.model, narrow),
            section([title("crew-face-label", "Face"), self.face_editor(narrow)]),
        ];
        if let Some(message) = &crew.dialog_error {
            parts.push(wrapped("crew-dialog-error", message, 48));
        }
        parts.push(
            row([
                button("crew-review", "Review", submit)
                    .enabled(f.dirty && !self.saving_plugin())
                    .width(96)
                    .height(32)
                    .background(theme.selection)
                    .corner_radius(8),
                button("crew-cancel", "Cancel", edit(Edit::Cancel))
                    .width(90)
                    .height(32),
                spacer(),
            ])
            .gap(8)
            .height(34),
        );
        let body = column(parts).gap(16).padding_xy(0, 6);
        let height = body.natural_height().to_u16_saturating();
        let body = if narrow {
            body
        } else {
            column([row([spacer(), body.width(720), spacer()])
                .gap(0)
                .height(height)])
        };
        body.scroll_y_fit("crew-profile-scroll")
            .scroll_label("Bruh settings")
    }
}

pub(super) fn wrapped(id: Key, text: &str, height: u16) -> View<Action> {
    label(id, text)
        .control_style(ControlStyle {
            text: appearance::theme().secondary,
            wrap_label: true,
            ..Default::default()
        })
        .height(height)
}
