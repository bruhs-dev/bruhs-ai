use super::{commands::Command, transcript::Transcript, *};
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

    pub(super) fn approval(&self, page: &Transcript) -> Option<View<Action>> {
        let request = page.source().permission.as_ref()?;
        let thread = self.opened()?;
        let connection = self.pages.connection.as_ref()?;
        let theme = crate::appearance::theme_for(self.mode);
        let review = page.review.as_ref()?;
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
                button(
                    key,
                    title,
                    Action::Command(Command::Decide(Arc::new(action))),
                )
                .button_binding(&review.binding)
                .enabled(enabled)
                .height(44)
                .control_style(crate::appearance::outline(&theme, theme.surface))
            };
            row([
                choose("allow", "Allow", MobileDecision::Allow),
                choose("deny", "Deny", MobileDecision::Deny),
            ])
            .height(44)
        } else {
            label(
                "approve-on-computer",
                "Review this request on your computer.",
            )
            .height(44)
        };
        let card = column([
            heading("approval-heading", "APPROVAL REQUESTED")
                .height(24)
                .control_style(ControlStyle {
                    text: TextStyle {
                        size: 11,
                        ..theme.secondary
                    },
                    accessibility_label: Some("Approval requested".into()),
                    ..Default::default()
                }),
            document("approval-review", "Tool request", review.text.clone()),
            controls,
        ])
        .gap(4)
        .padding(12)
        .corner_radius(13)
        .background(theme.surface);
        let edge = crate::appearance::overlay(
            theme.surface,
            theme.heading.foreground.unwrap_or(theme.surface),
            6,
        );
        let frame = column([card]).padding(1).background(edge).corner_radius(14);
        Some(
            column([
                row([spacer().width(16), frame, spacer().width(16)]).gap(0),
                spacer().height(20),
            ])
            .gap(0)
            .height(188),
        )
    }
}
