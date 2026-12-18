use super::render::{button, label};
use super::*;
use bruhs_models::agent::AgentProvider;
use bruhs_models::logic::app_link::{PromptDestination, PromptLink, PromptModel, PromptRepository};
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Removal {
    Forget,
    Revoke,
}
pub(super) struct Linked {
    link: PromptLink,
    pub(super) from_new_thread: bool,
    pub(super) first_message: Option<String>,
    pub(super) project: Option<MobileProject>,
    id: Option<Uuid>,
    pub(super) state: Option<MobileLinkStatus>,
}
impl Linked {
    pub(super) fn new(link: PromptLink) -> Self {
        Self {
            link,
            from_new_thread: false,
            first_message: None,
            project: None,
            id: None,
            state: None,
        }
    }
    pub(super) fn new_thread(
        repository: Option<PromptRepository>,
        agent: Option<AgentProvider>,
        id: Option<String>,
    ) -> Self {
        let model = agent.map(|agent| PromptModel {
            provider: Some(agent.as_str().into()),
            id,
        });
        let link = PromptLink {
            destination: PromptDestination::New { repository, model },
            prompt: None,
        };
        Self {
            from_new_thread: true,
            ..Self::new(link)
        }
    }
    pub(super) fn reset_host(&mut self) {
        self.id = None;
        self.state = None;
        self.first_message = None;
    }
    pub(super) fn new_thread_ready(&self) -> Option<String> {
        match &self.state {
            Some(MobileLinkStatus::Ready {
                thread_id,
                model_fallback: false,
                ..
            }) if self.from_new_thread => Some(thread_id.clone()),
            _ => None,
        }
    }
    pub(super) fn initial_prompt(&self, id: &str) -> Option<(&str, bool)> {
        let MobileLinkStatus::Ready {
            thread_id,
            model_fallback,
            without_project,
            ..
        } = self.state.as_ref()?
        else {
            return None;
        };
        if !self.from_new_thread || thread_id != id {
            return None;
        }
        Some((
            self.first_message.as_deref()?,
            !model_fallback && !without_project,
        ))
    }
    pub(super) fn poll_id(&self) -> Option<Uuid> {
        if matches!(self.state, Some(MobileLinkStatus::Preparing)) {
            self.id
        } else {
            None
        }
    }
    pub(super) fn receipt(&mut self, cmd: &MobileCommand, r: &MobileCommandReceipt) {
        match &cmd.action {
            MobileAction::OpenLinkedDraft { target } if target == &self.target() => {
                self.id = Some(cmd.id)
            }
            MobileAction::ContinueLinkedDraft { link_id, .. } if Some(*link_id) == self.id => {}
            _ => return,
        }
        self.state = Some(match &r.outcome {
            MobileCommandOutcome::Pending => return,
            MobileCommandOutcome::Accepted { .. } => MobileLinkStatus::Preparing,
            _ => MobileLinkStatus::Failed {
                message: delivery::delivery_status(r)
                    .unwrap_or("The draft could not be opened.")
                    .to_owned(),
            },
        });
    }
    pub(super) fn target(&self) -> MobileLinkTarget {
        let mut target = MobileLinkTarget {
            project_id: self.project.as_ref().map(|p| p.id),
            repository: None,
            provider: None,
            model: None,
            pull_request: None,
        };
        match &self.link.destination {
            PromptDestination::New { repository, model } => {
                target.repository = repository.as_ref().map(|r| r.slug());
                if let Some(m) = model {
                    target.provider = m.provider.clone();
                    target.model = m.id.clone();
                }
            }
            PromptDestination::PullRequest(pr) => {
                target.pull_request = Some(format!("{}#{}", pr.repository.slug(), pr.number))
            }
            PromptDestination::Thread(_) => {}
        }
        target
    }
}
impl Companion {
    pub(super) fn link_page(&self, mut pane: Div, cx: &Context<'_, Self>) -> Div {
        let Some(link) = &self.linked else {
            return pane;
        };
        if let Some(p) = &link.link.prompt {
            pane = pane.child(label("linked-text", p.text.clone()));
            if p.removed_hidden_characters {
                pane = pane.child("Hidden characters were removed.");
            }
        }
        let target = link.target();
        if link.from_new_thread
            && link
                .state
                .as_ref()
                .is_none_or(|s| matches!(s, MobileLinkStatus::Preparing))
            && (self.pending.is_some() || link.state.is_some())
        {
            return pane.child(
                div()
                    .py_6()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_3()
                    .child(super::tools::glyph(
                        bruhs_ui::icons::LOADER,
                        26.,
                        theme::persimmon_400(),
                    ))
                    .child(label("preparing", "Creating thread…")),
            );
        }
        if let Some(h) = &self.selected {
            pane = pane.child(label("linked-host", h.origin.clone()));
        }
        for value in [
            link.project.as_ref().map(|p| &p.name),
            target.repository.as_ref(),
            target.pull_request.as_ref(),
            target.provider.as_ref(),
            target.model.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            pane = pane.child(value.clone());
        }
        if self
            .selected
            .as_ref()
            .is_some_and(|h| h.authority != Authority::Desktop)
        {
            return pane
                .child(label(
                    "desktop-required",
                    "This draft needs a desktop connection.",
                ))
                .child(button("Choose computer", true, true, cx, |s, w, cx| {
                    s.select(None, w, cx)
                }));
        }
        let ready = match (&link.link.destination, &link.state) {
            (PromptDestination::Thread(id), _) => Some(id),
            (_, Some(MobileLinkStatus::Ready { thread_id, .. })) => Some(thread_id),
            _ => None,
        };
        if let Some(id) = ready {
            if let Some(MobileLinkStatus::Ready {
                model_fallback: true,
                model,
                ..
            }) = &link.state
            {
                pane = pane.child(super::render::feedback(
                    "model-fallback",
                    BannerTone::Warning,
                    format!("The requested model is unavailable. This thread uses {model}. Open it to continue or go back."),
                ));
            }
            let id = id.clone();
            let prompt = link.link.prompt.as_ref().map(|p| p.text.clone());
            let occupied = self.drafts.get(&id).is_some_and(|d| !d.is_empty());
            let action = if link.from_new_thread {
                "Open thread"
            } else if occupied {
                "Append to saved draft"
            } else {
                "Open draft"
            };
            let expected_host = self.selected.as_ref().map(|h| h.id);
            return pane.child(button(action, true, self.online, cx, move |s, _, cx| {
                let Some(client) = s.client() else { return };
                let host = client.host().clone();
                if host.authority != Authority::Desktop
                    || Some(host.id) != expected_host
                    || !s.online
                {
                    return;
                }
                let id = id.clone();
                let prompt = prompt.clone();
                s.cancel();
                s.run(
                    cx,
                    async move { client.thread(&id, None).await },
                    move |s, snapshot, w, cx| {
                        if let Some(text) = prompt {
                            let mut drafts = s.drafts.clone();
                            let entry = drafts.entry(snapshot.thread.id.clone()).or_default();
                            if !entry.is_empty() {
                                entry.push('\n');
                            }
                            entry.push_str(&text);
                            if let Err(e) = s.vault.save_drafts(&host, &drafts) {
                                s.status = Some((BannerTone::Error, e.message));
                                return;
                            }
                            s.drafts = drafts;
                        }
                        s.show_thread(snapshot, w, cx);
                    },
                );
            }));
        }
        let enabled = self.allowed(MobileScope::LinkedDrafts);
        match &link.state {
            None => pane.child(button(
                "Prepare on computer",
                true,
                enabled,
                cx,
                move |s, _, cx| {
                    s.send(
                        MobileAction::OpenLinkedDraft {
                            target: target.clone(),
                        },
                        cx,
                    )
                },
            )),
            Some(MobileLinkStatus::Preparing) => pane.child(super::render::feedback(
                "preparing",
                BannerTone::Info,
                "Preparing on the computer…",
            )),
            Some(MobileLinkStatus::Failed { message }) => pane.child(super::render::feedback(
                "link-error",
                BannerTone::Error,
                message.clone(),
            )),
            Some(MobileLinkStatus::Ready { .. }) => pane,
            Some(state) => {
                let Some(id) = link.id else { return pane };
                let (message, choice, title) = match state {
                    MobileLinkStatus::MissingRepository { repository, .. } => (
                        format!("{repository} is missing from the computer."),
                        MobileLinkChoice::Clone,
                        "Clone repository",
                    ),
                    MobileLinkStatus::Checkout { project, .. } => (
                        format!("Check out the pull request in {project}?"),
                        MobileLinkChoice::Checkout,
                        "Check out pull request",
                    ),
                    _ => return pane,
                };
                pane = pane.child(message);
                for (title, choice) in [
                    (title, choice),
                    ("Continue without project", MobileLinkChoice::WithoutProject),
                ] {
                    pane = pane.child(button(title, false, enabled, cx, move |s, _, cx| {
                        s.send(
                            MobileAction::ContinueLinkedDraft {
                                link_id: id,
                                choice,
                            },
                            cx,
                        )
                    }));
                }
                pane
            }
        }
    }
    pub(super) fn access_page(&self, mut pane: Div, cx: &Context<'_, Self>) -> Div {
        let Some(host) = self.selected.as_ref() else {
            return pane;
        };
        use bruhs_ui::{
            icons,
            phone::{permission, OPTIONAL_SCOPES},
            zoom::px as scaled,
        };
        let desktop = host.authority == Authority::Desktop;
        let status = if self.expired {
            "Pairing expired or revoked"
        } else if self.online {
            "Connected"
        } else {
            "Offline"
        };
        let color = if self.online {
            theme::pandan_300()
        } else {
            theme::durian_300()
        };
        use super::tools::glyph;
        let title = super::navigation::host_title(host);
        let identity = div()
            .flex()
            .items_center()
            .gap_3()
            .w_full()
            .child(
                div()
                    .size(px(theme::TOUCH_TARGET_PT))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(scaled(bruhs_ui::button::WEB_BUTTON_RADIUS_PX))
                    .bg(theme::fill())
                    .child(glyph(
                        if desktop {
                            icons::MONITOR
                        } else {
                            icons::SERVER
                        },
                        theme::ICON_PX,
                        theme::rambutan_300(),
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_size(scaled(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_ellipsis()
                            .child(title.to_owned()),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .items_center()
                            .text_color(theme::rambutan_300())
                            .text_size(scaled(theme::APP_UI_TEXT_SIZE_PX))
                            .child(div().size(px(7.)).flex_none().rounded_full().bg(color))
                            .child(label("host-status", status)),
                    ),
            )
            .when(self.has_dock(), |row| {
                row.child(glyph(
                    icons::CHEVRON_RIGHT,
                    theme::ICON_PX,
                    theme::rambutan_400(),
                ))
            });
        let mut computer = bruhs_ui::card::card(bruhs_ui::card::CardVariant::Subtle)
            .flex()
            .flex_col()
            .p_1()
            .p_3()
            .gap_2();
        if self.has_dock() {
            let switch = web_button(
                "switch-computer",
                WebButtonVariant::Ghost,
                WebButtonSize::Default,
                ButtonState::Enabled,
            )
            .aria_label(format!("Switch computer, {title}, {status}"))
            .w_full()
            .p_0()
            .h_auto()
            .min_h(px(theme::TOUCH_TARGET_PT))
            .child(identity);
            computer = computer.child(super::render::activate_control(
                switch,
                true,
                cx,
                |s, w, cx| s.select(None, w, cx),
            ));
        } else {
            computer = computer.child(identity);
        }
        computer = computer.child(
            div()
                .text_size(scaled(theme::APP_SMALL_TEXT_SIZE_PX))
                .text_color(theme::rambutan_400())
                .child(label("host-origin", host.origin.clone())),
        );
        if let Some(session) = &self.session {
            let expiry = bruhs_models::agent_extensions::quota_countdown(
                session.device.expires_at_ms / 1000,
                now_ms() / 1000,
            );
            computer = computer.child(
                div()
                    .border_t_1()
                    .border_color(theme::longan_800())
                    .pt_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(scaled(theme::APP_UI_TEXT_SIZE_PX))
                    .text_color(theme::rambutan_300())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_ellipsis()
                            .child(session.device.name.clone()),
                    )
                    .child(label("expires", format!("Expires {expiry}"))),
            );
        }
        pane = pane.child(computer);
        if let Some(session) = &self.session {
            let mut permissions = bruhs_ui::card::card(bruhs_ui::card::CardVariant::Subtle)
                .flex()
                .flex_col()
                .p_1()
                .px_3();
            for scope in std::iter::once(MobileScope::Read).chain(OPTIONAL_SCOPES) {
                let allowed = session.device.scopes.contains(&scope);
                let name = permission(scope);
                let short_name = match scope {
                    MobileScope::Prompt => "Send messages and change models",
                    MobileScope::Approve => "Review tool requests",
                    MobileScope::Diff => "View project files",
                    MobileScope::LinkedDrafts => "Create threads and drafts",
                    _ => name,
                };
                let color = if allowed {
                    theme::rambutan_100()
                } else {
                    theme::rambutan_400()
                };
                let icon = match scope {
                    MobileScope::Read | MobileScope::Terminal => icons::EYE,
                    MobileScope::TerminalInput => icons::SHIELD_CHECK,
                    MobileScope::Prompt => icons::SEND,
                    MobileScope::Approve => icons::SHIELD_CHECK,
                    MobileScope::Diff => icons::FILE_DIFF,
                    MobileScope::LinkedDrafts => icons::FILE_PLUS,
                    MobileScope::Usage => icons::GAUGE,
                };
                permissions = permissions.child(
                    div()
                        .flex()
                        .gap_3()
                        .items_center()
                        .min_h(px(theme::TOUCH_TARGET_PT))
                        .py_2()
                        .when(scope != MobileScope::Read, |row| {
                            row.border_t_1().border_color(theme::hairline())
                        })
                        .child(
                            svg()
                                .path(icon)
                                .size(px(theme::ICON_PX))
                                .flex_none()
                                .text_color(theme::rambutan_400()),
                        )
                        .child(
                            div()
                                .id(name)
                                .role(Role::Label)
                                .min_w_0()
                                .flex_1()
                                .text_size(scaled(theme::APP_UI_TEXT_SIZE_PX))
                                .text_color(color)
                                .aria_label(format!(
                                    "{name}, {}",
                                    if allowed { "allowed" } else { "not allowed" }
                                ))
                                .child(short_name),
                        )
                        .child(
                            svg()
                                .path(if allowed {
                                    icons::CHECK
                                } else {
                                    icons::LOCK_KEYHOLE
                                })
                                .size(px(theme::ICON_PX))
                                .flex_none()
                                .text_color(if allowed { theme::pandan_300() } else { color }),
                        ),
                );
            }
            let hint =
                "Change permissions by pairing again from Sharing & access on your computer.";
            pane = pane
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(super::render::section("scopes", "Phone permissions"))
                        .child(
                            div()
                                .text_color(theme::rambutan_400())
                                .text_size(scaled(theme::APP_UI_TEXT_SIZE_PX))
                                .child(format!(
                                    "{} of {}",
                                    session.device.scopes.len(),
                                    OPTIONAL_SCOPES.len() + 1
                                )),
                        ),
                )
                .child(permissions)
                .child(
                    div()
                        .text_size(scaled(theme::APP_UI_TEXT_SIZE_PX))
                        .line_height(relative(1.5))
                        .text_color(theme::rambutan_400())
                        .child(label("access-hint", hint)),
                );
        }
        pane = pane.child(super::render::section("manage-pairing", "Connection"));
        if let Some(action) = self.removal {
            let revoke = action == Removal::Revoke;
            let enabled = !revoke || self.online;
            let title = if revoke {
                "Revoke access"
            } else {
                "Forget connection"
            };
            let confirm = web_button(
                "confirm-remove",
                WebButtonVariant::SoftDanger,
                WebButtonSize::Default,
                ButtonState::disabled_if(!enabled),
            )
            .aria_label(title)
            .min_h(px(theme::TOUCH_TARGET_PT))
            .h_auto()
            .child(title);
            let hint = if revoke {
                "End access on this computer and remove it from this phone? You’ll need to pair again."
            } else {
                "Remove this connection and its saved data from this phone? Access on the computer won’t change."
            };
            return pane
                .child(label("remove-hint", hint))
                .child(super::render::activate_control(
                    confirm,
                    enabled,
                    cx,
                    move |s, w, cx| {
                        s.removal = None;
                        if revoke {
                            let Some(c) = s.client() else { return };
                            s.cancel();
                            s.run(cx, async move { c.disconnect().await }, |s, (), w, cx| {
                                s.forget(w, cx)
                            });
                        } else {
                            s.forget(w, cx);
                        }
                    },
                ))
                .child(button("Cancel", false, true, cx, |s, _, cx| {
                    s.removal = None;
                    cx.notify();
                }));
        }
        let mut manage = bruhs_ui::card::card(bruhs_ui::card::CardVariant::Subtle)
            .flex()
            .flex_col()
            .p_1();
        for (action, name, icon) in [
            (Removal::Revoke, "Revoke this pairing", icons::SHIELD_CHECK),
            (Removal::Forget, "Forget on this phone", icons::CLOSE),
        ] {
            let revoke = action == Removal::Revoke;
            if revoke && (!desktop || self.expired) {
                continue;
            }
            let enabled = !revoke || self.online;
            let control = web_button(
                name,
                WebButtonVariant::Ghost,
                WebButtonSize::Default,
                ButtonState::disabled_if(!enabled),
            )
            .aria_label(name)
            .text_color(theme::lychee_300())
            .min_h(px(theme::TOUCH_TARGET_PT))
            .gap_3()
            .justify_start()
            .child(
                svg()
                    .path(icon)
                    .size(px(theme::ICON_PX))
                    .flex_none()
                    .text_color(theme::rambutan_400()),
            )
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .text_size(scaled(theme::APP_UI_TEXT_SIZE_PX))
                    .child(name),
            )
            .child(
                svg()
                    .path(icons::CHEVRON_RIGHT)
                    .size(px(theme::ICON_PX))
                    .flex_none()
                    .text_color(theme::rambutan_400()),
            );
            manage = manage.child(super::render::activate_control(
                control,
                enabled,
                cx,
                move |s, _, cx| {
                    s.removal = Some(action);
                    cx.notify();
                },
            ));
        }
        pane.child(manage)
    }
    fn forget(&mut self, w: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(h) = &self.selected else { return };
        let result = self.vault.remove_host(h.id);
        self.select(None, w, cx);
        match self.vault.hosts() {
            Ok(hosts) => self.hosts = hosts,
            Err(e) => {
                self.hosts.clear();
                self.status = Some((BannerTone::Error, e.message));
            }
        }
        if let Err(e) = result {
            self.status = Some((BannerTone::Error, e.message));
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{AgentProvider, Linked, MobileLinkStatus, PromptDestination};

    #[test]
    fn new_thread_sends_the_project_identifier_and_exact_model() {
        let mut link = Linked::new_thread(None, Some(AgentProvider::Codex), Some("gpt-5.4".into()));
        let id = super::Uuid::new_v4();
        link.project = Some(super::MobileProject {
            existing_only: false,
            current: false,
            branch: None,
            id,
            name: "Desktop project".into(),
        });
        let target = link.target();
        assert_eq!(target.project_id, Some(id));
        assert_eq!(target.model.as_deref(), Some("gpt-5.4"));
        assert!(target.repository.is_none());
        assert_eq!(target.provider.as_deref(), Some("codex"));
    }

    #[test]
    fn new_thread_first_prompt_is_bound_to_the_confirmed_target() {
        let mut link = Linked::new_thread(None, Some(AgentProvider::Codex), None);
        link.first_message = Some("First prompt".into());
        assert_eq!(link.initial_prompt("created"), None);
        for (model_fallback, without_project, send) in [
            (false, false, true),
            (true, false, false),
            (false, true, false),
        ] {
            link.state = Some(MobileLinkStatus::Ready {
                thread_id: "created".into(),
                model: "test".into(),
                model_fallback,
                without_project,
            });
            assert_eq!(link.initial_prompt("other"), None);
            assert_eq!(link.initial_prompt("created"), Some(("First prompt", send)));
        }
        link.reset_host();
        assert!(link.first_message.is_none());
    }
    #[test]
    fn new_thread_routes_to_selected_provider_and_stops_on_fallback() {
        let mut link = Linked::new_thread(None, Some(AgentProvider::Codex), None);
        let target = link.target();
        assert_eq!(target.provider.as_deref(), Some("codex"));
        let PromptDestination::New {
            model: Some(request),
            ..
        } = target.destination().unwrap()
        else {
            panic!("missing agent choice");
        };
        let cursor = (AgentProvider::Cursor, "cursor/default");
        assert_eq!(
            request.resolve([cursor, (AgentProvider::Codex, "gpt-5.4")]),
            (Some("gpt-5.4"), true)
        );
        assert_eq!(request.resolve([cursor]), (None, false));
        for model_fallback in [true, false] {
            link.state = Some(MobileLinkStatus::Ready {
                thread_id: "test".into(),
                model: if model_fallback {
                    "cursor/default"
                } else {
                    "gpt-5.4"
                }
                .into(),
                model_fallback,
                without_project: true,
            });
            assert_eq!(
                link.new_thread_ready().as_deref(),
                (!model_fallback).then_some("test")
            );
        }
        assert!(Linked::new_thread(None, None, None)
            .target()
            .provider
            .is_none());
    }
}
