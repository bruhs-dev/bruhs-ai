use super::document::{Block, Document, Inline};
use crate::tokens::Palette;
use bruhs_models::logic::link_scheme::is_safe_link;
use peel::{Font, Rgb, TextBuffer, TextStyle};

#[derive(Clone, Copy)]
pub struct Prose {
    pub palette: Palette,
    pub body: TextStyle,
    pub heading: Font,
    pub strong: Font,
    pub emphasis: Font,
    pub strong_emphasis: Font,
    pub code: Font,
    /// Lay blocks out as a reading column instead of blank lines.
    pub layout: Option<super::layout::Layout>,
}

impl Prose {
    pub fn render(&self, document: &Document) -> TextBuffer {
        let mut out = TextBuffer::default();
        self.append(&mut out, document);
        out
    }

    /// Append a document to an existing transcript without resetting its text runs.
    pub fn append(&self, out: &mut TextBuffer, document: &Document) {
        if let Some(layout) = self.layout {
            self.laid_out(out, &layout, &document.blocks, self.body, 0, true);
        } else {
            self.blocks(out, &document.blocks, self.body, false);
        }
    }

    /// Append literal source without parsing Markdown fences or links inside it.
    pub fn append_code_block(&self, out: &mut TextBuffer, language: Option<&str>, text: &str) {
        if let Some(layout) = &self.layout {
            self.code_panel(
                out,
                layout,
                super::layout::CodeSource {
                    language,
                    text,
                    partial: false,
                },
                self.body,
                0,
            );
        } else {
            self.plain_code(out, text, self.body);
        }
    }

    fn plain_code(&self, out: &mut TextBuffer, text: &str, base: TextStyle) {
        out.push_styled(
            text,
            TextStyle {
                font: self.code,
                size: 12,
                foreground: Some(Rgb::from_hex(self.palette.text[2])),
                background: Some(Rgb::from_hex(self.palette.surface[1])),
                ..base
            },
        )
    }

    /// Keep markers and block separators inside the current paragraph background.
    pub fn append_grouped(&self, out: &mut TextBuffer, document: &Document) {
        self.blocks(out, &document.blocks, self.body, true);
    }

    fn blocks(&self, out: &mut TextBuffer, blocks: &[Block], base: TextStyle, grouped: bool) {
        let separator = |out: &mut TextBuffer, part: &str| {
            if grouped {
                out.push_styled(part, base)
            } else {
                out.push(part)
            }
        };
        for (i, block) in blocks.iter().enumerate() {
            if i > 0 {
                separator(out, if grouped { "\n" } else { "\n\n" });
            }
            match block {
                Block::Paragraph(text) => self.inline(out, text, base),
                Block::Heading(level, text) => self.inline(
                    out,
                    text,
                    TextStyle {
                        size: match level {
                            1 => 18,
                            2 => 16,
                            _ => 14,
                        },
                        font: self.heading,
                        foreground: Some(Rgb::from_hex(self.palette.text[0])),
                        ..base
                    },
                ),
                Block::CodeBlock { code, .. } => self.plain_code(out, &code.text, base),
                Block::List { start, items } => {
                    for (index, item) in items.iter().enumerate() {
                        if index > 0 {
                            separator(out, "\n");
                        }
                        match (item.task, start) {
                            (Some(true), _) => separator(out, "☑ "),
                            (Some(false), _) => separator(out, "☐ "),
                            (None, Some(number)) => separator(
                                out,
                                &format!("{}. ", number.saturating_add(index as u64)),
                            ),
                            (None, None) => separator(out, "• "),
                        }
                        self.blocks(out, &item.blocks, base, grouped);
                    }
                }
                Block::Quote(children) => {
                    out.push_styled(
                        "▎",
                        TextStyle {
                            foreground: Some(Rgb::from_hex(self.palette.accent[4])),
                            ..base
                        },
                    );
                    self.blocks(
                        out,
                        children,
                        TextStyle {
                            foreground: Some(Rgb::from_hex(self.palette.text[3])),
                            ..base
                        },
                        grouped,
                    );
                }
                Block::Table { head, rows, .. } => {
                    for (row, cells) in std::iter::once(head).chain(rows.iter()).enumerate() {
                        if row > 0 {
                            separator(out, "\n");
                        }
                        for (column, cell) in cells.iter().enumerate() {
                            if column > 0 {
                                separator(out, "\t");
                            }
                            self.inline(
                                out,
                                cell,
                                TextStyle {
                                    font: if row == 0 { self.strong } else { base.font },
                                    size: 12,
                                    ..base
                                },
                            );
                        }
                    }
                }
                Block::Rule => separator(out, "────"),
            }
        }
    }

    pub(super) fn inline(&self, out: &mut TextBuffer, text: &Inline, base: TextStyle) {
        let mut pads = text.pads.iter().peekable();
        for (range, face) in &text.spans {
            let mut style = base;
            style.font = match (face.strong, face.emphasis) {
                (true, true) => self.strong_emphasis,
                (true, false) => self.strong,
                (false, true) => self.emphasis,
                (false, false) => base.font,
            };
            if face.strong {
                style.foreground = Some(Rgb::from_hex(self.palette.text[0]));
            }
            if face.strikethrough {
                style.strikethrough = true;
                style.foreground = Some(Rgb::from_hex(self.palette.text[4]));
            }
            if face.code {
                style.font = self.code;
                style.foreground = Some(Rgb::from_hex(self.palette.text[0]));
                style.background = Some(
                    self.layout
                        .map_or(Rgb::from_hex(self.palette.surface[2]), |l| l.chip),
                );
            }
            let link = face.link.as_ref().filter(|link| is_safe_link(&link.url));
            if link.is_some() {
                style.foreground = Some(Rgb::from_hex(self.palette.accent[3]));
                style.underline = true;
            }
            let mut append = |part: &str| match link {
                Some(link) => out.push_link(part, style, &link.url),
                None => out.push_styled(part, style),
            };
            let mut at = range.start;
            while let Some(pad) = pads.next_if(|pad| pad.start < range.end) {
                if at < pad.start {
                    append(&text.text[at..pad.start]);
                }
                at = pad.end;
            }
            if at < range.end {
                append(&text.text[at..range.end]);
            }
        }
    }
}

#[cfg(test)]
mod tests;
