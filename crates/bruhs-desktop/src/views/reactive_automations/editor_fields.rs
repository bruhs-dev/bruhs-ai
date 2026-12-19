//! Calendar times and the busy policy, shared by the source, subscription and
//! automation editors.
use super::*;

pub(super) const BUSY_QUEUE_LABEL: &str = "Wait, then handle new events together";
pub(super) const BUSY_RESTART_LABEL: &str = "Restart with the new event";

/// The zone new calendar sources and quiet hours start with.
pub(super) fn local_zone() -> String {
    bruhs_core::reactive::clock::local_zone_name()
}

/// `"08:00, 12:30"` → `["08:00", "12:30"]`; blanks between commas are ignored.
pub(super) fn parse_times(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|time| !time.is_empty())
        .map(str::to_string)
        .collect()
}

/// Build a calendar source, or the shape error the owner should see.
pub(super) fn calendar_kind(
    times: &str,
    weekdays: &[u8],
    time_zone: &str,
) -> Result<SourceKind, String> {
    let times = parse_times(times);
    let mut weekdays = weekdays.to_vec();
    weekdays.sort_unstable();
    weekdays.dedup();
    let time_zone = time_zone.trim();
    if let Some(error) = calendar_shape_error(&times, &weekdays, time_zone) {
        return Err(error);
    }
    Ok(SourceKind::Calendar {
        times,
        weekdays,
        time_zone: time_zone.to_string(),
    })
}

pub(super) fn toggle_weekday(weekdays: &mut Vec<u8>, day: u8) {
    if let Some(index) = weekdays.iter().position(|selected| *selected == day) {
        weekdays.remove(index);
    } else {
        weekdays.push(day);
        weekdays.sort_unstable();
    }
}

pub(super) fn busy_label(policy: BusyPolicy) -> &'static str {
    match policy {
        BusyPolicy::Queue => BUSY_QUEUE_LABEL,
        BusyPolicy::Restart => BUSY_RESTART_LABEL,
    }
}

impl ReactiveAutomations {
    /// The source fields being edited, alone or inside a complete automation.
    pub(super) fn source_editor_mut(&mut self) -> Option<&mut SourceEditor> {
        match self.editor.as_mut()? {
            Editor::Source(editor) => Some(editor),
            Editor::Automation(editor) => Some(editor.source_mut()),
            _ => None,
        }
    }

    fn subscription_editor_mut(&mut self) -> Option<&mut SubscriptionEditor> {
        match self.editor.as_mut()? {
            Editor::Subscription(editor) => Some(editor),
            Editor::Automation(editor) => Some(editor.subscription_mut()),
            _ => None,
        }
    }

    pub(super) fn render_calendar_fields(
        &self,
        editor: &SourceEditor,
        cx: &Context<'_, Self>,
    ) -> Div {
        let busy = self.busy;
        div()
            .min_w_0()
            .w_full()
            .flex()
            .flex_col()
            .gap_2()
            .child(field(
                "Times (HH:MM, comma-separated)",
                &editor.times,
                false,
                busy,
            ))
            .child(muted("Days"))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .children(WEEKDAY_NAMES.iter().zip(1u8..).map(|(name, day)| {
                        let on = editor.weekdays.contains(&day);
                        control(
                            SharedString::from(format!("reactive-calendar-day-{day}")),
                            name,
                            busy,
                        )
                        .role(Role::CheckBox)
                        .aria_toggled(if on { Toggled::True } else { Toggled::False })
                        .when(on, |button| button.bg(theme::selection()))
                        .on_activate(cx, move |this, _, cx| {
                            if let Some(source) = this.source_editor_mut() {
                                toggle_weekday(&mut source.weekdays, day);
                            }
                            cx.notify();
                        })
                    })),
            )
            .child(muted("None selected runs every day."))
            .child(field("Time zone", &editor.time_zone, false, busy))
    }

    pub(super) fn render_busy_choice(&self, policy: BusyPolicy, cx: &Context<'_, Self>) -> Div {
        div()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_1()
            .child(muted("While the agent is busy"))
            .child({
                const CHOICES: [BusyPolicy; 2] = [BusyPolicy::Queue, BusyPolicy::Restart];
                let view = cx.entity().downgrade();
                bruhs_ui::tabs::Tabs::new(
                    "reactive-busy",
                    "While the agent is busy",
                    bruhs_ui::tabs::TabStyle::Segmented,
                    CHOICES
                        .iter()
                        .position(|choice| *choice == policy)
                        .unwrap_or(0),
                )
                .radio()
                .self_start()
                .items(CHOICES.map(|choice| {
                    let label = busy_label(choice);
                    bruhs_ui::tabs::TabItem::new(
                        SharedString::from(format!("reactive-busy-{choice:?}")),
                        label,
                    )
                    .debug_selector(format!("reactive-{label}"))
                    .disabled(self.busy)
                    .child(label)
                }))
                .on_select(move |index, _, cx| {
                    let Some(&choice) = CHOICES.get(index) else {
                        return;
                    };
                    view.update(cx, |this, cx| {
                        if let Some(editor) = this.subscription_editor_mut() {
                            editor.subscription.on_busy = choice;
                        }
                        cx.notify();
                    })
                    .ok();
                })
            })
    }
}

#[cfg(test)]
mod tests;
