use super::{Action, ThemeMode};
mod actions;
mod status;
use crate::appearance;
pub use actions::Message;
use actions::{Anchor, Menu};
use bruhs_models::{
    logic::mobile_reply::{self, Block, Inline},
    mobile::MobileThreadSnapshot,
};
#[cfg(target_os = "ios")]
use peel::Raster;
use peel::{DocumentId, Paragraph, Rgb, TextBuffer, TextDecoration, TextSnapshot, TextStyle};
use std::sync::Arc;

pub(super) struct Transcript {
    pub(super) form: Option<Box<super::question::Form>>,
    pub(super) review: Option<super::approval::Review>,
    pub(super) read_failed: bool,
    page: Arc<MobileThreadSnapshot>,
    pub(super) document: DocumentId,
    text: TextBuffer,
    status: std::cell::RefCell<Option<status::Tail>>,
    from_start: bool,
    mode: ThemeMode,
    menu: Menu,
}

impl Transcript {
    pub(super) fn answer_files(
        &mut self,
    ) -> Option<(
        &str,
        &bruhs_models::mobile::MobileQuestion,
        &mut super::question::Form,
    )> {
        let q = self.page.question.as_ref()?;
        let form = self.form.as_deref_mut()?;
        (q.can_attach && !q.responding && q.questions[form.index].allow_custom).then_some((
            &self.page.thread.id,
            q,
            form,
        ))
    }

    pub(super) fn edit_answer(
        &mut self,
        edit: super::question::Edit,
    ) -> Option<bruhs_models::mobile::MobileQuestionReply> {
        let q = self.page.question.as_ref()?;
        self.form.as_mut()?.edit(q, edit)
    }

    pub(super) fn source(&self) -> &MobileThreadSnapshot {
        &self.page
    }

    pub(super) fn shared_page(&self) -> Arc<MobileThreadSnapshot> {
        self.page.clone()
    }

    pub(super) fn model(&self) -> &str {
        &self.page.model
    }
    pub(super) fn new(
        page: Arc<MobileThreadSnapshot>,
        mode: ThemeMode,
        phone: bool,
        quote: bool,
    ) -> Self {
        let mut menu = Menu::new(phone, quote);
        let document = DocumentId::default();
        let text = render(&page, mode, &mut menu, &document, false);
        Self {
            form: super::question::Form::new(&page).map(Box::new),
            review: super::approval::Review::new(&page, mode),
            read_failed: false,
            status: Default::default(),
            menu,
            document,
            text,
            mode,
            from_start: false,
            page,
        }
    }

    pub(super) fn set_mode(&mut self, mode: ThemeMode) {
        if self.mode != mode {
            self.mode = mode;
            if let Some(form) = &mut self.form {
                form.reset_text();
            }
            self.review = super::approval::Review::new(&self.page, mode);
            self.text = render(&self.page, mode, &mut self.menu, &self.document, false);
        }
    }

    pub(super) fn snapshot(&self) -> TextSnapshot {
        self.text.snapshot().start_at_top(self.from_start)
    }

    pub(super) fn cursor(&self) -> Option<usize> {
        self.page.next_before
    }

    pub(super) fn prepend(&mut self, page: Arc<MobileThreadSnapshot>) -> bool {
        if !mobile_reply::prepend(Arc::make_mut(&mut self.page), Arc::unwrap_or_clone(page)) {
            return false;
        }
        if !self.menu.phone {
            self.document = DocumentId::default();
        }
        self.text = render(&self.page, self.mode, &mut self.menu, &self.document, false);
        self.from_start = true;
        true
    }

    pub(super) fn update(&mut self, mut page: Arc<MobileThreadSnapshot>) {
        self.read_failed = false;
        self.from_start = false;
        mobile_reply::retain_earlier(Arc::make_mut(&mut page), &self.page);
        if !super::question::same_request(&self.page, &page) {
            self.form = super::question::Form::new(&page).map(Box::new);
        } else if self.page.question != page.question {
            if let Some(form) = &mut self.form {
                form.reset_text();
            }
        }
        if self.page.thread.id != page.thread.id || self.page.permission != page.permission {
            self.review = super::approval::Review::new(&page, self.mode);
        }
        if self.page.thread.id == page.thread.id
            && self.page.next_before == page.next_before
            && self.page.messages == page.messages
        {
            self.page = page;
            return;
        }
        if self.page.thread.id != page.thread.id {
            self.document = DocumentId::default();
        }
        let suffix = streaming_suffix(&self.page, &page);
        let continued = suffix.is_some();
        self.menu.reconcile(&self.page, &page, continued);
        if let Some(suffix) = suffix.filter(|_| page.messages.last().is_some_and(|m| m.streaming)) {
            self.text.push_styled(suffix, body_style(self.mode));
            self.page = page;
            self.menu
                .append(&self.page, self.text.snapshot().utf16_len(), self.mode);
        } else {
            self.page = page;
            self.text = render(
                &self.page,
                self.mode,
                &mut self.menu,
                &self.document,
                continued,
            );
        }
    }
}

