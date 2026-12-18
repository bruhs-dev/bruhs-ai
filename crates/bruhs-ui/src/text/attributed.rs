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
            self.blocks(out, &document.blocks, self.body);
        }
    }

    fn blocks(&self, out: &mut TextBuffer, blocks: &[Block], base: TextStyle) {
        for (i, block) in blocks.iter().enumerate() {
            if i > 0 {
                out.push("\n\n");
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
                Block::CodeBlock { code, .. } => out.push_styled(
                    &code.text,
                    TextStyle {
                        font: self.code,
                        size: 12,
                        foreground: Some(Rgb::from_hex(self.palette.text[2])),
                        background: Some(Rgb::from_hex(self.palette.surface[1])),
                        ..base
                    },
                ),
                Block::List { start, items } => {
                    for (index, item) in items.iter().enumerate() {
                        if index > 0 {
                            out.push("\n");
                        }
                        match (item.task, start) {
                            (Some(true), _) => out.push("☑ "),
                            (Some(false), _) => out.push("☐ "),
                            (None, Some(number)) => {
                                out.push(&format!("{}. ", number.saturating_add(index as u64)))
                            }
                            (None, None) => out.push("• "),
                        }
                        self.blocks(out, &item.blocks, base);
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
                    );
                }
                Block::Table { head, rows, .. } => {
                    for (row, cells) in std::iter::once(head).chain(rows.iter()).enumerate() {
                        if row > 0 {
                            out.push("\n");
                        }
                        for (column, cell) in cells.iter().enumerate() {
                            if column > 0 {
                                out.push("\t");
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
                Block::Rule => out.push("────"),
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
            if face
                .link
                .as_ref()
                .is_some_and(|link| is_safe_link(&link.url))
            {
                style.foreground = Some(Rgb::from_hex(self.palette.accent[3]));
                style.underline = true;
            }
            let mut at = range.start;
            while let Some(pad) = pads.next_if(|pad| pad.start < range.end) {
                if at < pad.start {
                    out.push_styled(&text.text[at..pad.start], style);
                }
                at = pad.end;
            }
            if at < range.end {
                out.push_styled(&text.text[at..range.end], style);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::{TextFormat, TextPosition, TextViewState};
    use crate::tokens::{ThemeFamily, ThemeMode};

    fn prose() -> Prose {
        Prose {
            palette: *ThemeFamily::Bruhs.palette(ThemeMode::Dark),
            body: TextStyle::default(),
            heading: Font::Bold,
            strong: Font::Bold,
            emphasis: Font::System,
            strong_emphasis: Font::Bold,
            code: Font::Monospace,
            layout: None,
        }
    }

    #[test]
    fn streamed_markdown_matches_a_full_parse_at_every_split() {
        let expand = |snapshot: &peel::TextSnapshot| {
            let mut styles = vec![None; snapshot.utf16_len()];
            for run in snapshot.runs() {
                styles[run.utf16].fill(Some(run.style));
            }
            styles
        };
        for suffix in [
            "\n\n# New\n\nCafé 🍊 with **bold** and `code`",
            "\n\n> quote\n> more\n\nEnd",
            "\n\n- task\n  - nested\n\nTail",
            "\n\n```rs\nlet n = 1;\n```\n\nMore",
            "\n\n<!-- hidden -->\n\n&amp;\n\nBody",
            "\n\n[id]: /new\n\n[ref][id]",
            "\n\n[existing][from-prefix]",
            "\n---\n\nnext",
            "\n|---|\n|row|",
            "\n\n\n\nIndented  \nline",
            "\r\n\r\nTitle",
            " more\n\nNext",
        ] {
            for split in suffix.char_indices().map(|(i, _)| i) {
                let mut source = String::from("[ref][id]\n\n[from-prefix]: /old\n\nAnchor");
                let mut stream = prose().stream(&source);
                for chunk in [&suffix[..split], &suffix[split..]] {
                    source.push_str(chunk);
                    if !stream.try_append(chunk) {
                        stream = prose().stream(&source);
                    }
                    let actual = stream.snapshot();
                    let fresh = prose()
                        .render(&super::super::document::parse_markdown(&source))
                        .snapshot();
                    assert_eq!(actual.text(), fresh.text(), "{suffix:?} at {split}");
                    assert!(expand(&actual) == expand(&fresh), "{suffix:?} at {split}");
                }
            }
        }
    }

    #[test]
    fn native_text_matches_selection_without_markup_or_padding() {
        let mut state = TextViewState::new(
            TextFormat::Markdown,
            "**café** 🍊 `cargo` ~~old~~ [site](https://example.org) [bad](javascript:alert)",
        );
        let snapshot = prose().render(state.document()).snapshot();
        let text = snapshot.text();
        assert_eq!(text, "café 🍊 cargo old site bad");
        let end = TextPosition {
            segment: 0,
            offset: state.document().segments[0].len(),
        };
        assert!(state.select(end, TextPosition::default()));
        assert_eq!(state.selected_text(), text);
        let runs = snapshot.runs();
        let style = |s: &str| {
            runs.iter()
                .find(|r| text[r.bytes.clone()].contains(s))
                .unwrap()
                .style
        };
        assert!(style("café").font == Font::Bold);
        assert!(style("cargo").font == Font::Monospace);
        assert!(style("old").strikethrough);
        assert!(style("site").underline);
        assert!(!style("bad").underline);
    }

    #[test]
    fn reparse_drops_a_selection_when_closing_markup_rewrites_text() {
        let mut state = TextViewState::new(TextFormat::Markdown, "é **bold");
        let start = TextPosition::default();
        let position = |offset| TextPosition { segment: 0, offset };
        assert!(!state.select(start, position(1)));
        assert!(state.select(start, position(5)));
        assert!(state.replace("é **bold**"));
        assert_eq!(state.selected_range(), None);
        assert_eq!(prose().render(state.document()).snapshot().text(), "é bold");
    }
}
