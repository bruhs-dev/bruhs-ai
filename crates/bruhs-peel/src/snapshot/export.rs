use super::*;
use crate::chat::{ExportWidget, WidgetSource};
use bruhs_models::logic::rich_response::{response_blocks, ArtifactBlock, ResponseBlock};
use std::collections::BTreeSet;

fn artifact_blocks(text: &str) -> Vec<ArtifactBlock> {
    let mut blocks: Vec<_> = response_blocks(text, false)
        .into_iter()
        .filter_map(|block| match block {
            ResponseBlock::Artifact(artifact) => Some(artifact),
            _ => None,
        })
        .collect();
    if blocks.is_empty() {
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(text) {
            let parts = value.get("content").and_then(serde_json::Value::as_array);
            for part in parts.into_iter().flatten() {
                if let Some(text) = part.get("text").and_then(serde_json::Value::as_str) {
                    blocks.extend(artifact_blocks(text));
                }
            }
        }
    }
    blocks
}

fn publications(message: &StoredMessage) -> Vec<ArtifactBlock> {
    let mut seen = BTreeSet::new();
    message
        .tool_calls
        .iter()
        .filter(|call| !call.is_error && call.tool.ends_with("publish_artifact"))
        .filter_map(|call| call.output.as_deref())
        .flat_map(artifact_blocks)
        .filter(|artifact| seen.insert(artifact.id.clone()))
        .collect()
}

pub(super) fn unquoted_publications(message: &StoredMessage) -> Vec<ArtifactBlock> {
    let mut published = publications(message);
    if !published.is_empty() && message.content.contains("bruhs-artifact") {
        let echoed: BTreeSet<_> = artifact_blocks(&message.content)
            .into_iter()
            .map(|artifact| artifact.id)
            .collect();
        published.retain(|artifact| !echoed.contains(&artifact.id));
    }
    published
}

fn export_markdown(message: &StoredMessage) -> String {
    let mut markdown = message.content.clone();
    for artifact in unquoted_publications(message) {
        if let Ok(json) = serde_json::to_string(&artifact) {
            markdown.push_str(&format!("\n\n```bruhs-artifact\n{json}\n```"));
        }
    }
    markdown
}

pub(super) fn widget(
    thread_id: &str,
    started: i64,
    index: usize,
    block: usize,
    source: WidgetSource,
) -> ExportWidget {
    let scope = match &source {
        WidgetSource::Html(_) => format!("{thread_id}/{started}/{index}/{block}"),
        WidgetSource::Artifact(id) => format!("{thread_id}/{started}/{index}/0/artifact/{id}"),
    };
    ExportWidget { scope, source }
}

impl History {
    pub(crate) fn exportable(&self, index: usize) -> bool {
        self.messages.get(index).is_some_and(|message| {
            message.has_meta()
                && (!message.content.trim().is_empty() || !publications(message).is_empty())
        })
    }

    pub(crate) fn export(
        &self,
        index: usize,
        thread_id: &str,
    ) -> Option<(String, Vec<ExportWidget>)> {
        if !self.exportable(index) {
            return None;
        }
        let message = &self.messages[index];
        let markdown = export_markdown(message);
        let started = message.started_at_ms.unwrap_or_default();
        let widgets = response_blocks(&markdown, false)
            .into_iter()
            .filter(
                |block| !matches!(block, ResponseBlock::Markdown(text) if text.trim().is_empty()),
            )
            .enumerate()
            .filter_map(|(block, content)| match content {
                ResponseBlock::Html(html) => Some(widget(
                    thread_id,
                    started,
                    index,
                    block,
                    WidgetSource::Html(html.html),
                )),
                ResponseBlock::Artifact(artifact) => Some(widget(
                    thread_id,
                    started,
                    index,
                    block,
                    WidgetSource::Artifact(artifact.id),
                )),
                _ => None,
            })
            .collect();
        Some((markdown, widgets))
    }
}

#[cfg(test)]
mod tests;
