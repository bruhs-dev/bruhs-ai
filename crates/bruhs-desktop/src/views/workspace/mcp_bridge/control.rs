//! Device-local reviews. Only the app can apply or undo one. Neither pending
//! operations nor snapshots of deleted records travel in workspace backups.
use super::*;
use bruhs_models::{
    workspace_bridge::{self as bridge, BridgeResponse, DesktopAction, DesktopRead},
    AgentAccess, AgentDomain,
};
use change::Change;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
mod change;
mod panel;
mod reads;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Scope {
    Crew,
    Settings,
    Integrations,
    Mail,
    Generation,
}
impl Scope {
    const ALL: [Self; 5] = [
        Self::Crew,
        Self::Settings,
        Self::Integrations,
        Self::Mail,
        Self::Generation,
    ];
    fn name(self) -> &'static str {
        match self {
            Self::Crew => "Crew",
            Self::Settings => "Notifications",
            Self::Integrations => "Integrations",
            Self::Mail => "Connected mail",
            Self::Generation => "Start chats",
        }
    }
}

#[derive(Default)]
pub(super) struct Control {
    expanded: bool,
    grants: BTreeSet<(Scope, bool)>,
    reviews: BTreeMap<String, Review>,
}
impl Control {
    pub(super) fn pending(&self) -> bool {
        self.reviews.values().any(|r| r.state == State::Pending)
    }
    fn require(&self, scope: Scope, write: bool) -> Result<(), String> {
        if self.grants.contains(&(scope, write)) {
            Ok(())
        } else {
            Err(format!(
                "Enable {} {} for this session in Agent workflows.",
                scope.name(),
                if write { "reviews" } else { "read access" }
            ))
        }
    }
}
#[derive(PartialEq, Eq, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Pending,
    Declined,
    Running,
    Applied,
    Undone,
    Opened,
    Started,
    Failed,
}
struct Review {
    action: DesktopAction,
    change: Option<Change>,
    local: bool,
    dismissed: bool,
    state: State,
    error: Option<String>,
    thread_id: Option<String>,
}

impl Workspace {
    fn authorize_change(&self, action: &DesktopAction) -> Result<(), String> {
        use DesktopAction::*;
        action.validate()?;
        let c = &self.mcp_bridge.control;
        let domain = match action {
            UpdateRecord { replacement, .. } => replacement.domain(),
            DeleteRecord { domain, .. } | Complete { domain, .. } => *domain,
            StartChat { .. } => {
                c.require(Scope::Generation, true)?;
                AgentDomain::Chat
            }
            DraftMail { .. } => {
                c.require(Scope::Mail, true)?;
                AgentDomain::Inbox
            }
            SetCrewRunning { .. } => return c.require(Scope::Crew, true),
            SetNotifications { .. } => return c.require(Scope::Settings, true),
            TestIntegration { .. } | OpenConnections { .. } => {
                return c.require(Scope::Integrations, true)
            }
        };
        let policy = &self.automation_state.permissions;
        if !policy.allows(domain, AgentAccess::Write) {
            return Err(format!("{} Write is required.", domain.label()));
        }
        if !matches!(action, StartChat { .. } | DraftMail { .. }) {
            bridge::require_read(policy, domain)?;
        }
        if matches!(domain, AgentDomain::Health | AgentDomain::Finance) {
            bridge::authorize_life_read(policy, &self.life_context, domain, "", 0)?;
            if domain == AgentDomain::Finance
                && !self
                    .life_context
                    .finance
                    .privacy
                    .reveal_exact_amounts_to_agent
            {
                return Err("Enable exact amounts before changing finance records.".into());
            }
        }
        Ok(())
    }

    pub(in crate::views::workspace::mcp_bridge) fn action_status(
        &self,
        id: &str,
    ) -> Result<Value, String> {
        let r = self
            .mcp_bridge
            .control
            .reviews
            .get(id)
            .ok_or("No action with this request_id in this session.")?;
        Ok(
            json!({"request_id":id,"status":r.state,"thread_id":r.thread_id,"local_save_confirmed":matches!(r.state,State::Applied|State::Undone)&&r.local&&self.save_status.is_saved(),"undo_available":r.state==State::Applied&&r.change.is_some(),"error":r.error}),
        )
    }

    pub(in crate::views::workspace::mcp_bridge) fn review_action(
        &mut self,
        action: DesktopAction,
        request_id: Option<String>,
        dry_run: bool,
        cx: &mut Context<'_, Self>,
    ) -> Result<Value, String> {
        self.authorize_change(&action)?;
        if !dry_run {
            let id = request_id
                .as_deref()
                .filter(|id| !id.trim().is_empty() && id.len() <= bridge::MAX_ID_BYTES)
                .ok_or("A stable request_id is required.")?;
            if let Some(old) = self.mcp_bridge.control.reviews.get(id) {
                if old.action != action {
                    return Err("This request_id belongs to a different action.".into());
                }
                return self.action_status(id);
            }
            if self.mcp_bridge.control.reviews.len() >= bridge::PROPOSAL_LIMIT {
                return Err(
                    "Desktop action history is full. Reconnect to start a new session.".into(),
                );
            }
        }
        let change = Change::prepare(self, &action, cx)?;
        if dry_run {
            return Ok(
                json!({"dry_run":true,"approval_required":true,"action":action,"local_undo":change.is_some()}),
            );
        }
        let id = request_id.ok_or("Missing request_id.")?;
        self.mcp_bridge.control.reviews.insert(
            id.clone(),
            Review {
                action,
                local: change.is_some(),
                change,
                dismissed: false,
                state: State::Pending,
                error: None,
                thread_id: None,
            },
        );
        cx.notify();
        self.action_status(&id)
    }

