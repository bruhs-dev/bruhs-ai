use super::*;
use crate::views::workspace::automations_ui::{
    body_sm, card_title, label_sm, neutral_ring, review_instant, web_card,
};
use DesktopAction::*;

impl Review {
    fn details(&self) -> (String, Vec<(&'static str, String)>) {
        let mut fields = Vec::new();
        if let Some(change) = &self.change {
            fields.push(("Original", change.label().to_owned()));
        }
        let title = match &self.action {
            UpdateRecord {
                target_id,
                replacement,
            } => {
                fields.push(("Record ID", target_id.clone()));
                fields.extend(replacement.review_fields(review_instant));
                format!("Edit · {}", replacement.domain().label())
            }
            DeleteRecord { domain, target_id } => {
                fields.push(("Record ID", target_id.clone()));
                format!("Delete · {}", domain.label())
            }
            Complete {
                domain,
                target_id,
                completed,
            } => {
                fields.push(("Record ID", target_id.clone()));
                let verb = if !completed {
                    "Reopen"
                } else if *domain == AgentDomain::Chat {
                    "Settle"
                } else {
                    "Complete"
                };
                format!("{verb} · {}", domain.label())
            }
            StartChat { title, prompt } => {
                fields.extend([("Title", title.clone()), ("Prompt", prompt.clone())]);
                "Start a new chat in Plan mode and send to the current model".into()
            }
            SetCrewRunning { agent_id, running } => {
                fields.push(("Agent ID", agent_id.clone()));
                if *running {
                    "Resume Crew agent".into()
                } else {
                    "Stop Crew agent".into()
                }
            }
            SetNotifications { in_app } => {
                if *in_app {
                    "Enable in-app alerts".into()
                } else {
                    "Disable in-app alerts".into()
                }
            }
            OpenConnections { mail } => {
                if *mail {
                    "Open inbox connections".into()
                } else {
                    "Open Apps settings".into()
                }
            }
            TestIntegration { account_id } => {
                fields.push(("Account ID", account_id.clone()));
                "Test this connection with its provider".into()
            }
            DraftMail {
                mailbox_id,
                to,
                subject,
                body,
            } => {
                fields.extend([
                    ("Mailbox", mailbox_id.clone()),
                    ("To", to.clone()),
                    ("Subject", subject.clone()),
                    ("Body", body.clone()),
                ]);
                "Open a device draft for review in Inbox".into()
            }
        };
        (title, fields)
    }
}

fn permission_row(scope: Scope, control: &Control, cx: &Context<'_, Workspace>) -> Div {
    let options = [false, true]
        .into_iter()
        .filter(|write| *write || scope != Scope::Generation);
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .flex_1()
                .child(body_sm(scope.name(), theme::rambutan_300())),
        )
        .children(options.map(|write| {
            let enabled = control.grants.contains(&(scope, write));
            let name = if write { "Review" } else { "Read" };
            let state = if enabled { "on" } else { "off" };
            let variant = if enabled {
                WebButtonVariant::Soft
            } else {
                WebButtonVariant::Outline
            };
            web_button(
                SharedString::from(format!("mcp-{}-{name}", scope.name())),
                variant,
                WebButtonSize::Small,
                ButtonState::Enabled,
            )
            .aria_label(format!("{} {name} {state}", scope.name()))
            .child(format!("{name} {state}"))
            .on_click(cx.listener(move |w, _, _, cx| {
                let grants = &mut w.mcp_bridge.control.grants;
                if !grants.remove(&(scope, write)) {
                    grants.insert((scope, write));
                }
                cx.notify();
            }))
        }))
}

