use super::server_client::{backup::Wiped, ServerClient, ServerError};
use bruhs_models::backup::{
    self as model, ApplyRestore, BackupApp, BackupOverview, CreateBackup, OpenBackup, OpenSource,
    RestoreSource,
};
use bruhs_peel::{BackupHost, BackupReply as Reply, BackupRequest as Request};
use tokio::runtime::Handle;

pub(super) struct Host(pub(super) Handle);

impl BackupHost for Host {
    fn call(&self, request: Request) -> Result<Reply, String> {
        let client = ServerClient::workbench_client()
            .local_owner_client()
            .map_err(|_| model::OWNER_ONLY_BACKUP.to_owned())?;
        let overview = matches!(request, Request::Overview);
        self.0.block_on(execute(&client, request)).map_err(|error| {
            if overview && error.is_not_found() {
                model::SERVICE_TOO_OLD.to_owned()
            } else {
                error.backup_message()
            }
        })
    }

    fn relaunch(&self) -> Result<(), String> {
        use objc2::{sel, MainThreadMarker};
        use objc2_app_kit::NSApplication;
        use objc2_foundation::NSObjectNSDelayedPerforming;
        let main = MainThreadMarker::new().ok_or(model::RESTORE_PENDING)?;
        super::restore_relaunch::start_replacement()
            .map_err(|_| model::RESTORE_PENDING.to_owned())?;
        let app = NSApplication::sharedApplication(main);
        // SAFETY: AppKit accepts a nil sender for terminate: on the main run loop.
        unsafe {
            app.performSelector_withObject_afterDelay(sel!(terminate:), None, 0.0);
        }
        Ok(())
    }
}

async fn before_replace(client: &ServerClient) -> Result<BackupOverview, ServerError> {
    let current = client.backup_overview().await?;
    if !current.supported
        || current.pending.is_some()
        || current
            .job
            .as_ref()
            .is_some_and(|j| model::job_line(&j.state).is_some())
    {
        Err(ServerError::Invalid(model::BACKUP_BUSY))
    } else {
        Ok(current)
    }
}

async fn execute(client: &ServerClient, request: Request) -> Result<Reply, ServerError> {
    let gone = ServerError::Invalid(model::GONE);
    match request {
        Request::Overview => {
            let overview = client.backup_overview().await?;
            let status = if overview.supported {
                client.restore_status().await.unwrap_or_default()
            } else {
                Default::default()
            };
            Ok(Reply::Overview(Box::new(overview), status))
        }
        Request::Make {
            destination,
            password,
            options,
            overwrite,
        } => {
            let destination = destination
                .to_str()
                .ok_or(ServerError::Invalid(model::INVALID_REQUEST))?
                .to_owned();
            let body = Wiped(CreateBackup {
                destination,
                options,
                overwrite,
                app: BackupApp::Desktop,
                password: password.into_unprotected(),
            });
            client.create_backup(&body).await.map(Reply::Job)
        }
        Request::Open { file, password } => {
            let path = file
                .to_str()
                .ok_or(ServerError::Invalid(model::INVALID_REQUEST))?
                .to_owned();
            let body = Wiped(OpenBackup {
                source: OpenSource::Path { path },
                password: password.into_unprotected(),
            });
            client.open_backup(&body).await.map(Reply::Job)
        }
        Request::Job(id) => {
            let job = client.backup_job(&id).await?;
            if job.id != id {
                return Err(gone);
            }
            Ok(Reply::Job(job))
        }
        Request::Cancel(id) => {
            client.cancel_backup_job(&id).await?;
            client.backup_job(&id).await.and_then(|job| {
                if job.id == id {
                    Ok(Reply::Job(job))
                } else {
                    Err(gone)
                }
            })
        }
        Request::Discard(id) => {
            client.discard_staged(&id).await?;
            Ok(Reply::Changed)
        }
        Request::Delete(set) => {
            if !before_replace(client).await?.pre_restores.contains(&set) {
                return Err(gone);
            }
            client.delete_kept(&set.stamp).await?;
            Ok(Reply::Changed)
        }
        Request::Replace(preview) => {
            let current = before_replace(client).await?;
            if !model::valid_id(&preview.id)
                || current.staged.as_ref().map(|s| &s.preview) != Some(&preview)
            {
                return Err(gone);
            }
            apply(client, RestoreSource::Staged { id: preview.id }).await
        }
        Request::PutBack(set) => {
            if !model::valid_stamp(&set.stamp)
                || !before_replace(client).await?.pre_restores.contains(&set)
            {
                return Err(gone);
            }
            apply(client, RestoreSource::PreRestore { stamp: set.stamp }).await
        }
    }
}

async fn apply(client: &ServerClient, source: RestoreSource) -> Result<Reply, ServerError> {
    client
        .apply_restore(&ApplyRestore {
            source,
            replace: true,
            from_desktop: true,
        })
        .await?;
    Ok(Reply::Accepted)
}

#[cfg(test)]
#[path = "backup/tests.rs"]
mod tests;
