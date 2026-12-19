use super::server_client::{ServerClient, ServerError};
use bruhs_models::{ids::ThreadId, reactive::ReactiveCommand};
use bruhs_peel::chat::TaskThreadHost;
use std::collections::BTreeSet;
use tokio::runtime::Handle;

pub(super) struct Host {
    pub(super) runtime: Handle,
}

impl TaskThreadHost for Host {
    fn delete(&self, thread_id: &str, tasks: &BTreeSet<String>) -> Result<(), String> {
        let thread_id = ThreadId::try_from(thread_id).map_err(|error| error.to_string())?;
        let command = ReactiveCommand::DeleteTaskThread {
            thread_id,
            linked_tasks: tasks.clone(),
        };
        self.runtime
            .block_on(ServerClient::workbench_client().reactive_command(&command))
            .map(drop)
            .map_err(reason)
    }
}

fn reason(error: ServerError) -> String {
    let detail = match &error {
        ServerError::Status { body, .. } => serde_json::from_str::<serde_json::Value>(body)
            .ok()
            .and_then(|value| {
                value
                    .get("error")
                    .and_then(serde_json::Value::as_str)
                    .filter(|detail| !detail.is_empty())
                    .map(str::to_string)
            }),
        _ => None,
    };
    detail.unwrap_or_else(|| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::{reason, Host, ServerError, TaskThreadHost};

    fn status(body: &str) -> ServerError {
        ServerError::Status {
            request: "Delete conversation".into(),
            code: reqwest::StatusCode::CONFLICT,
            body: body.into(),
        }
    }

    #[test]
    fn the_server_reason_reads_like_the_desktop_dialog() {
        assert_eq!(
            reason(status(r#"{"error":"The task is running."}"#)),
            "The task is running."
        );
        assert_eq!(reason(status("not json")), "Delete conversation → 409");
        assert_eq!(
            reason(status(r#"{"error":""}"#)),
            "Delete conversation → 409"
        );
    }

    #[test]
    fn an_invalid_thread_id_never_reaches_the_server() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let host = Host {
            runtime: runtime.handle().clone(),
        };
        assert!(host.delete("", &Default::default()).is_err());
    }
}