fn streaming_suffix<'a>(
    previous: &MobileThreadSnapshot,
    next: &'a MobileThreadSnapshot,
) -> Option<&'a str> {
    let (old, old_rows) = previous.messages.split_last()?;
    let (new, new_rows) = next.messages.split_last()?;
    if previous.thread.id != next.thread.id
        || previous.next_before != next.next_before
        || old_rows != new_rows
        || !old.streaming
        || old.role != "assistant"
        || old.role != new.role
        || old.index != new.index
        || old.at_ms != new.at_ms
        || old.byte_offset != new.byte_offset
        || old.notice.is_some()
        || new.notice.is_some()
        || old.text.trim().is_empty()
    {
        return None;
    }
    new.text.strip_prefix(&old.text)
}

fn body_style(mode: ThemeMode) -> TextStyle {
    TextStyle {
        size: 16,
        foreground: Some(Rgb::from_hex(appearance::prose_for(mode).palette.text[0])),
        ..appearance::theme_for(mode).body
    }
}

fn list_marker(out: &mut TextBuffer, marker: &str, style: TextStyle, before: u16) {
    const ADVANCE_PERCENT: u16 = 62;
    const GAP: u16 = 8;
    let cells = u16::try_from(marker.chars().count()).expect("bounded list marker");
    let width = (cells * style.size * ADVANCE_PERCENT + 50) / 100;
    out.set_paragraph(Some(Paragraph {
        first_line_inset: Some(0),
        inset: width + GAP,
        line_height: 24,
        before,
        ..Default::default()
    }));
    out.push_styled(marker, style);
    out.push_styled(
        " ",
        TextStyle {
            size: (GAP * 100 + ADVANCE_PERCENT / 2) / ADVANCE_PERCENT,
            ..style
        },
    );
}

fn inline(out: &mut TextBuffer, line: Inline, base: TextStyle, mode: ThemeMode) {
    let prose = appearance::prose_for(mode);
    let mut at = 0;
    for (range, marks) in line.marks {
        out.push_styled(&line.text[at..range.start], base);
        let mut style = base;
        style.font = match (marks.strong, marks.emphasis) {
            (true, true) => prose.strong_emphasis,
            (true, false) => prose.strong,
            (false, true) => prose.emphasis,
            _ => base.font,
        };
        if marks.code {
            style.foreground = Some(Rgb::from_hex(prose.palette.accent[1]));
            style.background = Some(appearance::overlay(
                Rgb::from_hex(prose.palette.surface[0]),
                Rgb::from_hex(prose.palette.accent[4]),
                if mode == ThemeMode::Dark { 16 } else { 14 },
            ));
        }
        at = range.end;
        out.push_styled(&line.text[range], style);
    }
    out.push_styled(&line.text[at..], base);
}

