use super::server_client::{ServerClient, ServerError};
use bruhs_models::logic::{
    attachments::MAX_FILE_BYTES,
    rich_response::{widget_state_key, WidgetState},
};
use bruhs_peel::chat::{ExportWidget, WidgetSource};
use std::borrow::Cow;

pub(super) struct Host(pub(super) tokio::runtime::Handle);

impl bruhs_peel::WidgetHost for Host {
    fn load(&self, widget: &ExportWidget) -> Result<(String, WidgetState), String> {
        self.0
            .block_on(load(&ServerClient::workbench_client(), widget))
            .map_err(|error| error.to_string())
    }

    fn save(&self, key: &str, state: &WidgetState) -> Result<(), String> {
        self.0
            .block_on(save(&ServerClient::workbench_client(), key, state))
            .map_err(|error| error.to_string())
    }
}

async fn load(
    client: &ServerClient,
    widget: &ExportWidget,
) -> Result<(String, WidgetState), ServerError> {
    let html = match &widget.source {
        WidgetSource::Html(html) => Cow::Borrowed(html.as_str()),
        WidgetSource::Artifact(id) => {
            if !bruhs_models::Uuid::parse_str(id).is_ok_and(|uuid| uuid.to_string() == *id) {
                return Err(ServerError::Invalid(
                    "Artifact IDs must be canonical UUIDs.",
                ));
            }
            let artifact = client.rich_artifact(id).await?;
            if artifact.id != *id {
                return Err(ServerError::Invalid(
                    "The server returned a different artifact.",
                ));
            }
            Cow::Owned(artifact.html)
        }
    };
    if u64::try_from(html.len()).unwrap_or(u64::MAX) > MAX_FILE_BYTES {
        return Err(ServerError::Invalid("Widget HTML exceeds 50 MiB."));
    }
    if html.trim().is_empty() {
        return Err(ServerError::Invalid("The widget HTML is empty."));
    }
    let key = widget_state_key(&widget.scope, &html);
    let state = client.widget_state(&key).await?;
    state.validate().map_err(ServerError::Invalid)?;
    Ok((html.into_owned(), state))
}

async fn save(client: &ServerClient, key: &str, state: &WidgetState) -> Result<(), ServerError> {
    if key.len() != 64 || !key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return Err(ServerError::Invalid("Invalid widget state key."));
    }
    state.validate().map_err(ServerError::Invalid)?;
    client.save_widget_state(key, state).await
}

#[cfg(test)]
#[path = "widgets/tests.rs"]
mod tests;
