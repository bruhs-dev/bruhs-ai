use super::*;
use bruhs_ui::controls::ButtonStyle;

impl Draft {
    pub(in crate::projects::links) fn scheduled_composer(&self, compact: bool) -> View<Action> {
        let gap = if compact { 6 } else { 12 };
        let mut parts = vec![];
        let mut height = 70 + gap + 28;
        if let Some(hint) = self.hint() {
            parts.push(
                label("linked-reply-status", hint)
                    .control_style(ControlStyle {
                        text: appearance::theme().secondary,
                        wrap_label: true,
                        ..Default::default()
                    })
                    .height(36),
            );
            height += 36 + gap;
        }
        let composer = appearance::composer();
        let field = self
            .field(Default::default(), "Write a reply for this task’s thread")
            .control_style(ControlStyle {
                accessibility_label: Some("Reply to shared conversation".into()),
                fill: Some(composer.fill),
                caret: Some(composer.caret),
                placeholder: Some(composer.placeholder),
                selection: Some(composer.selection),
                text: peel::TextStyle {
                    foreground: Some(composer.value),
                    font: appearance::prompt_font(),
                    size: 14,
                    ..appearance::theme().body
                },
                text_padding: Some((10, 8)),
                ..Default::default()
            })
            .height(68);
        parts.push(
            column([field])
                .padding(1)
                .background(composer.border)
                .corner_radius(8)
                .height(70),
        );
        let title = if self.sending() {
            "Sending…"
        } else if self.retry().is_some() {
            "Retry"
        } else {
            "Send reply"
        };
        let send = appearance::controls()
            .small_button(
                SEND,
                title,
                None,
                change(Edit::Send(self.id)),
                ButtonStyle::Outline,
                appearance::theme().window,
            )
            .enabled(self.ready());
        parts.push(row([send, peel::spacer()]).gap(0).height(28));
        column(parts).gap(gap).height(height)
    }
}
