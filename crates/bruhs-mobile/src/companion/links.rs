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
    id: Option<Uuid>,
    pub(super) state: Option<MobileLinkStatus>,
}
impl Linked {
    pub(super) fn new(link: PromptLink) -> Self {
        Self {
            link,
            from_new_thread: false,
            id: None,
            state: None,
        }
    }
    pub(super) fn new_thread(
        repository: Option<PromptRepository>,
        agent: Option<AgentProvider>,
    ) -> Self {
        let model = agent.map(|agent| PromptModel {
            provider: Some(agent.as_str().into()),
            id: None,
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
                    format!("The requested agent is unavailable. This thread uses {model}. Open it to continue or go back."),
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
                        let id = snapshot.thread.id.clone();
                        if let Some(text) = prompt {
                            let mut drafts = s.drafts.clone();
                            let entry = drafts.entry(id.clone()).or_default();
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
                        s.draft
                            .set_value(s.drafts.get(&id).cloned().unwrap_or_default(), w, cx);
                        s.message_actions = None;
                        s.transcript = ScrollHandle::new();
                        s.transcript.scroll_to_bottom();
                        s.thread = Some(snapshot);
                        s.linked = None;
                        s.status = None;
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
        pane = pane.child(
            div()
                .flex()
                .flex_col()
                .rounded(px(16.))
                .bg(theme::longan_900())
                .p_4()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .gap_3()
                        .items_center()
                        .child(
                            div()
                                .size(px(44.))
                                .flex_none()
                                .flex()
                                .justify_center()
                                .items_center()
                                .rounded(px(12.))
                                .bg(theme::fill())
                                .child(
                                    svg()
                                        .path(if desktop {
                                            icons::MONITOR
                                        } else {
                                            icons::SERVER
                                        })
                                        .size(px(22.))
                                        .text_color(theme::rambutan_300()),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .child(
                                    div()
                                        .text_size(scaled(16.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(super::navigation::host_title(host).to_owned()),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .text_size(scaled(13.))
                                        .text_color(theme::rambutan_300())
                                        .child(
                                            div().size(px(7.)).flex_none().rounded_full().bg(color),
                                        )
                                        .child(label("host-status", status)),
                                ),
                        ),
                )
                .child(
                    div()
                        .text_size(scaled(13.))
                        .text_color(theme::rambutan_400())
                        .child(label("host-origin", host.origin.clone())),
                ),
        );
        if let Some(session) = &self.session {
            let mut permissions = div()
                .flex()
                .flex_col()
                .rounded(px(14.))
                .bg(theme::longan_900())
                .px_3();
            for scope in std::iter::once(MobileScope::Read).chain(OPTIONAL_SCOPES) {
                let allowed = session.device.scopes.contains(&scope);
                let name = permission(scope);
                let color = if allowed {
                    theme::rambutan_100()
                } else {
                    theme::rambutan_400()
                };
                let icon = match scope {
                    MobileScope::Read => icons::EYE,
                    MobileScope::Prompt => icons::SEND,
                    MobileScope::Approve => icons::SHIELD_CHECK,
                    MobileScope::Diff => icons::FILE_DIFF,
                    MobileScope::LinkedDrafts => icons::FILE_PLUS,
                };
                permissions = permissions.child(
                    div()
                        .flex()
                        .gap_3()
                        .items_center()
                        .min_h(px(44.))
                        .py_2()
                        .when(scope != MobileScope::Read, |row| {
                            row.border_t_1().border_color(theme::longan_800())
                        })
                        .child(
                            svg()
                                .path(icon)
                                .size(px(17.))
                                .flex_none()
                                .text_color(theme::rambutan_400()),
                        )
                        .child(
                            div()
                                .id(name)
                                .role(Role::Label)
                                .min_w_0()
                                .flex_1()
                                .text_size(scaled(14.))
                                .text_color(color)
                                .aria_label(format!(
                                    "{name}, {}",
                                    if allowed { "allowed" } else { "not allowed" }
                                ))
                                .child(name),
                        )
                        .child(
                            svg()
                                .path(if allowed {
                                    icons::CHECK
                                } else {
                                    icons::LOCK_KEYHOLE
                                })
                                .size(px(16.))
                                .flex_none()
                                .text_color(if allowed { theme::pandan_300() } else { color }),
                        ),
                );
            }
            let hint = "To change access, pair again in Sharing & access on your computer.";
            pane = pane
                .child(super::render::section("scopes", "Permissions"))
                .child(permissions)
                .child(
                    div()
                        .text_size(scaled(13.))
                        .line_height(relative(1.5))
                        .text_color(theme::rambutan_400())
                        .child(label("access-hint", hint)),
                );
        }
        pane = pane.child(super::render::section(
            "manage-pairing",
            "Manage connection",
        ));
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
        let mut manage = div()
            .flex()
            .flex_col()
            .rounded(px(14.))
            .bg(theme::longan_900());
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
            .min_h(px(theme::TOUCH_TARGET_PT))
            .gap_3()
            .justify_start()
            .child(
                svg()
                    .path(icon)
                    .size(px(17.))
                    .flex_none()
                    .text_color(theme::rambutan_400()),
            )
            .child(div().min_w_0().flex_1().text_size(scaled(14.)).child(name))
            .child(
                svg()
                    .path(icons::CHEVRON_RIGHT)
                    .size(px(16.))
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
    fn new_thread_routes_to_selected_provider_and_stops_on_fallback() {
        let mut link = Linked::new_thread(None, Some(AgentProvider::Codex));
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
        assert!(Linked::new_thread(None, None).target().provider.is_none());
    }
}
