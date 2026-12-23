use super::*;
use bruhs_models::logic::rich_response::markdown_with_allowed_images;
use bruhs_ui::text::document::parse_markdown;
use peel::{Paragraph, TextDecoration};

pub(in crate::dock) fn owner(out: &mut TextBuffer, name: &str, text: &str) {
    let prose = appearance::transcript();
    if name != "You" {
        out.set_paragraph(Some(Paragraph {
            right_aligned: true,
            line_height: 19,
            ..Default::default()
        }));
        out.push_styled(name, appearance::theme().secondary);
        out.push_styled("\n", prose.body);
    }
    let (ink, mut bubble) = crate::snapshot::user_bubble(&prose);
    bubble.before = 10;
    out.set_paragraph(Some(bubble));
    out.push_styled(text, ink);
    out.push_styled("\n", ink);
    out.set_paragraph(None);
    out.push("\n");
}

pub(in crate::dock) fn answer(out: &mut TextBuffer, name: &str, text: &str, failed: bool) {
    let theme = appearance::theme();
    out.push_styled(name, theme.secondary);
    out.push("\n");
    if failed {
        let (style, layout) = crate::snapshot::error_row(theme.secondary, theme.window);
        out.set_paragraph(Some(layout));
        out.push_styled(text, style);
    } else {
        let mut prose = appearance::transcript();
        prose.layout = None;
        let markdown = markdown_with_allowed_images(text, &Default::default());
        let padding = 12;
        out.set_paragraph(Some(Paragraph {
            inset: padding,
            end_inset: padding,
            line_height: 21,
            before: 7,
            fit_background: true,
            decoration: Some(TextDecoration::Background {
                color: theme.surface,
                radius: 8,
                padding_x: padding,
                padding_y: 8,
                border: Some(appearance::card_ring(theme.surface)),
            }),
            ..Default::default()
        }));
        prose.append_grouped(out, &parse_markdown(&markdown));
    }
    out.push_styled("\n", theme.body);
    out.set_paragraph(None);
    out.push("\n");
}

#[derive(Clone)]
pub(crate) enum Link {
    Open(Arc<str>),
    Done(Arc<str>, bool),
}

impl Crew {
    pub(super) fn follow(
        &mut self,
        event: Link,
        service: Option<Arc<dyn crate::panel::Backend>>,
        cx: &mut Context<Action>,
    ) {
        let url = match &event {
            Link::Open(url) | Link::Done(url, _) => url,
        };
        if self.tab != Tab::Chat || self.loading || !self.links.iter().any(|entry|
            matches!(&entry.action, Action::Dock(Event::Crew(Edit::Link(Link::Open(current)))) if Arc::ptr_eq(current,url))
        ) {
            return;
        }
        if let Link::Done(_, ok) = event {
            if !ok {
                self.error = Some("Couldn’t open the link.".into());
            }
            return;
        }
        let Some(host) = service else {
            self.error = Some("Opening links is unavailable here.".into());
            return;
        };
        let url = url.clone();
        if !cx.submit("crew-link", move || {
            let opened = if url.starts_with("mailto:") {
                host.open_mail(&url)
            } else {
                host.open_preview(&url)
            };
            edit(Edit::Link(Link::Done(url, opened.is_ok())))
        }) {
            self.error = Some("A link is already opening.".into());
        }
    }
}