fn decisions(id: &str, r: &Review, cx: &Context<'_, Workspace>) -> Div {
    let row = div().mt_2().flex().flex_wrap().gap_2();
    let decision = id.to_owned();
    let close = id.to_owned();
    if r.state == State::Pending {
        let destructive = matches!(r.action, DeleteRecord { .. });
        let variant = if destructive {
            WebButtonVariant::Destructive
        } else {
            WebButtonVariant::Primary
        };
        let selector = format!("mcp-approve-{id}");
        let approve = web_button(
            "approve",
            variant,
            WebButtonSize::Small,
            ButtonState::Enabled,
        )
        .debug_selector(move || selector)
        .child(if destructive {
            "Approve deletion"
        } else {
            "Approve and run"
        })
        .on_click(cx.listener(move |w, _, win, cx| w.decide_action(&decision, false, win, cx)));
        let decline = web_button(
            "decline",
            WebButtonVariant::Outline,
            WebButtonSize::Small,
            ButtonState::Enabled,
        )
        .child("Decline")
        .on_click(cx.listener(move |w, _, _, cx| {
            if let Some(review) = w.mcp_bridge.control.reviews.get_mut(&close) {
                if review.state == State::Pending {
                    review.state = State::Declined;
                    review.change = None;
                }
            }
            cx.notify();
        }));
        return row.child(approve).child(decline);
    }
    if r.state == State::Running {
        return row;
    }
    let reversible = r.state == State::Applied && r.change.is_some();
    let dismiss = web_button(
        "dismiss",
        WebButtonVariant::Ghost,
        WebButtonSize::Small,
        ButtonState::Enabled,
    )
    .child(if reversible {
        "Dismiss and clear undo"
    } else {
        "Dismiss"
    })
    .on_click(cx.listener(move |w, _, _, cx| {
        if let Some(r) = w.mcp_bridge.control.reviews.get_mut(&close) {
            r.dismissed = true;
            r.change = None;
        }
        cx.notify();
    }));
    row.when(reversible, |row| {
        row.child(
            web_button(
                "undo",
                WebButtonVariant::Outline,
                WebButtonSize::Small,
                ButtonState::Enabled,
            )
            .child("Undo")
            .on_click(cx.listener(move |w, _, win, cx| w.decide_action(&decision, true, win, cx))),
        )
    })
    .child(dismiss)
}

impl Workspace {
    fn action_card(&self, id: &str, r: &Review, cx: &Context<'_, Self>) -> Stateful<Div> {
        let (title, mut fields) = r.details();
        match &r.action {
            StartChat { .. } => fields.push(("Model", self.current_model.clone())),
            DraftMail { mailbox_id, .. } => {
                if let Ok(name) = self.connected_inbox.read(cx).reviewed_mailbox(mailbox_id) {
                    fields.push(("From", name.to_owned()));
                }
            }
            SetCrewRunning { agent_id, .. } => {
                if let Some(agent) = self
                    .reactive_automations
                    .read(cx)
                    .crew()
                    .iter()
                    .find(|a| a.agent_id == *agent_id)
                {
                    fields.push(("Agent", agent.name.clone()));
                }
            }
            _ => {}
        }
        let status = match r.state {
            State::Pending => "Requested by an MCP client",
            State::Running => "Waiting for the service…",
            State::Applied if r.local && !self.save_status.is_saved() => {
                "Applied · waiting for save"
            }
            State::Applied => "Applied",
            State::Started => "Chat started",
            State::Opened => "Opened",
            State::Failed => "Action failed",
            _ => "Closed",
        };
        let details = fields.into_iter().map(|(label, value)| {
            div()
                .mt_2()
                .min_w_0()
                .child(label_sm(label, theme::rambutan_500()))
                .child(body_sm(
                    bruhs_models::secrets::review_text(&value),
                    theme::rambutan_300(),
                ))
        });
        web_card(neutral_ring())
            .id(SharedString::from(format!("review-{id}")))
            .child(label_sm(status, theme::rambutan_400()))
            .child(card_title(title))
            .when(matches!(r.state, State::Pending | State::Applied), |p| {
                p.children(details)
            })
            .when_some(r.error.clone(), |p, e| {
                p.child(
                    body_sm(e, theme::lychee_300())
                        .id("action-error")
                        .role(Role::Alert),
                )
            })
            .child(decisions(id, r, cx))
    }

    pub(in crate::views::workspace::mcp_bridge) fn control_panel(
        &self,
        cx: &Context<'_, Self>,
    ) -> Div {
        let control = &self.mcp_bridge.control;
        let count = control.grants.len();
        let title = if control.expanded {
            "Hide session permissions".to_string()
        } else {
            format!("Session permissions · {count} enabled")
        };
        let toggle = web_button(
            "mcp-session-access",
            WebButtonVariant::Ghost,
            WebButtonSize::Small,
            ButtonState::Enabled,
        )
        .child(title)
        .on_click(cx.listener(|w, _, _, cx| {
            let panel = &mut w.mcp_bridge.control;
            panel.expanded = !panel.expanded;
            cx.notify();
        }));
        let visible = control
            .reviews
            .iter()
            .filter(|(_, r)| !r.dismissed && !matches!(r.state, State::Declined | State::Undone));
        let (pending, other): (Vec<_>, Vec<_>) =
            visible.partition(|(_, r)| r.state == State::Pending);
        div().mt_2().flex().flex_col().gap_2()
            .child(div().flex().child(toggle))
            .when(control.expanded,|p|p.child(body_sm("These permissions reset on disconnect. Read shares data immediately. Review lets clients request an action. You decide each time. Connected mail also needs Inbox access.",theme::rambutan_400()))
                .children(Scope::ALL.into_iter().map(|scope|permission_row(scope,control,cx))))
            .children(pending.into_iter().chain(other).map(|(id,r)|self.action_card(id,r,cx)))
    }
}
