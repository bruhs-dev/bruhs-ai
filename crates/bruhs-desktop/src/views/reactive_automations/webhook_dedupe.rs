//! Request-key fields shared by the task editor and the automation form.
use super::*;

pub(super) struct DedupeFields {
    pub(super) replay: Entity<InputState>,
    pub(super) collapse: Entity<InputState>,
    pub(super) seconds: Entity<InputState>,
}

impl DedupeFields {
    pub(super) fn new(saved: &WebhookDedupe, window: &mut Window, cx: &mut App) -> Self {
        let mut input = |value: &str, hint: &'static str| {
            cx.new(|cx| {
                let mut input = InputState::new(window, cx).placeholder(hint);
                input.set_value(value, window, cx);
                input
            })
        };
        Self {
            replay: input(&saved.replay_key, "{{headers.delivery-id}}"),
            collapse: input(&saved.collapse_key, "{{body.id}}"),
            seconds: input(
                &saved
                    .collapse_wait_seconds
                    .map(|n| n.to_string())
                    .unwrap_or_default(),
                "120",
            ),
        }
    }

    pub(super) fn build(&self, cx: &App) -> Result<WebhookDedupe, String> {
        let text = value(&self.seconds, cx);
        let seconds = text.trim();
        let fields = WebhookDedupe {
            replay_key: value(&self.replay, cx).trim().into(),
            collapse_key: value(&self.collapse, cx).trim().into(),
            collapse_wait_seconds: (!seconds.is_empty())
                .then(|| seconds.parse::<u32>())
                .transpose()
                .map_err(|_| COLLAPSE_WAIT_ERROR)?,
        };
        fields.validate()?;
        Ok(fields)
    }

    pub(super) fn render(&self, disabled: bool) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(field(RUN_ONCE_LABEL, &self.replay, false, disabled))
            .child(muted(run_once_help()))
            .child(field(COLLAPSE_KEY_LABEL, &self.collapse, false, disabled))
            .child(field(COLLAPSE_WAIT_LABEL, &self.seconds, false, disabled))
            .child(muted(collapse_help()))
    }
}

pub(super) const RUN_ONCE_LABEL: &str = "Run-once key";
pub(super) const COLLAPSE_KEY_LABEL: &str = "Collapse key";
pub(super) const COLLAPSE_WAIT_LABEL: &str = "Collapse wait (seconds)";

fn run_once_help() -> String {
    format!("Bruhs skips a request when its run-once key matches one it accepted in the last {RUN_ONCE_DAYS} days. A sender’s delivery ID, such as {{{{headers.delivery-id}}}}, works well.")
}

fn collapse_help() -> String {
    format!("The first request with a new collapse key starts the wait. Each newer request with that key replaces the waiting one, and when the wait ends Bruhs runs only the newest. Choose {COLLAPSE_WAIT_MIN_SECONDS} to {COLLAPSE_WAIT_MAX_SECONDS} seconds, or leave it empty for {DEFAULT_COLLAPSE_WAIT_SECONDS}. Requests whose key comes out empty run right away.")
}
