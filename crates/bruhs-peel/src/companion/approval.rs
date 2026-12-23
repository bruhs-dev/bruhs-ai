use super::{
    commands::Command,
    conversation::{review_lines, review_notice},
    phone::display,
    transcript::Transcript,
    *,
};
use bruhs_models::mobile::{MobileAction, MobileDecision, MobileScope};

pub(super) struct Review {
    binding: ButtonBinding,
    text: TextSnapshot,
}

impl Review {
    pub(super) fn new(page: &MobileThreadSnapshot, mode: ThemeMode) -> Option<Self> {
        let request = page.permission.as_ref()?;
        let theme = crate::appearance::theme_for(mode);
        let prose = crate::appearance::prose_for(mode);
        let mut text = TextBuffer::default();
        text.set_paragraph(Some(Paragraph {
            after: 12,
            ..Default::default()
        }));
        text.push_styled(
            &request.tool,
            TextStyle {
                size: 14,
                ..theme.body
            },
        );
        text.push("\n");
        text.set_paragraph(None);
        text.push_styled(
            &request.input,
            TextStyle {
                font: prose.code,
                size: 14,
                ..theme.body
            },
        );
        Some(Self {
            binding: ButtonBinding::default(),
            text: text.snapshot().start_at_top(true),
        })
    }
}

impl Inbox {
    pub(super) fn can_decide(&self, page: &Transcript, action: &MobileAction) -> bool {
        self.foreground
            && self.pages.allowed(MobileScope::Read)
            && self.pages.allowed(MobileScope::Approve)
            && page.source().matches_permission(action)
    }

    pub(super) fn approval(&self, page: &Transcript, bounds: Rect) -> Option<View<Action>> {
        let request = page.source().permission.as_ref()?;
        let thread = self.opened()?;
        let connection = self.pages.connection.as_ref()?;
        let theme = crate::appearance::theme_for(self.mode);
        let review = page.review.as_ref()?;
        let width = (bounds.width.min(760.) - 58.).max(1.);
        let lines = review_lines(&request.tool, width, display(14), 4)
            + review_lines(&request.input, width, display(14), 12);
        let height = display(22) * lines + 14;
        let control_height = display(28).max(44);
        let controls = if self.pages.allowed(MobileScope::Approve) && connection.submit.is_some() {
            let choose = |key, title, decision| {
                let action = MobileAction::Permission {
                    thread_id: thread.id.clone(),
                    turn_generation: request.turn_generation,
                    request_id: request.request_id.clone(),
                    review_hash: request.review_hash.clone(),
                    decision,
                };
                let enabled = !self.reading
                    && !self.commands.busy()
                    && !self.commands.review
                    && !self.capture.active()
                    && self.can_decide(page, &action);
                let mut style = crate::appearance::outline(&theme, theme.surface);
                style.text.size = display(14);
                if !enabled {
                    let muted = |color| crate::appearance::overlay(theme.surface, color, 55);
                    style.text.foreground = style.text.foreground.map(muted);
                    style.border = style.border.map(muted);
                }
                button(
                    key,
                    title,
                    Action::Command(Command::Decide(Arc::new(action))),
                )
                .button_binding(&review.binding)
                .enabled(enabled)
                .height(control_height)
                .control_style(style)
            };
            row([
                choose("allow", "Allow", MobileDecision::Allow),
                choose("deny", "Deny", MobileDecision::Deny),
            ])
            .height(control_height)
        } else {
            review_notice(
                "approve-on-computer",
                "Review this request on your computer.",
                width,
                theme,
            )
        };
        let card = column([
            heading("approval-heading", "APPROVAL REQUESTED")
                .height(review_lines("APPROVAL REQUESTED", width, display(11), 4) * display(20))
                .control_style(ControlStyle {
                    text: TextStyle {
                        size: display(11),
                        ..theme.secondary
                    },
                    accessibility_label: Some("Approval requested".into()),
                    ..Default::default()
                }),
            document("approval-review", "Tool request", review.text.clone())
                .height(height)
                .control_style(ControlStyle {
                    text_padding: Some((0, 0)),
                    ..Default::default()
                }),
            controls,
        ])
        .gap(12)
        .padding(12)
        .corner_radius(13)
        .background(theme.surface);
        let edge = crate::appearance::overlay(
            theme.surface,
            theme.heading.foreground.unwrap_or(theme.surface),
            6,
        );
        let frame = column([card]).padding(1).background(edge).corner_radius(14);
        use bruhs_models::num::ToIntSaturating;
        let height = frame.natural_height().to_u16_saturating();
        Some(
            column([
                row([spacer().width(16), frame, spacer().width(16)])
                    .gap(0)
                    .height(height),
                spacer().height(20),
            ])
            .gap(0)
            .height(height + 20),
        )
    }
}
