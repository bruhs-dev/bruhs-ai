use super::*;
use bruhs_core::mobile::{authority::MobileLease, MobileResponder};
use bruhs_models::{mobile::MobileReadReply, Uuid};
use bruhs_peel::phone::Choices;
use std::{collections::HashMap, time::Instant};

const VALID: Duration = Duration::from_secs(120);

#[derive(Default)]
pub(super) struct Models {
    loading: Option<JoinHandle<Loaded>>,
    ready: Option<Loaded>,
    offered: HashMap<Uuid, (Instant, Choices)>,
}

struct Loaded {
    lease: MobileLease,
    respond: MobileResponder<MobileReadReply>,
    choices: std::io::Result<Choices>,
}

fn reload() -> MobileError {
    MobileError::Conflict("Refresh the model list for this project chat.".into())
}

impl Models {
    pub(super) fn start(
        &mut self,
        runtime: &Handle,
        workspace: &Workspace<'_>,
        lease: MobileLease,
        source: bruhs_peel::phone::ModelSource,
        respond: MobileResponder<MobileReadReply>,
    ) {
        if self.loading.is_some() || self.ready.is_some() {
            let _ = respond.send(Err(MobileError::Unavailable));
            return;
        }
        let load = lease
            .with_scope(MobileScope::Prompt, || workspace.load_models(source))
            .and_then(|load| load.ok_or_else(reload));
        match load {
            Ok(load) => {
                self.forget(lease.id());
                self.loading = Some(runtime.spawn_blocking(move || Loaded {
                    lease,
                    respond,
                    choices: load(),
                }));
            }
            Err(error) => {
                let _ = respond.send(Err(error));
            }
        }
    }

    pub(super) fn poll(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        let Some(job) = &mut self.loading else {
            return Poll::Pending;
        };
        let done = ready!(Pin::new(job).poll(cx));
        self.loading = None;
        self.ready = done.ok();
        Poll::Ready(())
    }

    pub(super) fn finish(
        &mut self,
        workspace: &mut Workspace<'_>,
        projects: &HashMap<Uuid, Projects>,
    ) {
        let Some(Loaded {
            lease,
            respond,
            choices,
        }) = self.ready.take()
        else {
            return;
        };
        if respond.is_closed() {
            return;
        }
        let result = lease
            .with_scope(MobileScope::Prompt, || {
                let choices = choices.map_err(|_| MobileError::Unavailable)?;
                let reply = workspace
                    .for_device(projects.get(&lease.id()))
                    .models(&choices)
                    .ok_or_else(reload)?;
                self.offered.retain(|_, (at, _)| at.elapsed() < VALID);
                self.offered.insert(lease.id(), (Instant::now(), choices));
                Ok(reply)
            })
            .and_then(|reply| reply);
        if respond.send(result).is_err() {
            self.forget(lease.id());
        }
    }

    pub(super) fn choices(&self, id: Uuid) -> Option<&Choices> {
        let (at, choices) = self.offered.get(&id)?;
        (at.elapsed() < VALID).then_some(choices)
    }

    pub(super) fn forget(&mut self, id: Uuid) {
        self.offered.remove(&id);
    }
}
