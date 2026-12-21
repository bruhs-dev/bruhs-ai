use super::*;
use bruhs_models::mobile::MobileThreadState;
use peel::{column, document, label, ControlStyle, HoverReveal, View};
use std::rc::Rc;

pub(super) struct Tail {
    body: TextSnapshot,
    working: bool,
    queued: usize,
    text: TextSnapshot,
    reveals: Rc<[HoverReveal]>,
}

impl Transcript {
    pub(in crate::companion) fn queue_caption(&self) -> Option<String> {
        let count = self.page.queued_prompts;
        (count > 0).then(|| format!("Queued on computer ({count})"))
    }

    pub(super) fn document_view(&self, online: bool) -> View<Action> {
        let body = self.snapshot();
        let working =
            self.page.thread.state == MobileThreadState::Running && online && !self.read_failed;
        let queued = self.page.queued_prompts;
        let mut cache = self.status.borrow_mut();
        if !working && queued == 0 {
            *cache = None;
            return document("history", "Messages", body);
        }
        if let Some(tail) = cache.as_ref().filter(|tail| {
            tail.working == working
                && tail.queued == queued
                && body.appended_since(&tail.body) == Some(body.byte_len())
        }) {
            return tail.view();
        }

        let palette = appearance::prose_for(self.mode).palette;
        let note = TextStyle {
            foreground: Some(Rgb::from_hex(palette.text[3])),
            ..appearance::theme_for(self.mode).secondary
        };
        let queue = self.queue_caption();
        if !self.menu.phone {
            let mut lines = Vec::new();
            if working {
                lines.push(label("thread-working", "Working…"));
            }
            if let Some(caption) = queue {
                lines.push(label("computer-queue", caption));
            }
            let height = if lines.len() == 2 { 48 } else { 24 };
            let footer = column(lines.into_iter().map(|line| {
                line.control_style(ControlStyle {
                    text: note,
                    ..Default::default()
                })
            }))
            .gap(0);
            return document("history", "Messages", body).scroll_footer(footer, height);
        }

        let mut out = TextBuffer::for_document(&self.document);
        if !self.page.messages.is_empty() {
            out.push_snapshot(&body);
            out.push("\n");
        }
        let start = out.snapshot().utf16_len();
        out.set_paragraph(Some(Paragraph {
            line_height: 24,
            ..Default::default()
        }));
        if working {
            out.push_styled(
                "◌ ",
                TextStyle {
                    foreground: Some(Rgb::from_hex(palette.accent[4])),
                    ..note
                },
            );
            out.push_styled("Working…", note);
        }
        if let Some(caption) = queue {
            if working {
                out.push("\n");
            }
            out.push_styled(&caption, note);
        }
        let text = out.snapshot().start_at_top(self.from_start);
        let shown = start..text.utf16_len();
        let reveals = Rc::from([HoverReveal {
            hover: shown.clone(),
            shown,
        }]);
        cache
            .insert(Tail {
                body,
                working,
                queued,
                text,
                reveals,
            })
            .view()
    }
}

impl Tail {
    fn view(&self) -> View<Action> {
        document("history", "Messages", self.text.clone()).hover_reveals(self.reveals.clone())
    }
}
