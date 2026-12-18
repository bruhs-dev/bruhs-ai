//! Request-key fields shared by the task editor and the automation form.
use super::*;

pub(super) struct DedupeFields {
    pub(super) replay: Entity<InputState>,
    pub(super) coalesce: Entity<InputState>,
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
            coalesce: input(&saved.coalesce_key, "{{body.id}}"),
            seconds: input(
                &saved
                    .coalesce_window_seconds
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
            coalesce_key: value(&self.coalesce, cx).trim().into(),
            coalesce_window_seconds: (!seconds.is_empty())
                .then(|| seconds.parse::<u32>())
                .transpose()
                .map_err(|_| BATCH_WAIT_ERROR)?,
        };
        fields.validate()?;
        Ok(fields)
    }

    pub(super) fn render(&self, disabled: bool) -> Div {
        div().flex().flex_col().gap_2()
            .child(field("Run-once key",&self.replay,false,disabled))
            .child(muted(format!("Bruhs skips a request when its run-once key matches one it accepted in the last {RUN_ONCE_DAYS} days. A sender’s delivery ID, such as {{{{headers.delivery-id}}}}, works well.")))
            .child(field("Batch key",&self.coalesce,false,disabled))
            .child(field("Batch wait (seconds)",&self.seconds,false,disabled))
            .child(muted(format!("The first request with a new batch key starts the wait. When it ends, Bruhs runs only the newest request with that key. Choose {BATCH_WAIT_MIN_SECONDS} to {BATCH_WAIT_MAX_SECONDS} seconds, or leave it empty for {DEFAULT_BATCH_WAIT_SECONDS}. Requests whose key comes out empty run right away.")))
    }
}
