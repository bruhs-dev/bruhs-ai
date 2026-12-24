#[path = "links/link.rs"]
mod link;
#[path = "links/project.rs"]
mod project;
#[path = "links/reply.rs"]
mod reply;
#[path = "links/shortcuts.rs"]
mod shortcuts;
use super::owner;
use bruhs_core::linked_projects::{
    connection::{client, endpoint, project_token, Destination, SavedHost},
    Checkout,
};
use bruhs_models::{
    coordination::linked_thread::{LinkedThread, LinkedThreadSummary},
    reactive::{LinkedThreadPage, ScheduledTaskSummary},
    Uuid,
};
use bruhs_peel::chat::devices::links::{Content, Inventory, Project, Request, Source, Thread};
use serde::{de::DeserializeOwned, Deserialize};
pub(super) use shortcuts::Shortcuts;
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

const INVALID: &str = "This environment returned an invalid or incomplete project list.";
const STALE: &str =
    "The linked environment or its sharing settings changed. Refresh linked projects.";
const OFFLINE: &str = "This environment is offline or cannot be reached. Reconnect and refresh.";
const DENIED: &str = "The environment denied access. Check sharing on the host before refreshing.";

#[derive(Default, Deserialize)]
struct Links {
    hosts: Vec<SavedHost>,
}

#[derive(Default)]
struct State {
    hosts: Vec<SavedHost>,
    displayed: Arc<[Source]>,
}
impl State {
    fn refresh(&mut self) {
        self.displayed = self.hosts.iter().filter_map(display).collect();
    }
}

pub(super) struct Sources(Mutex<State>);

fn display(host: &SavedHost) -> Option<Source> {
    let address = match &host.destination {
        Destination::Https(origin) => endpoint(origin, false).ok()?.origin().ascii_serialization(),
        Destination::Ssh { host, ssh_port, .. }
            if !host.is_empty() && !host.chars().any(char::is_control) =>
        {
            format!("SSH · {host}:{ssh_port}")
        }
        Destination::Ssh { .. } => return None,
    };
    let title = if host.name.trim().is_empty() {
        address.clone()
    } else {
        bruhs_models::secrets::review_text(&host.name)
    };
    Some(Source {
        id: host.credential,
        title,
        address,
    })
}

impl State {
    fn restore(value: Option<serde_json::Value>) -> Self {
        let links: Links = value
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default();
        let mut ids = HashSet::new();
        let mut duplicate = HashSet::new();
        for host in &links.hosts {
            if !ids.insert(host.credential) {
                duplicate.insert(host.credential);
            }
        }
        let mut hosts = Vec::<SavedHost>::new();
        for host in links.hosts {
            if duplicate.contains(&host.credential)
                || host.credential.is_nil()
                || hosts.iter().any(|h| h.destination == host.destination)
            {
                continue;
            }
            if display(&host).is_some() {
                hosts.push(host);
            }
        }
        let mut state = State {
            hosts,
            ..State::default()
        };
        state.refresh();
        state
    }
}

impl Sources {
    pub(super) fn restore(value: Option<serde_json::Value>) -> Self {
        Self(Mutex::new(State::restore(value)))
    }
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    pub(super) fn displayed(&self) -> Arc<[Source]> {
        self.state().displayed.clone()
    }
    fn saved(&self, id: Uuid) -> Result<SavedHost, String> {
        let saved = self
            .state()
            .hosts
            .iter()
            .find(|h| h.credential == id)
            .cloned();
        saved.ok_or_else(|| STALE.into())
    }
    pub(super) fn read(
        &self,
        runtime: &tokio::runtime::Handle,
        id: Uuid,
        request: Request,
    ) -> Result<Content, String> {
        self.connected(runtime, id, |connection, _| {
            runtime.block_on(connection.fetch(request))
        })
    }

