use super::*;
use bruhs_models::{
    coordination::{
        linked_thread::{CheckoutContext, LinkedAttachment, LinkedThreadAction, StartThread},
        TaskState,
    },
    delivery::{generation::model_options, writer_catalog::WriterCatalog},
    ids::ThreadId,
    logic::attachments::{admit, upload_label, FileKind, COULD_NOT_READ, MAX_FILE_BYTES},
};
use bruhs_peel::chat::devices::links::{Decision, Operation, Target, Update};
use std::{io::Read, os::unix::fs::OpenOptionsExt, path::Path, sync::Weak, time::Duration};

impl Sources {
    pub(in super::super) fn project(
        &self,
        runtime: &tokio::runtime::Handle,
        id: Uuid,
        operation: Operation,
        pending: Weak<()>,
    ) -> Result<Update, String> {
        self.connected(runtime, id, |session, host| {
            let validate = || {
                pending.upgrade().ok_or(STALE)?;
                ensure_current(host)
            };
            validate()?;
            runtime.block_on(session.project(operation, validate))
        })
    }
}

pub(super) fn check_files(files: &[LinkedAttachment]) -> Result<u64, String> {
    let mut ids = HashSet::new();
    let mut images = 0;
    for (index, file) in files.iter().enumerate() {
        if file.id.is_empty()
            || file.id.contains(['/', '\\'])
            || !ids.insert(&file.id)
            || file.name != upload_label(&file.name)
            || file.name.chars().any(char::is_control)
        {
            return Err(INVALID.into());
        }
        if admit(index, images, &file.name, file.bytes)? == FileKind::Image {
            images += file.bytes
        }
    }
    Ok(images)
}
fn read_file(path: &Path, prior: &[LinkedAttachment]) -> Result<(String, Vec<u8>), String> {
    let images = check_files(prior)?;
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or(COULD_NOT_READ)?;
    if !path.is_absolute() || name != upload_label(name) || name.chars().any(char::is_control) {
        return Err(COULD_NOT_READ.into());
    }
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|_| COULD_NOT_READ)?;
    let metadata = file.metadata().map_err(|_| COULD_NOT_READ)?;
    if !metadata.is_file() {
        return Err(COULD_NOT_READ.into());
    }
    admit(prior.len(), images, name, metadata.len())?;
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| COULD_NOT_READ)?;
    if bytes.len() as u64 != metadata.len() {
        return Err(COULD_NOT_READ.into());
    }
    Ok((name.to_owned(), bytes))
}

