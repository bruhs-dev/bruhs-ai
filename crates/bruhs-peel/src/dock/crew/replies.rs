use super::*;
use bruhs_models::num::ToIntSaturating;
use bruhs_ui::controls::ButtonStyle::Primary;

struct Fields {
    title: Key,
    message: Key,
    editor: Key,
    button: Key,
    change: fn(String) -> Action,
}

const FIELDS: [Fields; 4] = [
    Fields {
        title: "crew-question-0",
        message: "crew-prompt-0",
        editor: "crew-answer-0",
        button: "crew-reply-0",
        change: |s| edit(Edit::ReplyAt(0, s)),
    },
    Fields {
        title: "crew-question-1",
        message: "crew-prompt-1",
        editor: "crew-answer-1",
        button: "crew-reply-1",
        change: |s| edit(Edit::ReplyAt(1, s)),
    },
    Fields {
        title: "crew-question-2",
        message: "crew-prompt-2",
        editor: "crew-answer-2",
        button: "crew-reply-2",
        change: |s| edit(Edit::ReplyAt(2, s)),
    },
    Fields {
        title: "crew-question-3",
        message: "crew-prompt-3",
        editor: "crew-answer-3",
        button: "crew-reply-3",
        change: |s| edit(Edit::ReplyAt(3, s)),
    },
];

pub(super) fn trailing(lines: &mut Vec<TranscriptItem>) -> Vec<OutboxItem> {
    let mut tail = Vec::new();
    while tail.len() < FIELDS.len()
        && matches!(lines.last(), Some(TranscriptItem::Card { item })
            if item.is_open_question() && item.approval.is_none()
            && item.title.len() + item.message.len() <= 1024 && item.title.lines().count() + item.message.lines().count() <= 24)
    {
        if let Some(TranscriptItem::Card { item }) = lines.pop() {
            tail.push(item);
        }
    }
    tail.reverse();
    tail
}

fn wrapped(key: Key, text: &str, style: peel::TextStyle, width: f64) -> View<Action> {
    let count = style
        .wrapped_lines(text, width, 1025)
        .unwrap_or_else(|| text.lines().count().max(1));
    let height = u16::try_from(count)
        .unwrap_or(u16::MAX)
        .saturating_mul(style.size.saturating_add(6));
    label(key, text)
        .control_style(ControlStyle {
            text: style,
            wrap_label: true,
            ..Default::default()
        })
        .height(height)
}

pub(super) fn primary(
    key: Key,
    title: &str,
    action: Action,
    enabled: bool,
    surface: peel::Rgb,
) -> View<Action> {
    let controls = appearance::controls();
    if enabled {
        controls.small_button(key, title, None, action, Primary, surface)
    } else {
        controls.small_button_disabled(key, title, action, Primary, surface)
    }
}

impl Crew {
    pub(super) fn with_replies(
        &self,
        transcript: View<Action>,
        enabled: bool,
        pane_width: f64,
    ) -> View<Action> {
        if self.inline.is_empty() {
            return transcript;
        }
        let theme = appearance::theme();
        let width = ((pane_width - 48.).min(576.) - 28.).max(1.);
        let mut cards = Vec::new();
        for (slot, (item, keys)) in self.inline.iter().zip(FIELDS).enumerate() {
            let mut parts = vec![wrapped(keys.title, &item.title, theme.body, width)];
            if !item.message.is_empty() {
                parts.push(wrapped(keys.message, &item.message, theme.secondary, width));
            }
            if enabled {
                let name = format!("Reply to {}", item.title);
                let value = self.answers.get(&item.id).map_or("", String::as_str);
                let fill = appearance::surface_ring(theme.surface, 6);
                parts.push(
                    peel::editor(keys.editor, "", self.rev, value, keys.change)
                        .control_style(ControlStyle {
                            accessibility_label: Some(name.clone()),
                            fill: Some(fill),
                            text_padding: Some((10, 8)),
                            ..appearance::outline(&theme, fill)
                        })
                        .height(56),
                );
                let submit = primary(
                    keys.button,
                    "Reply",
                    edit(Edit::Review(Intent::Answer(self.rev, slot))),
                    !value.trim().is_empty(),
                    theme.surface,
                )
                .accessibility(name)
                .width(58)
                .height(30);
                parts.push(row([submit, spacer()]).gap(0).height(30));
            }
            let panel = column(parts)
                .padding(12)
                .gap(8)
                .background(theme.surface)
                .corner_radius(6);
            let height = panel.natural_height().to_u16_saturating().saturating_add(2);
            let border = column([panel])
                .gap(0)
                .padding(1)
                .background(appearance::card_ring(theme.surface))
                .corner_radius(7)
                .width(576);
            cards.push(row([border, spacer()]).gap(0).height(height));
        }
        let body = column(cards).gap(12).padding_xy(0, 10);
        let height = body.natural_height().to_u16_saturating();
        transcript.scroll_footer(body, height)
    }
}
