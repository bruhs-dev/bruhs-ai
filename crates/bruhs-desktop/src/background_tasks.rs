use bruhs_core::{BackgroundTask, TaskStatus};

/// The three metadata fields shown in a desktop background task. Other fields
/// may contain tool arguments and never belong in the task caption.
pub fn subtitle(task: &BackgroundTask) -> Option<String> {
    let parts: Vec<_> = ["swarm_title", "model", "workspace"]
        .into_iter()
        .filter_map(|key| task.meta.get(key)?.as_str())
        .map(str::trim)
        .filter(|&value| !value.is_empty() && value != "inherit")
        .collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// Running tasks show their start, completed tasks their end when reported.
pub fn timestamp_ms(task: &BackgroundTask) -> Option<i64> {
    if task.status == TaskStatus::Running {
        Some(task.started_at)
    } else {
        task.ended_at
    }
}

#[cfg(test)]
mod tests;