impl Session<'_> {
    async fn checkout_info<T: DeserializeOwned>(
        &self,
        route: &str,
        path: &str,
    ) -> Result<T, String> {
        let response = self
            .client
            .get(self.url(&[route])?)
            .query(&[("path", path)])
            .bearer_auth(self.token)
            .send()
            .await
            .map_err(|_| OFFLINE)?;
        if response.status() != reqwest::StatusCode::OK {
            return Err(DENIED.into());
        }
        body(response, 2 * 1024 * 1024).await
    }
    async fn checkout(&self, path: &str) -> Result<CheckoutContext, String> {
        let checkout: CheckoutContext = self.checkout_info("thread-checkout", path).await?;
        if checkout.path != path || checkout.model.trim().is_empty() {
            return Err(STALE.into());
        }
        Ok(checkout)
    }

    async fn shared(&self, path: &str) -> Result<Project, String> {
        let (inventory, _, start) = self.inventory(false).await?;
        if !start {
            return Err(DENIED.into());
        }
        inventory
            .projects
            .into_iter()
            .find(|p| p.path == path)
            .ok_or_else(|| STALE.into())
    }

    async fn authorized(&self, target: &Target) -> Result<Option<Box<LinkedThread>>, String> {
        let summary = &target.thread;
        let path = &summary.checkout.path;
        if target.fresh {
            let project = self.shared(path).await?;
            if project
                .threads
                .iter()
                .any(|t| matches!(t,Thread::Project(entry)if entry.id==summary.id))
                || self.checkout(path).await?.branch != summary.checkout.branch
            {
                return Err(STALE.into());
            }
            return Ok(None);
        }
        let Content::WithReply(data) = self
            .fetch(Request::Open {
                path: path.clone(),
                thread: Thread::Project(summary.clone()),
                before: None,
            })
            .await?
        else {
            return Err(DENIED.into());
        };
        let Content::Project(page) = *data else {
            return Err(STALE.into());
        };
        Ok(Some(page))
    }

    async fn require_model(&self, checkout: &CheckoutContext) -> Result<(), String> {
        let current = self.checkout(&checkout.path).await?;
        if current.branch != checkout.branch {
            return Err(STALE.into());
        }
        if current.model != checkout.model {
            let models: WriterCatalog = self.checkout_info("thread-models", &checkout.path).await?;
            if !models.models.iter().any(|m| m.id == checkout.model) {
                return Err(STALE.into());
            }
        }
        Ok(())
    }

    pub(super) async fn start_thread(
        &self,
        id: ThreadId,
        initial: StartThread,
        retry: bool,
        validate: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        let checkout = &initial.checkout;
        let project = self.shared(&checkout.path).await?;
        let previous = project.threads.iter().find_map(|t| match t {
            Thread::Project(t) if t.id == id => Some(t),
            _ => None,
        });
        if previous.is_some_and(|t| !retry || t.checkout != *checkout)
            || !initial.options.valid_for(&checkout.model)
        {
            return Err(STALE.into());
        }
        if previous.is_none() {
            self.require_model(checkout).await?
        }
        let request = self
            .client
            .put(self.url(&["threads", id.as_str()])?)
            .json(&initial);
        validate()?;
        self.receipt(request, &id).await
    }

    async fn receipt(&self, request: reqwest::RequestBuilder, id: &ThreadId) -> Result<(), String> {
        let response = request
            .bearer_auth(self.token)
            .send()
            .await
            .map_err(|_| OFFLINE)?;
        match response.status() {
            reqwest::StatusCode::OK if body::<ThreadId>(response, 1024).await? == *id => Ok(()),
            reqwest::StatusCode::FORBIDDEN | reqwest::StatusCode::UNAUTHORIZED => {
                Err(DENIED.into())
            }
            _ => Err("The host did not confirm this thread action.".into()),
        }
    }

    async fn project(
        &self,
        operation: Operation,
        validate: impl Fn() -> Result<(), String>,
    ) -> Result<Update, String> {
        match operation {
            Operation::Checkout(path) => {
                self.shared(&path).await?;
                Ok(Update::Checkout(self.checkout(&path).await?))
            }
            Operation::Models(target) => {
                if self
                    .authorized(&target)
                    .await?
                    .is_some_and(|t| t.state.active() || t.state == TaskState::Ready)
                {
                    return Err(STALE.into());
                }
                let models: WriterCatalog = self
                    .checkout_info("thread-models", &target.thread.checkout.path)
                    .await?;
                let mut ids = HashSet::new();
                if models
                    .models
                    .iter()
                    .any(|m| m.id.trim().is_empty() || !ids.insert(&m.id))
                {
                    return Err(INVALID.into());
                }
                Ok(Update::Models(models))
            }
            Operation::Act(target, decision) => {
                let mut page = self.authorized(&target).await?.ok_or(STALE)?;
                let active = page.state.active() || page.state == TaskState::Ready;
                let action = match decision {
                    Decision::Stop { last }
                        if active && page.messages.last().map(|m| m.at) == last =>
                    {
                        LinkedThreadAction::Stop
                    }
                    Decision::Approval { expected, allow } => {
                        let mut matches = page.approvals.iter().filter(|p| p.id == expected.id);
                        let pending = matches.next().ok_or(STALE)?;
                        if matches.next().is_some()
                            || expected.id.is_empty()
                            || expected.tool != pending.tool
                            || expected.input != pending.input
                        {
                            return Err(STALE.into());
                        }
                        LinkedThreadAction::Approval {
                            request_id: expected.id,
                            allow,
                        }
                    }
                    Decision::Model(model) if !active => {
                        page.checkout.model.clone_from(&model);
                        self.require_model(&page.checkout).await?;
                        LinkedThreadAction::SetModel { model }
                    }
                    Decision::Option(kind, value) if !active => {
                        let model = page.checkout.model;
                        if !model_options(&model)
                            .iter()
                            .any(|o| o.kind == kind && o.choices.iter().any(|(v, _)| *v == value))
                        {
                            return Err(STALE.into());
                        }
                        LinkedThreadAction::SetModelOption { model, kind, value }
                    }
                    _ => return Err(STALE.into()),
                };
                let request = self
                    .client
                    .post(self.url(&["threads", page.id.as_str(), "actions"])?)
                    .json(&action);
                validate()?;
                self.receipt(request, &page.id).await?;
                Ok(Update::Acted(page.id))
            }
            Operation::Upload {
                target,
                path,
                mut prior,
            } => {
                self.authorized(&target).await?;
                validate()?;
                let (name, bytes) = read_file(&path, &prior)?;
                let size = bytes.len() as u64;
                let request = self
                    .client
                    .post(self.url(&["threads", target.thread.id.as_str(), "attachments"])?)
                    .query(&[("name", &name)])
                    .timeout(Duration::from_secs(120))
                    .body(bytes)
                    .bearer_auth(self.token);
                validate()?;
                let response = request.send().await.map_err(|_| OFFLINE)?;
                if response.status() != reqwest::StatusCode::OK {
                    return Err(DENIED.into());
                }
                let file: LinkedAttachment = body(response, 65536).await?;
                if file.name != name || file.bytes != size {
                    return Err(INVALID.into());
                }
                prior.push(file.clone());
                check_files(&prior)?;
                Ok(Update::Uploaded(file))
            }
        }
    }
}

#[cfg(test)]
#[path = "project/tests.rs"]
mod tests;
