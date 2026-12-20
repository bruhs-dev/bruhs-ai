use super::{Cancel, ProviderTurn};
use bruhs_core::PermissionResolveError;
use bruhs_desktop::turn::DesktopPermissionRequest;
use bruhs_models::secrets::SecretRequest;
use bruhs_peel::chat::{self, Event};
use std::sync::Arc;

#[cfg(test)]
#[path = "turn_events/tests.rs"]
mod tests;

pub(super) fn usage(usage: bruhs_core::UsageInfo) -> bruhs_models::api::UsageInfo {
    let bruhs_core::UsageInfo {
        input_tokens,
        output_tokens,
        cache_read_input_tokens,
        cache_creation_input_tokens,
        context_tokens,
    } = usage;
    bruhs_models::api::UsageInfo {
        input_tokens,
        output_tokens,
        cache_read_input_tokens,
        cache_creation_input_tokens,
        context_tokens,
    }
}

impl ProviderTurn {
    pub(super) fn question(&self, request: DesktopPermissionRequest) -> Event {
        let Some(thread) = self.thread.clone() else {
            return Event::Blocked("This conversation could not be identified.".into());
        };
        let runtime = self.runtime.clone();
        let app = self.app.clone();
        let run = self.run.clone();
        let card = request.clone();
        let DesktopPermissionRequest {
            id, input, ticket, ..
        } = request;
        let request_id = id.clone();
        let file_thread = thread.clone();
        let question = chat::Permission::question(request_id, input, move |reply| {
            let thread = thread.clone();
            let id = id.clone();
            let ticket = ticket.clone();
            let run = run.clone();
            let app = app.clone();
            let task = runtime.spawn(async move {
                let answered = match &ticket {
                    Some(ticket) => {
                        app.answer_reviewed_question(&thread, &id, ticket, reply)
                            .await
                    }
                    None => app.answer_question(&thread, &id, reply).await,
                };
                match answered {
                    Ok(()) => {
                        run.answered(&id);
                        true
                    }
                    Err(PermissionResolveError::UnknownRequest) => true,
                    Err(_) => false,
                }
            });
            async move {
                let _cancel = Cancel(task.abort_handle());
                task.await.unwrap_or(false)
            }
        });
        let Some(question) = question else {
            return self.permission(card);
        };
        let app = self.app.clone();
        let runtime = self.runtime.clone();
        Event::Permission(
            question.with_question_files(file_thread, move |upload, source| {
                let app = app.clone();
                let task = runtime.spawn(async move {
                    let bytes = match source {
                        chat::QuestionFile::Remove => {
                            return match app.remove_question_file(&upload).await {
                                Ok(()) | Err(PermissionResolveError::UnknownRequest) => Ok(()),
                                Err(error) => Err(error.to_string()),
                            }
                        }
                        chat::QuestionFile::Path(path) => tokio::task::spawn_blocking(move || {
                            bruhs_desktop::turn::read_question_file(&path)
                        })
                        .await
                        .map_err(|_| {
                            bruhs_models::logic::attachments::COULD_NOT_READ.to_owned()
                        })??,
                        chat::QuestionFile::Clipboard(bytes) => bytes,
                    };
                    app.upload_desktop_question_file(upload, bytes)
                        .await
                        .map(|_| ())
                        .map_err(|e| e.to_string())
                });
                let cancel = Cancel(task.abort_handle());
                async move {
                    let _cancel = cancel;
                    task.await
                        .map_err(|_| "The attachment was interrupted.".to_owned())?
                }
            }),
        )
    }

    pub(super) fn permission(&self, request: DesktopPermissionRequest) -> Event {
        let runtime = self.runtime.clone();
        let app = self.app.clone();
        let run = self.run.clone();
        let request = Arc::new(request);
        let delivery = request.clone();
        Event::Permission(chat::Permission::new(
            request.id.clone(),
            &request.tool,
            &request.input,
            move |approved| {
                let request = delivery.clone();
                let run = run.clone();
                let app = app.clone();
                let task = runtime.spawn(async move {
                    if request.respond(&app, approved).await.is_err() {
                        return false;
                    }
                    run.answered(&request.id);
                    true
                });
                async move {
                    let _cancel = Cancel(task.abort_handle());
                    task.await.unwrap_or(false)
                }
            },
        ))
    }

    pub(super) fn secret(&self, request: SecretRequest) -> Event {
        use bruhs_core::secrets::SecretError;
        use chat::SecretOutcome as Outcome;
        let runtime = self.runtime.clone();
        let app = self.app.clone();
        let thread = request.thread_id.clone();
        let id = request.id.clone();
        Event::Secret(chat::Secret::new(request, move |decision| {
            let thread = thread.clone();
            let id = id.clone();
            let app = app.clone();
            let task = runtime.spawn(async move {
                match app.secrets().resolve(&thread, &id, decision).await {
                    Ok(true) | Err(SecretError::NotPending) => Outcome::Resolved,
                    Ok(false) => Outcome::Forgotten,
                    Err(error) => Outcome::Failed(error.to_string()),
                }
            });
            async move {
                let _cancel = Cancel(task.abort_handle());
                task.await.unwrap_or_else(|_| {
                    Outcome::Failed("The credential decision could not be delivered.".into())
                })
            }
        }))
    }
}
