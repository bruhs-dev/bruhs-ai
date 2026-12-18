use super::*;
use bruhs_core::mobile::{authority::MobileLease, diff, MobileResponder};
use bruhs_models::mobile::{MobileReadReply, MobileTextPage};
use tokio::task::JoinSet;

#[derive(Default)]
pub(super) struct Diffs {
    tasks: JoinSet<Page>,
    ready: Option<Page>,
}

struct Page {
    lease: MobileLease,
    respond: MobileResponder<MobileReadReply>,
    thread: String,
    project: String,
    result: MobileResult<MobileTextPage>,
}

fn changed() -> MobileError {
    MobileError::Conflict("The project chat changed. Reload its diff on your phone.".into())
}

impl Diffs {
    pub(super) fn start(
        &mut self,
        runtime: &Handle,
        workspace: &Workspace<'_>,
        lease: MobileLease,
        read: MobileRead,
        mut respond: MobileResponder<MobileReadReply>,
    ) {
        let MobileRead::Diff {
            thread_id: thread,
            offset,
            revision,
        } = read
        else {
            let _ = respond.send(Err(MobileError::Forbidden));
            return;
        };
        if self.tasks.len() >= 2 {
            let _ = respond.send(Err(MobileError::Unavailable));
            return;
        }
        let source = lease
            .with_scope(MobileScope::Diff, || {
                workspace.visible_project(&thread).map(str::to_owned)
            })
            .and_then(|project| project.ok_or_else(changed));
        let project = match source {
            Ok(project) => project,
            Err(error) => {
                let _ = respond.send(Err(error));
                return;
            }
        };
        self.tasks.spawn_on(
            async move {
                let result = respond
                    .run_read(
                        &lease,
                        MobileScope::Diff,
                        diff::read(project.as_ref(), offset, revision.as_deref()),
                    )
                    .await;
                Page {
                    lease,
                    respond,
                    thread,
                    project,
                    result,
                }
            },
            runtime,
        );
    }

    pub(super) fn poll(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        if self.ready.is_some() {
            return Poll::Ready(());
        }
        while let Poll::Ready(Some(task)) = self.tasks.poll_join_next(cx) {
            if let Ok(page) = task {
                self.ready = Some(page);
                return Poll::Ready(());
            }
        }
        Poll::Pending
    }

    pub(super) fn finish(&mut self, workspace: &Workspace<'_>) {
        let Some(Page {
            lease,
            respond,
            thread,
            project,
            result,
        }) = self.ready.take()
        else {
            return;
        };
        if respond.is_closed() {
            return;
        }
        let reply = lease
            .with_scope(MobileScope::Diff, || {
                if workspace.visible_project(&thread) != Some(project.as_str()) {
                    return Err(changed());
                }
                result.map(MobileReadReply::Text)
            })
            .and_then(|reply| reply);
        let _ = respond.send(reply);
    }
}
