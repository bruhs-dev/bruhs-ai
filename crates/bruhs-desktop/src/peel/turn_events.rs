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
        let DesktopPermissionRequest {
            id, input, ticket, ..
        } = request;
        let request_id = id.clone();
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
        question.map_or_else(
            || Event::Blocked("This question could not be opened.".into()),
            Event::Permission,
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