    fn decide_action(
        &mut self,
        id: &str,
        undo: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(mut review) = self.mcp_bridge.control.reviews.remove(id) else {
            return;
        };
        if (undo && review.state == State::Applied && review.change.is_some())
            || (!undo && review.state == State::Pending)
        {
            review.error = None;
            if let Err(e) = self.execute_action(id, &mut review, undo, window, cx) {
                review.error = Some(e);
            }
        }
        self.mcp_bridge
            .control
            .reviews
            .insert(id.to_string(), review);
        cx.notify();
    }

    fn execute_action(
        &mut self,
        id: &str,
        r: &mut Review,
        undo: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), String> {
        use bruhs_models::reactive::ReactiveCommand;
        use DesktopAction::*;
        self.authorize_change(&r.action)?;
        if !self.save_status.is_saved() {
            return Err("Wait until the workspace is saved and try again.".into());
        }
        if let Some(change) = &r.change {
            change.apply(self, undo, cx)?;
            if undo {
                r.change = None;
            }
            r.state = if undo { State::Undone } else { State::Applied };
            self.persist_and_notify(cx);
            return Ok(());
        }
        let command = match &r.action {
            StartChat { title, prompt } => {
                let thread = Self::create_thread_with_title(
                    String::new(),
                    current_dir_string(),
                    self.current_model.clone(),
                    PermissionMode::Plan,
                    title,
                    window,
                    cx,
                );
                self.stamp_chat_run_prefs(&thread.chat, cx);
                let thread_id = thread.id.clone();
                let chat = thread.chat.clone();
                self.threads.push(thread);
                self.select_thread_by_id(&thread_id, cx);
                r.thread_id = Some(thread_id);
                if chat.update(cx, |view, cx| view.accept_thread_message(prompt, cx)) {
                    r.state = State::Started;
                } else {
                    r.state = State::Failed;
                    r.error = Some(
                        "Thread created. The model turn did not start. Check the provider in Chat."
                            .into(),
                    );
                }
                self.persist_and_notify(cx);
                return Ok(());
            }
            SetCrewRunning { agent_id, running } => {
                let panel = self.reactive_automations.read(cx);
                if !panel.crew_ready()
                    || panel.crew_busy()
                    || panel
                        .crew()
                        .iter()
                        .filter(|a| a.agent_id == *agent_id)
                        .count()
                        != 1
                {
                    return Err("Crew is busy or the agent is unavailable.".into());
                }
                let agent_id = agent_id.clone();
                let command = if *running {
                    ReactiveCommand::ResumeBruh { agent_id }
                } else {
                    ReactiveCommand::StopBruh { agent_id }
                };
                self.reactive_automations
                    .update(cx, |p, cx| p.send_now(command, cx))
            }
            TestIntegration { account_id } => {
                let account_id = account_id.clone();
                let client = meetings_client();
                crate::app_state::spawn_tokio(cx, async move {
                    match client.test_app_account(&account_id).await {
                        Ok(test) if test.ok => Ok(()),
                        _ => Err("The connection test failed. Check Apps in Settings.".to_string()),
                    }
                })
            }
            OpenConnections { mail } => {
                self.open_settings(&OpenSettings, window, cx);
                if !self.settings_visible() {
                    return Err("Finish the current dialog first.".into());
                }
                self.set_settings_section(
                    if *mail {
                        SettingsSection::Inbox
                    } else {
                        SettingsSection::Apps
                    },
                    cx,
                );
                r.state = State::Opened;
                return Ok(());
            }
            DraftMail {
                mailbox_id,
                to,
                subject,
                body,
            } => {
                let content = bruhs_models::mail::MailComposeContent {
                    to: to.clone(),
                    subject: subject.clone(),
                    body: body.clone(),
                    ..Default::default()
                };
                self.connected_inbox.update(cx, |view, cx| {
                    view.open_reviewed_mail(mailbox_id, content, window, cx)
                })?;
                self.inbox_mail_visible = true;
                self.open_inbox_view(window, cx);
                r.state = State::Opened;
                return Ok(());
            }
            _ => return Err("Missing review checkpoint.".into()),
        };
        r.state = State::Running;
        let id = id.to_owned();
        let ConnectionState::Connected { id: session, .. } = &self.mcp_bridge.state else {
            return Err("Disconnected.".into());
        };
        let session = session.clone();
        cx.spawn(async move|this,cx|{
            let result=command.await;
            let _=this.update(cx,|w,cx|{
                if !matches!(&w.mcp_bridge.state,ConnectionState::Connected{id,..} if *id==session){return;}
                if let Some(r)=w.mcp_bridge.control.reviews.get_mut(&id){
                    match result{Ok(())=>r.state=State::Applied,Err(_)=>{r.state=State::Failed;r.error=Some("The service did not confirm the action. Check the app before retrying.".into());}}
                    cx.notify();
                }
            });
        }).detach();
        Ok(())
    }
}

#[cfg(test)]
mod tests;
