//! Deliver scheduled turns into the original chat. Save the cursor with the
//! transcript so a host restart or a replay cannot duplicate a reply.
use super::*;
use crate::app_state::spawn_tokio;
use crate::views::chat::{Message, TurnState};
use crate::views::reactive_automations::DesktopTaskActivity;
use bruhs_models::reactive::{DesktopTaskTurn, RunStatus};

impl Workspace {
    pub(super) fn read_scheduled_replies(
        &mut self,
        activity: &DesktopTaskActivity,
        cx: &mut Context<'_, Self>,
    ) {
        // Keep the confirmation accurate after a restart while the host is offline.
        let links = activity
            .links
            .iter()
            .filter(|(id, _)| {
                self.threads.iter().any(|thread| &thread.id == *id)
                    || self
                        .archived_threads
                        .iter()
                        .any(|thread| thread.id() == id.as_str())
            })
            .map(|(id, tasks)| (id.clone(), tasks.clone()))
            .collect();
        if self.desktop_task_links != links {
            self.desktop_task_links = links;
            self.persist(cx);
        }
        for (id, latest) in &activity.threads {
            let Some(thread) = self.threads.iter().find(|t| &t.id == id) else {
                continue;
            };
            let key = format!("{}/{}", activity.store, id);
            let after = self
                .desktop_task_cursors
                .get(&key)
                .copied()
                .unwrap_or_default();
            if after >= *latest
                || thread.chat.read(cx).is_streaming
                || !self.reading_desktop_tasks.insert(key.clone())
            {
                continue;
            }
            let client = meetings_client();
            let id = id.clone();
            let latest = *latest;
            cx.spawn(async move |workspace, cx| {
                let mut cursor = after;
                while cursor < latest {
                    let target = id.clone();
                    let client = client.clone();
                    let response = cx
                        .update(|cx| {
                            spawn_tokio(cx, async move {
                                client.desktop_task_turns(&target, cursor).await
                            })
                        })
                        .await;
                    let Ok(turns) = response else { break };
                    if turns.is_empty() {
                        break;
                    }
                    let Some(applied) = workspace
                        .update(cx, |ws, cx| {
                            ws.apply_scheduled_replies(&id, &key, turns, cx)
                        })
                        .ok()
                        .flatten()
                    else {
                        break;
                    };
                    if applied <= cursor {
                        break;
                    }
                    cursor = applied;
                }
                let _ = workspace.update(cx, |ws, _| {
                    ws.reading_desktop_tasks.remove(&key);
                });
            })
            .detach();
        }
    }

    fn apply_scheduled_replies(
        &mut self,
        id: &str,
        key: &str,
        turns: Vec<DesktopTaskTurn>,
        cx: &mut Context<'_, Self>,
    ) -> Option<i64> {
        let thread = self.threads.iter_mut().find(|t| t.id == id)?;
        if thread.chat.read(cx).is_streaming {
            return None;
        }
        let mut cursor = self
            .desktop_task_cursors
            .get(key)
            .copied()
            .unwrap_or_default();
        let previous = cursor;
        thread.chat.update(cx, |chat, cx| {
            for turn in turns {
                if turn.sequence <= cursor || turn.run.thread_id.as_str() != id {
                    continue;
                }
                let run = turn.run;
                let started = run.created_at.as_millis();
                let ended = run.updated_at.as_millis();
                let prompt = run.owner_message.as_deref().unwrap_or(&run.prompt);
                let mut request = Message::user(format!("{}\n\n{prompt}", turn.title));
                request.started_at_ms = Some(started);
                let mut answer = Message::assistant_streaming(started, Some(turn.model.clone()));
                answer.content = run.result.unwrap_or_default().into();
                answer.completed_at_ms = Some(ended);
                answer.state = if run.status == RunStatus::Failed {
                    TurnState::Failed {
                        error: run
                            .error
                            .unwrap_or_else(|| "The scheduled task failed.".into()),
                    }
                } else {
                    TurnState::Finished
                };
                // A later interactive turn already owns the current session.
                let newer = chat
                    .messages
                    .iter()
                    .rev()
                    .find_map(|m| m.completed_at_ms)
                    .is_some_and(|time| time > ended);
                chat.insert_scheduled_exchange(request, answer);
                if !newer && chat.model_id == turn.model && run.status == RunStatus::Completed {
                    if let Some(session) = run.session_id {
                        chat.session_id = Some(session);
                        chat.session_provider = Some(AgentProvider::for_model(&turn.model));
                        chat.fresh_session = false;
                        chat.import_context = None;
                    } else {
                        chat.session_id = None;
                        chat.session_provider = None;
                        chat.fresh_session = true;
                        chat.import_context = chat.conversation_context(&chat.messages);
                    }
                }
                thread.updated_at_ms = thread.updated_at_ms.max(run.updated_at);
                cursor = turn.sequence;
            }
            if cursor != previous {
                cx.notify();
            }
        });
        if cursor == previous {
            return Some(cursor);
        }
        self.desktop_task_cursors.insert(key.to_owned(), cursor);
        if self.active_thread_id.as_deref() != Some(id) {
            self.unread_thread_ids.insert(id.to_owned());
        }
        self.persist_and_notify(cx);
        Some(cursor)
    }
}

#[cfg(test)]
mod tests;
