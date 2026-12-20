use super::*;
use bruhs_core::mobile::authority::MobileLease;
use bruhs_models::Uuid;
use bruhs_peel::phone::{ScratchJob, ScratchResult};
use std::collections::HashMap;
use tokio::task::JoinSet;

#[derive(Default)]
pub(super) struct Folders {
    jobs: JoinSet<Option<(MobileLease, ScratchResult)>>,
    ready: Option<(MobileLease, ScratchResult)>,
}

impl Folders {
    pub(super) fn busy(&self) -> bool {
        self.jobs.len() >= 4
    }

    pub(super) fn start(&mut self, runtime: &Handle, lease: MobileLease, job: ScratchJob) {
        self.jobs.spawn_blocking_on(
            move || {
                lease.check(MobileScope::LinkedDrafts).ok()?;
                Some((lease, job.run()))
            },
            runtime,
        );
    }

    pub(super) fn poll(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        if self.jobs.is_empty() {
            return Poll::Pending;
        }
        self.ready = ready!(self.jobs.poll_join_next(cx))
            .and_then(Result::ok)
            .flatten();
        Poll::Ready(())
    }

    pub(super) fn finish(
        &mut self,
        workspace: &mut Workspace<'_>,
        projects: &mut HashMap<Uuid, Projects>,
    ) -> bool {
        let Some((lease, result)) = self.ready.take() else {
            return false;
        };
        let Some(device) = projects.get_mut(&lease.id()) else {
            return false;
        };
        lease
            .with_scope(MobileScope::LinkedDrafts, || {
                device.finish_scratch(workspace, result)
            })
            .is_ok()
    }
}