    fn connected<T>(
        &self,
        runtime: &tokio::runtime::Handle,
        id: Uuid,
        run: impl FnOnce(&Session<'_>, &SavedHost) -> Result<T, String>,
    ) -> Result<T, String> {
        let host = &self.saved(id)?;
        ensure_current(host)?;
        let (base, client) = match &host.destination {
            Destination::Https(origin) => (endpoint(origin, false)?, client(None)?),
            Destination::Ssh { .. } => {
                let snapshot = runtime
                    .block_on(owner()?.remote_hosts(None))
                    .map_err(|_| OFFLINE)?;
                let socket = host.destination.socket(&snapshot).ok_or(OFFLINE)?;
                (
                    endpoint("", true)?,
                    client(Some((&host.name, Some(socket))))?,
                )
            }
        };
        let token = project_token(id, &host.destination)?;
        if token.trim().is_empty() {
            return Err(DENIED.into());
        }
        let connection = Session {
            base,
            client,
            token: &token,
        };
        let content = run(&connection, host)?;
        ensure_current(host)?;
        Ok(content)
    }
}

fn ensure_current(expected: &SavedHost) -> Result<(), String> {
    let path = bruhs_core::delivery::writer::desktop_state_file().ok_or(STALE)?;
    ensure_current_at(&path, expected)
}
fn ensure_current_at(path: &std::path::Path, expected: &SavedHost) -> Result<(), String> {
    #[derive(Deserialize)]
    struct Current {
        project_links: Links,
    }
    bruhs_os::state_file::reject_non_file(path).map_err(|_| STALE)?;
    let data = std::fs::read(path).map_err(|_| STALE)?;
    let snapshot: Current = serde_json::from_slice(&data).map_err(|_| STALE)?;
    let mut matching = snapshot
        .project_links
        .hosts
        .into_iter()
        .filter(|host| host.credential == expected.credential);
    let saved = matching.next().ok_or(STALE)?;
    if matching.next().is_some()
        || saved.destination != expected.destination
        || saved.name != expected.name
    {
        return Err(STALE.into());
    }
    Ok(())
}

fn permission(response: &reqwest::Response, name: &str) -> bool {
    let mut values = response.headers().get_all(name).iter();
    values.next().is_some_and(|v| v == "true") && values.next().is_none()
}

struct Session<'a> {
    base: reqwest::Url,
    client: reqwest::Client,
    token: &'a str,
}
async fn body<T: DeserializeOwned>(
    mut response: reqwest::Response,
    limit: usize,
) -> Result<T, String> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| OFFLINE)? {
        if chunk.len() > limit.saturating_sub(bytes.len()) {
            return Err("The linked response is too large to display.".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| INVALID.into())
}

fn projects(
    checkouts: Vec<Checkout>,
    threads: Vec<LinkedThreadSummary>,
    tasks: Vec<ScheduledTaskSummary>,
) -> Result<Inventory, String> {
    let mut paths = HashMap::new();
    let mut items = Vec::new();
    for c in checkouts {
        if c.path.trim().is_empty() || paths.insert(c.path.clone(), items.len()).is_some() {
            return Err(INVALID.into());
        }
        items.push(Project {
            path: c.path,
            title: c.title.filter(|s| !s.trim().is_empty()).unwrap_or(c.name),
            threads: Vec::new(),
        });
    }
    let mut seen = HashSet::new();
    for entry in threads {
        if !seen.insert(entry.id.clone()) {
            return Err(INVALID.into());
        }
        if let Some(&index) = paths.get(&entry.checkout.path) {
            items[index].threads.push(Thread::Project(entry))
        }
    }
    let mut task_ids = HashSet::new();
    for task in tasks {
        if !task_ids.insert(task.id.clone()) || bruhs_models::ids::validate_id(&task.id).is_err() {
            return Err(INVALID.into());
        }
        let Some(thread) = task.thread else { continue };
        if let Some(&index) = paths.get(&task.project_path) {
            items[index].threads.push(Thread::Scheduled {
                task: task.id,
                title: task.title,
                thread,
            });
        }
    }
    Ok(Inventory { projects: items })
}
impl Session<'_> {
    fn url(&self, segments: &[&str]) -> Result<reqwest::Url, String> {
        let mut url = self.base.clone();
        url.path_segments_mut()
            .map_err(|_| INVALID)?
            .clear()
            .extend(["api", "projects"])
            .extend(segments.iter().copied());
        Ok(url)
    }
    async fn get(
        &self,
        segments: &[&str],
        cursor: Option<&str>,
    ) -> Result<reqwest::Response, String> {
        let mut request = self.client.get(self.url(segments)?).bearer_auth(self.token);
        if let Some(before) = cursor {
            request = request.query(&[("before", before)])
        }
        let response = request.send().await.map_err(|_| OFFLINE)?;
        match response.status() {
            reqwest::StatusCode::OK => Ok(response),
            reqwest::StatusCode::UNAUTHORIZED | reqwest::StatusCode::FORBIDDEN => {
                Err(DENIED.into())
            }
            _ => Err(OFFLINE.into()),
        }
    }
    async fn inventory(&self, scheduled_only: bool) -> Result<(Inventory, bool, bool), String> {
        let response = self.get(&[], None).await?;
        let permission = |name| permission(&response, name);
        let threads = !scheduled_only && permission("x-bruhs-start-project-threads");
        let conversations =
            permission("x-bruhs-read-scheduled-tasks") && permission("x-bruhs-read-task-threads");
        let reply = conversations && permission("x-bruhs-reply-task-threads");
        let rows = body(response, 8 * 1024 * 1024).await?;
        let summaries = if threads {
            body(self.get(&["threads"], None).await?, 2 * 1024 * 1024).await?
        } else {
            vec![]
        };
        let tasks = if conversations {
            body(self.get(&["scheduled-tasks"], None).await?, 2 * 1024 * 1024).await?
        } else {
            vec![]
        };
        Ok((projects(rows, summaries, tasks)?, reply, threads))
    }
    async fn fetch(&self, request: Request) -> Result<Content, String> {
        let scheduled_only = matches!(
            &request,
            Request::ScheduledInventory
                | Request::Open {
                    thread: Thread::Scheduled { .. },
                    ..
                }
        );
        let (inventory, reply, start) = self.inventory(scheduled_only).await?;
        let Request::Open {
            path,
            thread,
            before,
        } = request
        else {
            let data = Content::Inventory(inventory);
            return Ok(if start {
                Content::WithReply(Box::new(data))
            } else {
                data
            });
        };
        if !inventory
            .projects
            .iter()
            .any(|p| p.path == path && p.threads.iter().any(|t| t.matches(&thread)))
        {
            return Err(STALE.into());
        }
        match thread {
            Thread::Project(summary) => {
                if before.is_some() {
                    return Err(STALE.into());
                }
                let response = self.get(&["threads", summary.id.as_str()], None).await?;
                let page: LinkedThread = body(response, 2 * 1024 * 1024).await?;
                if page.id != summary.id
                    || page.checkout.path != path
                    || page.checkout != summary.checkout
                {
                    return Err(STALE.into());
                }
                Ok(Content::WithReply(Box::new(Content::Project(Box::new(
                    page,
                )))))
            }
            Thread::Scheduled { task, thread, .. } => {
                let response = self
                    .get(
                        &["scheduled-tasks", &task, "thread", thread.id.as_str()],
                        before.as_deref(),
                    )
                    .await?;
                let page: LinkedThreadPage = body(response, 2 * 1024 * 1024).await?;
                if page.thread.id != thread.id {
                    return Err(STALE.into());
                }
                let page = Content::Scheduled(page);
                Ok(if reply {
                    Content::WithReply(Box::new(page))
                } else {
                    page
                })
            }
        }
    }
}

#[cfg(test)]
#[path = "links/tests.rs"]
mod tests;