fn render(
    snapshot: &MobileThreadSnapshot,
    mode: ThemeMode,
    menu: &mut Menu,
    document: &DocumentId,
    continued: bool,
) -> TextBuffer {
    let phone = menu.phone;
    menu.anchors.clear();
    let mut out = TextBuffer::for_document(document);
    let theme = appearance::theme_for(mode);
    let prose = appearance::prose_for(mode);
    let body = body_style(mode);
    let muted = TextStyle {
        foreground: Some(Rgb::from_hex(prose.palette.text[3])),
        ..body
    };
    let code = TextStyle {
        size: 14,
        font: prose.code,
        ..body
    };
    let heading = TextStyle {
        size: 18,
        font: prose.strong,
        ..body
    };
    for (i, message) in snapshot.messages.iter().enumerate() {
        let user = message.role == "user";
        if i > 0 {
            out.push(if phone { "\n" } else { "\n\n" });
        }
        let display = mobile_reply::present(message);
        let mut bottom_padding = 0;
        if phone {
            out.set_paragraph(Some(Paragraph {
                line_height: 20,
                after: 8,
                decoration: display.worked.as_ref().map(|_| TextDecoration::Rule {
                    color: Rgb::from_hex(prose.palette.surface[2]),
                    gap: 12,
                }),
                ..Default::default()
            }));
            if let Some(worked) = display.worked {
                out.push_styled(
                    &worked,
                    TextStyle {
                        foreground: muted.foreground,
                        ..theme.secondary
                    },
                );
                out.push("\n");
            } else if message.streaming && !display.has_text {
                out.push_styled("Streaming\n", theme.secondary);
            } else if message.role == "tool" {
                out.push_styled("Tool\n", theme.secondary);
            }
            out.set_paragraph(Some(Paragraph {
                line_height: 24,
                right_aligned: user,
                inset: if user { 56 } else { 0 },
                end_inset: if user { 12 } else { 0 },
                before: if user { 8 } else { 0 },
                decoration: user.then_some(TextDecoration::Background {
                    color: theme.surface,
                    radius: 14,
                    padding_x: 12,
                    padding_y: 8,
                    border: None,
                }),
                ..Default::default()
            }));
            if user {
                bottom_padding = 8;
            }
        } else {
            out.push_styled(display.author, theme.heading);
            if let Some(worked) = display.worked {
                out.push_styled(&format!(", {worked}"), theme.secondary);
            }
            if message.streaming {
                out.push_styled(", streaming", theme.secondary);
            }
            if display.has_text {
                out.push("\n");
            }
        }
        let start = out.snapshot().utf16_len();
        if display.has_text {
            if !phone && message.byte_offset > 0 {
                out.push_styled("…", theme.secondary);
            }
            if let Some(blocks) = display.rich {
                for (i, block) in blocks.into_iter().enumerate() {
                    if i > 0 {
                        out.push(if phone { "\n" } else { "\n\n" });
                    }
                    let before = if i > 0 { 12 } else { 0 } + bottom_padding;
                    bottom_padding = 0;
                    if phone {
                        let layout = match &block {
                            Block::Code { .. } => {
                                bottom_padding = 12;
                                Paragraph {
                                    inset: 12,
                                    end_inset: 12,
                                    line_height: 21,
                                    before: before + 12,
                                    decoration: Some(TextDecoration::Background {
                                        color: theme.surface,
                                        radius: 12,
                                        padding_x: 12,
                                        padding_y: 12,
                                        border: None,
                                    }),
                                    ..Default::default()
                                }
                            }
                            _ => Paragraph {
                                line_height: 24,
                                before,
                                ..Default::default()
                            },
                        };
                        out.set_paragraph(Some(layout));
                    }
                    match block {
                        Block::Heading(line) => inline(&mut out, line, heading, mode),
                        Block::Paragraph(line) => inline(&mut out, line, body, mode),
                        Block::Code { language, text } => {
                            appearance::code_panel(prose.palette, mode == ThemeMode::Dark, true)
                                .append_snippet(
                                    &mut out,
                                    language.as_deref(),
                                    &text,
                                    actions::partial(message),
                                    code,
                                );
                        }
                        Block::List(items) => {
                            for (j, (marker, line)) in items.into_iter().enumerate() {
                                if j > 0 {
                                    out.push("\n");
                                }
                                if phone {
                                    list_marker(
                                        &mut out,
                                        &marker,
                                        muted,
                                        if j == 0 { before } else { 4 },
                                    );
                                } else {
                                    out.push_styled(&marker, theme.secondary);
                                    out.push(" ");
                                }
                                inline(&mut out, line, body, mode);
                            }
                        }
                    }
                }
            } else {
                out.push_styled(
                    &message.text,
                    if message.role == "tool" { code } else { body },
                );
            }
        }
        let end = out.snapshot().utf16_len();
        if phone && start < end {
            let full = !message.streaming && actions::partial(message);
            let meta = if message.streaming {
                None
            } else {
                out.push("\n");
                let compact = !full && message.at_ms.is_none_or(|ms| ms <= 0);
                out.set_paragraph(Some(Paragraph {
                    line_height: if compact { 16 } else { 20 },
                    right_aligned: user,
                    before: bottom_padding + if compact { 0 } else { 11 },
                    after: if compact {
                        0
                    } else if full {
                        22
                    } else {
                        19
                    },
                    ..Default::default()
                }));
                out.push_styled("\u{a0}", theme.secondary);
                Some(end + 1..end + 2)
            };
            let full_line = full.then(|| {
                out.push("\n");
                out.set_paragraph(Some(Paragraph {
                    line_height: 44,
                    after: 14,
                    ..Default::default()
                }));
                out.push_styled("\u{a0}", theme.body);
                end + 3..end + 4
            });
            menu.anchors.push(Anchor {
                ordinal: i,
                author: display.author,
                body: start..end,
                meta,
                full_line,
            });
        }
        if let Some(notice) = display.notice {
            if display.has_text || !phone {
                out.push("\n");
            }
            let style = if phone {
                out.set_paragraph(Some(Paragraph {
                    inset: 25,
                    line_height: 21,
                    before: 8,
                    after: 8,
                    #[cfg(target_os = "ios")]
                    decoration: Some(TextDecoration::RasterIcon(
                        asset!("circle-alert").png,
                        17,
                        8,
                        Rgb::from_hex(if theme.dark { 0xf0c450 } else { 0x705009 }),
                    )),
                    ..Default::default()
                }));
                TextStyle {
                    size: 14,
                    foreground: Some(Rgb::from_hex(prose.palette.text[2])),
                    ..body
                }
            } else {
                out.set_paragraph(None);
                TextStyle {
                    foreground: Some(Rgb::from_hex(prose.palette.accent[3])),
                    ..body
                }
            };
            out.push_styled(notice, style);
        }
    }
    if snapshot.messages.is_empty() {
        out.push_styled("No messages yet.", theme.secondary);
    }
    menu.rebuild(snapshot, mode, continued);
    out
}
