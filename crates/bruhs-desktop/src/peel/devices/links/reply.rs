use super::*;
use bruhs_models::{
    coordination::{linked_thread::LinkedProjectReply, TaskState},
    logic::composer_text::exceeds_message_limit,
    remote_hosts::{RemoteHostCommand, RemoteHostSnapshot, RemoteHostState},
};
use bruhs_peel::chat::devices::links::Reply;
use std::{sync::Weak, time::Duration};
use tokio::{runtime::Handle, time::Instant};

fn check(host: &SavedHost, pending: &Weak<()>) -> Result<(), String> {
    pending.upgrade().ok_or(STALE)?;
    ensure_current(host)
}

impl Sources {
    pub(in super::super) fn can_reconnect(&self, id: Uuid) -> bool {
        self.hosts.iter().any(|h| {
            h.credential == id
                && matches!(h.destination,Destination::Ssh{profile,..} if !profile.is_nil())
        })
    }
    pub(in super::super) fn reconnect(
        &self,
        runtime: &Handle,
        id: Uuid,
        pending: Weak<()>,
    ) -> Result<(), String> {
        if !self.can_reconnect(id) {
            return Err(STALE.into());
        }
        let host = self
            .hosts
            .iter()
            .find(|h| h.credential == id)
            .ok_or(STALE)?;
        check(host, &pending)?;
        let client = owner()?;
        runtime.block_on(async {
            let mut snapshot = client.remote_hosts(None).await.map_err(|_| OFFLINE)?;
            let mut started = false;
            let mut deadline = None;
            loop {
                check(host, &pending)?;
                match reconnect_step(&host.destination, &snapshot, started, &mut deadline)? {
                    Step::Done => return Ok(()),
                    Step::Wait => {
                        tokio::time::sleep(Duration::from_millis(500)).await;
                        check(host, &pending)?;
                        snapshot = client.remote_hosts(None).await.map_err(|_| OFFLINE)?;
                    }
                    Step::Start(profile) => {
                        snapshot = client
                            .remote_hosts(Some(&RemoteHostCommand::Connect { id: profile }))
                            .await
                            .map_err(|_| OFFLINE)?;
                        started = true;
                    }
                }
            }
        })
    }
    pub(in super::super) fn reply(
        &self,
        runtime: &Handle,
        id: Uuid,
        reply: Reply,
        pending: Weak<()>,
    ) -> Result<Uuid, String> {
        self.connected(runtime, id, |connection, host| {
            runtime.block_on(connection.reply(reply, || check(host, &pending)))
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Step {
    Done,
    Wait,
    Start(Uuid),
}

fn reconnect_step(
    destination: &Destination,
    snapshot: &RemoteHostSnapshot,
    started: bool,
    deadline: &mut Option<Instant>,
) -> Result<Step, String> {
    let Destination::Ssh { profile, .. } = destination else {
        return Err(STALE.into());
    };
    let mut profiles = snapshot
        .hosts
        .iter()
        .filter(|peer| peer.profile.id == *profile);
    let peer = profiles.next().ok_or(STALE)?;
    if profiles.next().is_some()
        || profile.is_nil()
        || peer.profile.validate().is_err()
        || Destination::from_profile(&peer.profile) != *destination
    {
        return Err(STALE.into());
    }
    if destination.socket(snapshot).is_some() {
        return Ok(Step::Done);
    }
    if peer.state == RemoteHostState::Disconnecting {
        return Err("Wait for the SSH tunnel to disconnect before reconnecting.".into());
    }
    let expires = deadline.get_or_insert_with(|| {
        Instant::now() + Duration::from_secs(u64::from(peer.profile.connect_timeout_seconds) + 2)
    });
    if Instant::now() >= *expires {
        return Err(OFFLINE.into());
    }
    if peer.state.active() {
        return Ok(Step::Wait);
    }
    if started {
        return Err(OFFLINE.into());
    }
    Ok(Step::Start(*profile))
}

impl Session<'_> {
    async fn reply(
        &self,
        reply: Reply,
        validate: impl FnOnce() -> Result<(), String>,
    ) -> Result<Uuid, String> {
        let Reply {
            path,
            thread,
            payload,
            retry,
            start,
            attachments,
        } = reply;
        let id = payload.request_id;
        if id.is_nil()
            || payload.message.trim().is_empty() && attachments.is_empty()
            || exceeds_message_limit(&payload.message)
        {
            return Err(INVALID.into());
        }
        super::project::check_files(&attachments)?;
        if let Some(options) = start {
            let Thread::Project(summary) = thread else {
                return Err(DENIED.into());
            };
            if path != summary.checkout.path {
                return Err(STALE.into());
            }
            let initial = bruhs_models::coordination::linked_thread::StartThread {
                checkout: summary.checkout,
                message: payload.message,
                attachments,
                options,
            };
            self.start_thread(summary.id, initial, retry, validate)
                .await?;
            return Ok(id);
        }
        if !attachments.is_empty() && !matches!(thread, Thread::Project(_)) {
            return Err(DENIED.into());
        }
        let Content::WithReply(authorized) = self
            .fetch(Request::Open {
                path,
                thread: thread.clone(),
                before: None,
            })
            .await?
        else {
            return Err(DENIED.into());
        };
        let request = match (thread, *authorized) {
            (Thread::Project(summary), Content::Project(page)) => {
                if !retry && (page.state.active() || page.state == TaskState::Ready) {
                    return Err("Wait for the host to finish this turn.".into());
                }
                let url = self.url(&["threads", summary.id.as_str()])?;
                self.client.post(url).json(&LinkedProjectReply {
                    request_id: id,
                    message: payload.message,
                    attachments,
                })
            }
            (Thread::Scheduled { task, thread, .. }, Content::Scheduled(_)) => {
                let url = self.url(&["scheduled-tasks", &task, "thread", thread.id.as_str()])?;
                self.client.post(url).json(&payload)
            }
            _ => return Err(STALE.into()),
        };
        validate()?;
        let response = request
            .bearer_auth(self.token)
            .send()
            .await
            .map_err(|_| OFFLINE)?;
        match response.status() {
            reqwest::StatusCode::UNAUTHORIZED | reqwest::StatusCode::FORBIDDEN => {
                Err(DENIED.into())
            }
            reqwest::StatusCode::OK if body::<Uuid>(response, 1024).await? == id => Ok(id),
            _ => Err("The host did not confirm this reply.".into()),
        }
    }
}

#[cfg(test)]
#[path = "reply/tests.rs"]
pub(super) mod tests;
