use super::*;
use bruhs_models::mail::MailBrowseQuery;
use DesktopRead::*;

impl Workspace {
    fn authorize_desktop_read(&self, read: &DesktopRead) -> Result<(), String> {
        read.validate()?;
        let scope = match read {
            Access => return Ok(()),
            Crew { .. } => Scope::Crew,
            Settings => Scope::Settings,
            Integrations { .. } => Scope::Integrations,
            Mailboxes { .. } | MailThreads { .. } | MailMessages { .. } => {
                bridge::require_read(&self.automation_state.permissions, AgentDomain::Inbox)?;
                Scope::Mail
            }
        };
        self.mcp_bridge.control.require(scope, false)
    }

    pub(in crate::views::workspace::mcp_bridge) fn desktop_read(
        &self,
        read: DesktopRead,
        respond: tokio::sync::oneshot::Sender<BridgeResponse>,
        cx: &mut Context<'_, Self>,
    ) {
        if let Err(e) = self.authorize_desktop_read(&read) {
            let _ = respond.send(BridgeResponse::Error(e));
            return;
        }
        let result = match read {
            Access => {
                let policy = &self.automation_state.permissions;
                let domains = AgentDomain::ALL.map(|domain| {
                    json!({
                        "domain":domain,
                        "read":policy.allows(domain,AgentAccess::Read),
                        "write":policy.allows(domain,AgentAccess::Write)
                    })
                });
                let grants = &self.mcp_bridge.control.grants;
                let extra = Scope::ALL.map(|scope| {
                    json!({
                        "scope":scope.name(),
                        "read":grants.contains(&(scope,false)),
                        "review":grants.contains(&(scope,true))
                    })
                });
                Ok(
                    json!({"domains":domains,"session_permissions":extra,"human_review_required":true}),
                )
            }
            Settings => Ok(json!({"thread_notifications":self.thread_notifications})),
            Crew { offset } => {
                let panel = self.reactive_automations.read(cx);
                if panel.crew_ready() {
                    bridge::read_page(panel.crew().iter().map(|a|json!({"agent_id":a.agent_id,"name":a.name,"status":a.status,"next_wake_ms":a.next_wake_ms,"unread":a.unread})),offset)
                } else {
                    Err("Crew is unavailable. Open Crew to refresh.".into())
                }
            }
            _ => {
                let ConnectionState::Connected { id: session, .. } = &self.mcp_bridge.state else {
                    return;
                };
                let session = session.clone();
                let client = self.connected_inbox.read(cx).bridge_client();
                let lookup = read.clone();
                let task = crate::app_state::spawn_tokio(cx, async move {
                    service_read(&client, lookup).await
                });
                cx.spawn(async move|this,cx|{
                    let result=task.await;
                    let _=this.update(cx,|w,_|{
                        if !matches!(&w.mcp_bridge.state,ConnectionState::Connected{id,..} if *id==session){return;}
                        let _=respond.send(w.authorize_desktop_read(&read).and(result).into());
                    });
                }).detach();
                return;
            }
        };
        let _ = respond.send(result.into());
    }
}

async fn service_read(client: &ServerClient, read: DesktopRead) -> Result<Value, String> {
    const UNAVAILABLE: &str =
        "The connected service is unavailable or access changed. Refresh the account in Bruhs.";
    if let Integrations { offset } = read {
        let listing = client.apps_listing().await.map_err(|_| UNAVAILABLE)?;
        return bridge::read_page(
            listing
                .accounts
                .into_iter()
                .map(|a| json!({"account_id":a.id,"app":a.app,"name":a.name,"state":a.state})),
            offset,
        );
    }
    let snapshot = client.mailboxes().await.map_err(|_| UNAVAILABLE)?;
    let account = |id: &str| {
        snapshot
            .mailboxes
            .iter()
            .find(|m| m.mailbox_id == id)
            .ok_or(UNAVAILABLE)
    };
    match read {
        Mailboxes { offset } => {
            let rows = snapshot.mailboxes.iter().map(|m| {
                json!({
                    "mailbox_id": m.mailbox_id, "provider": m.provider,
                    "account": m.account_label, "threads": m.threads
                })
            });
            bridge::read_page(rows, offset)
        }
        MailThreads {
            mailbox_id,
            query,
            page,
        } => {
            let revision = account(&mailbox_id)?.revision;
            let browse = MailBrowseQuery {
                host_id: snapshot.host_id.clone(),
                query: String::new(),
                filter: Default::default(),
                page,
                expected_revision: Some(revision),
            };
            let rows = client
                .browse_mailbox(&mailbox_id, &browse)
                .await
                .map_err(|_| UNAVAILABLE)?;
            if rows.host_id != snapshot.host_id
                || rows.mailbox_id != mailbox_id
                || rows.revision != revision
            {
                return Err(UNAVAILABLE.into());
            }
            // Provider search also indexes private headers and drafts.
            let query = query.to_lowercase();
            let more = (rows.page + 1).saturating_mul(bruhs_models::INBOX_PAGE_SIZE as u64)
                < rows.total_matches;
            let records: Vec<_> = rows
                .rows
                .into_iter()
                .filter(|r| {
                    query.is_empty()
                        || r.card.subject.to_lowercase().contains(&query)
                        || r.card.sender.to_lowercase().contains(&query)
                })
                .map(|r| {
                    json!({
                        "thread_id":r.external_id, "subject":r.card.subject, "sender":r.card.sender,
                        "unread":r.card.unread, "message_at_ms":r.card.message_at_ms
                    })
                })
                .collect();
            Ok(json!({"records":records,"page":rows.page,"next_page":more.then_some(rows.page+1)}))
        }
        MailMessages {
            mailbox_id,
            thread_id,
            offset,
        } => {
            use bruhs_models::MessageSendState;
            account(&mailbox_id)?;
            let thread = client
                .mail_thread(&snapshot.host_id, &mailbox_id, &thread_id)
                .await
                .map_err(|_| UNAVAILABLE)?;
            if thread.connected_mail.mailbox_id != mailbox_id
                || thread.connected_mail.external_thread_id != thread_id
            {
                return Err(UNAVAILABLE.into());
            }
            let messages = thread
                .conversation
                .messages
                .iter()
                .filter(|m| {
                    matches!(
                        m.send_state,
                        MessageSendState::Received | MessageSendState::Sent
                    )
                })
                .map(|m| {
                    json!({
                        "id":m.id,"sender":m.sender_name,"body":m.body,
                        "sent_at_ms":m.sent_at_ms,"direction":m.direction
                    })
                });
            bridge::read_page(messages, offset)
        }
        _ => Err("Unsupported service read.".into()),
    }
}
