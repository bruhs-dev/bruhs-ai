use super::*;
use bruhs_models::{
    crew::{agent_run_level, event_policy_line},
    logic::workflow_review,
    AgentAccess, AgentDomain,
};
use bruhs_ui::calendar::{local_offset_minutes_east, wall_clock_from_instant};
use peel::{TextBuffer, TextSnapshot};

pub(super) fn time(ms: i64) -> String {
    wall_clock_from_instant(ms, local_offset_minutes_east).map_or_else(
        || "Unknown time".into(),
        |t| t.format("%b %-d, %Y · %H:%M").to_string(),
    )
}

pub(super) fn schedule(kind: &SourceKind) -> String {
    match kind {
        SourceKind::Schedule { every_ms } => {
            for (factor, unit) in [(86_400_000, "day"), (3_600_000, "hour"), (60_000, "minute")] {
                if every_ms.is_multiple_of(factor) {
                    let n = every_ms / factor;
                    return if n == 1 {
                        format!("Every {unit}")
                    } else {
                        format!("Every {n} {unit}s")
                    };
                }
            }
            format!("Every {} seconds", format_interval_seconds(*every_ms))
        }
        SourceKind::Calendar {
            times,
            weekdays,
            time_zone,
        } => describe_calendar(times, weekdays, time_zone),
        SourceKind::Once { due_at } => format!("Once · {}", time(due_at.as_millis())),
        _ => source_label(kind).to_owned(),
    }
}

struct Detail(TextBuffer);
impl Detail {
    fn new(title: &str) -> Self {
        let mut text = TextBuffer::default();
        text.push_styled(title, appearance::theme().heading);
        Self(text)
    }
    fn section(&mut self, name: &str, content: &str) {
        self.0.push("\n\n");
        self.0.push_styled(name, appearance::theme().secondary);
        self.0.push("\n");
        self.0.push(content);
    }
    fn finish(&self) -> TextSnapshot {
        self.0.snapshot().start_at_top(true)
    }
}

pub(super) fn grants(local: &AutomationState) -> TextSnapshot {
    let mut detail = Detail::new(workflow_review::CAPABILITY_GRANTS);
    for domain in AgentDomain::ALL {
        let access = match (
            local.permissions.allows(domain, AgentAccess::Read),
            local.permissions.allows(domain, AgentAccess::Write),
        ) {
            (true, true) => "Read and write",
            (true, false) => "Read only",
            (false, true) => "Write only",
            (false, false) => "No access",
        };
        detail.section(domain.label(), access);
    }
    detail.finish()
}

pub(super) fn local(data: &AutomationState, index: usize, history: bool) -> TextSnapshot {
    let workflow = &data.workflows[index];
    let mut detail = Detail::new(&workflow.title);
    if history {
        let mut empty = true;
        for event in data
            .audit
            .iter()
            .rev()
            .filter(|e| e.workflow_id.as_ref() == Some(&workflow.id))
        {
            detail.section(&time(event.occurred_at_ms), &event.message);
            empty = false;
        }
        if empty {
            detail.section("History", "No recorded events.");
        }
    } else {
        detail.section(
            &format!("{:?}", workflow.status),
            &time(workflow.updated_at_ms),
        );
        for job in data.jobs.iter().filter(|j| j.workflow_id == workflow.id) {
            detail.section(
                "Background job",
                &workflow_review::job_status(job.status, job.next_step),
            );
        }
        for (i, step) in workflow.steps.iter().enumerate() {
            detail.section(
                &format!("Step {} · {:?}", i + 1, step.status),
                &step.operation.summary(),
            );
        }
        let blocked = workflow_review::blocked_domains(data, &workflow.id);
        if !blocked.is_empty() {
            detail.section(
                "Missing write access",
                &blocked
                    .iter()
                    .map(|d| d.label())
                    .collect::<Vec<_>>()
                    .join(", "),
            );
        }
    }
    detail.finish()
}

pub(super) fn task(
    snapshot: &ReactiveSnapshot,
    task: &AutomationSetup,
    review: Option<&Intent>,
    selected: Option<&TaskThreadChoice>,
) -> TextSnapshot {
    let mut detail = Detail::new(task.title());
    if matches!(review, Some(Intent::Delete)) {
        detail.section(
            "Delete schedule",
            "This permanently removes the schedule. The agent and its past runs stay available.",
        );
        detail.section("Project", &task.agent.project_path);
        detail.section("Trigger", &schedule(&task.source.kind));
        return detail.finish();
    }
    let manual = matches!(review, Some(Intent::Run(_)));
    if manual {
        let message = if task.enabled() {
            "Run now without changing the regular schedule."
        } else {
            "Run now and leave the schedule paused."
        };
        detail.section("One-time run", message);
    } else if review.is_none() {
        if let Some(run) = snapshot
            .runs
            .iter()
            .filter(|r| {
                r.agent_id == task.agent.id
                    && r.subscription_id.as_ref() == Some(&task.subscription.id)
                    && r.trigger == Some(RunTrigger::ManualTask)
            })
            .max_by_key(|r| r.created_at)
        {
            detail.section(
                "Last manual run",
                &format!(
                    "{} · {}",
                    run_label(run.status),
                    time(run.created_at.as_millis())
                ),
            );
        }
    }
    detail.section("Trigger", &schedule(&task.source.kind));
    detail.section("Project", &task.agent.project_path);
    let model = service::model(snapshot, task);
    detail.section("Model", model);
    let level = agent_run_level(Some(snapshot), &task.agent.id, model);
    if manual {
        detail.section("Access", bruhs_models::crew::access_summary(level));
    } else {
        detail.section(
            "Access",
            &event_policy_line(task.subscription.auto_run, level),
        );
    }
    detail.section("Conversation", task.subscription.task_conversation.label());
    if let Some(choice) = selected.or_else(|| service::destination(snapshot, task)) {
        detail.section("Thread", threads::title(choice));
        detail.section("Thread ID", choice.thread_id.as_str());
    }
    detail.section(
        "Task workspace",
        &bruhs_ui::calendar::schedule::workspace_summary(&task.subscription.task_checkout),
    );
    if review.is_none() {
        if let Some(next) = snapshot
            .next_run_by_source
            .as_ref()
            .and_then(|map| map.get(&task.source.id))
            .filter(|_| task.enabled())
        {
            detail.section("Next run", &time(next.as_millis()));
        }
    }
    detail.section("Agent instructions", &task.agent.instructions);
    detail.section("Task instructions", &task.subscription.instructions);
    if let Some(prompt) = &task.subscription.webhook_prompt {
        detail.section("Webhook prompt", prompt);
    }
    detail.finish()
}

pub(super) fn history(task: &AutomationSetup, runs: &[ReactiveRun]) -> TextSnapshot {
    let mut detail = Detail::new(task.title());
    let mut matches: Vec<_> = runs
        .iter()
        .filter(|run| {
            run.agent_id == task.agent.id
                && run.subscription_id.as_ref() == Some(&task.subscription.id)
        })
        .collect();
    matches.sort_by_key(|run| std::cmp::Reverse(run.updated_at));
    if matches.is_empty() {
        detail.section("Run history", "No recent runs for this automation.");
    }
    for run in matches {
        detail.section(&time(run.updated_at.as_millis()), run_label(run.status));
        if let Some(result) = &run.result {
            detail.section("Result", result);
        }
        if run.error.is_some() {
            detail.section("Error", "The background service reported a problem.");
        }
    }
    detail.finish()
}
