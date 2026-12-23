use super::document::Block;
use super::Prose;
use bruhs_models::syntax::{highlight_code, TokenKind};
use peel::{Paragraph, Rgb, TextBuffer, TextDecoration, TextStyle};

/// A code block's panel and its syntax colors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CodePanel {
    pub wrap: bool,
    pub fill: Rgb,
    pub border: Option<Rgb>,
    pub radius: u16,
    pub padding_x: u16,
    pub padding_y: u16,
    pub size: u16,
    pub line_height: u16,
    /// The line height in half points on AppKit, or zero for `line_height`.
    pub line_halves: u16,
    /// Comment, string, keyword, constant, name and type colors.
    pub syntax: [Rgb; 6],
}

/// Spacing in points for prose in a column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub inset: u16,
    pub end_inset: u16,
    pub line_height: u16,
    /// The line height in half points on AppKit, or zero for `line_height`.
    pub line_halves: u16,
    pub gap: u16,
    pub item_gap: u16,
    pub list_indent: u16,
    /// Points between a list marker's end and its item's text on Apple hosts.
    pub marker_gap: u16,
    /// Horizontal points inside an inline code chip on each side.
    pub chip_padding: u16,
    pub marker: Rgb,
    pub chip: Rgb,
    pub code: CodePanel,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Margin {
    top: Option<u16>,
    bottom: u16,
    pad_top: u16,
    pad_bottom: u16,
}

impl Layout {
    fn margin(&self, block: &Block) -> Margin {
        let code = self.code.padding_y + u16::from(self.code.border.is_some());
        match block {
            Block::Heading(..) => Margin {
                top: Some(self.gap + self.gap / 2),
                bottom: self.gap / 2,
                pad_top: 0,
                pad_bottom: 0,
            },
            Block::CodeBlock { .. } => Margin {
                top: Some(self.gap),
                bottom: 0,
                pad_top: code,
                pad_bottom: code,
            },
            Block::Quote(_) | Block::Table { .. } => Margin {
                top: Some(self.gap),
                bottom: 0,
                pad_top: 0,
                pad_bottom: 0,
            },
            Block::Rule => Margin {
                top: Some(self.gap + self.gap / 2),
                bottom: self.gap + self.gap / 2,
                pad_top: 0,
                pad_bottom: 0,
            },
            Block::Paragraph(_) | Block::List { .. } => Margin {
                top: None,
                bottom: 0,
                pad_top: 0,
                pad_bottom: 0,
            },
        }
    }

    fn between(&self, before: &Block, after: &Block, top_level: bool) -> u16 {
        let (a, b) = (self.margin(before), self.margin(after));
        let generic = if top_level { self.gap } else { 0 };
        let gap = b.top.unwrap_or(generic).max(a.bottom);
        (gap + a.pad_bottom + b.pad_top).max(1)
    }

    fn paragraph(&self, indent: u16) -> Paragraph {
        Paragraph {
            inset: self.inset + indent,
            end_inset: self.end_inset,
            line_height: self.line_height,
            line_halves: self.line_halves,
            run_padding: self.chip_padding,
            ..Paragraph::default()
        }
    }
}

impl CodePanel {
    /// Append highlighted source using the caller's paragraph geometry and text style.
    pub fn append_snippet(
        &self,
        out: &mut TextBuffer,
        language: Option<&str>,
        text: &str,
        partial: bool,
        plain: TextStyle,
    ) {
        let mut tokens = Vec::new();
        let syntax = language.and_then(crate::input::language::language);
        if let Some(language) = syntax.filter(|l| !l.id.is_empty()) {
            highlight_code(language.id, text, 0, &mut tokens);
        }
        out.push_snippet_with_status(
            self.wrap,
            partial,
            syntax.map_or("Code", |l| l.label),
            text,
            plain,
            tokens.into_iter().map(|(range, kind)| {
                (
                    range,
                    TextStyle {
                        foreground: Some(self.token_color(kind)),
                        ..plain
                    },
                )
            }),
        );
    }

    /// Highlight selectable source in place without adding a snippet header or controls.
    pub fn append_highlighted(
        &self,
        out: &mut TextBuffer,
        language: &str,
        text: &str,
        plain: TextStyle,
    ) {
        let mut spans = Vec::new();
        highlight_code(language, text, 0, &mut spans);
        let mut at = 0;
        for (range, kind) in spans {
            if range.start < at || range.is_empty() {
                continue;
            }
            let Some(token) = text.get(range.clone()) else {
                continue;
            };
            out.push_styled(&text[at..range.start], plain);
            out.push_styled(
                token,
                TextStyle {
                    foreground: Some(self.token_color(kind)),
                    ..plain
                },
            );
            at = range.end;
        }
        out.push_styled(&text[at..], plain);
    }

    pub(crate) fn token_color(&self, kind: TokenKind) -> Rgb {
        self.syntax[match kind {
            TokenKind::Comment => 0,
            TokenKind::String => 1,
            TokenKind::Keyword => 2,
            TokenKind::Constant => 3,
            TokenKind::Name => 4,
            TokenKind::Type => 5,
        }]
    }
}

pub(super) struct CodeSource<'a> {
    pub language: Option<&'a str>,
    pub text: &'a str,
    pub partial: bool,
}

impl Prose {
    pub(super) fn separate(&self, out: &mut TextBuffer, before: &Block, after: &Block) {
        let Some(layout) = self.layout else {
            out.push("\n\n");
            return;
        };
        self.gap(out, layout.between(before, after, true));
    }

    fn gap(&self, out: &mut TextBuffer, height: u16) {
        out.push_styled("\n", self.body);
        let exact = self.layout.is_some_and(|layout| layout.line_halves > 0);
        out.set_paragraph(Some(Paragraph {
            line_height: height,
            line_halves: if exact { height * 2 } else { 0 },
            ..Paragraph::default()
        }));
        out.push_styled("\n", self.body);
    }

    pub(super) fn laid_out(
        &self,
        out: &mut TextBuffer,
        layout: &Layout,
        blocks: &[Block],
        base: TextStyle,
        indent: u16,
        top_level: bool,
    ) {
        for (i, block) in blocks.iter().enumerate() {
            if i > 0 {
                self.gap(out, layout.between(&blocks[i - 1], block, top_level));
            }
            self.laid_out_block(out, layout, block, base, indent);
        }
    }

    pub(super) fn laid_out_block(
        &self,
        out: &mut TextBuffer,
        layout: &Layout,
        block: &Block,
        base: TextStyle,
        indent: u16,
    ) {
        match block {
            Block::Paragraph(text) => {
                out.set_paragraph(Some(layout.paragraph(indent)));
                self.inline(out, text, base);
            }
            Block::Heading(level, text) => {
                let size = match level {
                    1 => 18,
                    2 => 16,
                    _ => 14,
                };
                out.set_paragraph(Some(Paragraph {
                    line_height: size + size * 3 / 10,
                    line_halves: if layout.line_halves > 0 {
                        (size * 26 + 5) / 10
                    } else {
                        0
                    },
                    ..layout.paragraph(indent)
                }));
                self.inline(
                    out,
                    text,
                    TextStyle {
                        size,
                        font: self.heading,
                        foreground: Some(Rgb::from_hex(self.palette.text[0])),
                        ..base
                    },
                );
            }
            Block::CodeBlock {
                language,
                code,
                partial,
            } => self.code_panel(
                out,
                layout,
                CodeSource {
                    language: language.as_deref(),
                    text: &code.text,
                    partial: *partial,
                },
                base,
                indent,
            ),
            Block::List { start, items } => {
                let marker = TextStyle {
                    foreground: Some(layout.marker),
                    ..base
                };
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        self.gap(out, layout.item_gap.max(1));
                    }
                    let tabbed = cfg!(any(target_os = "macos", target_os = "ios"));
                    out.set_paragraph(Some(Paragraph {
                        first_line_inset: Some(indent),
                        marker_gap: tabbed.then_some(layout.marker_gap),
                        ..layout.paragraph(indent + layout.list_indent)
                    }));
                    let label = match (item.task, start) {
                        (Some(true), _) => "☑".to_owned(),
                        (Some(false), _) => "☐".to_owned(),
                        (None, Some(number)) => format!(
                            "{}.",
                            number.saturating_add(u64::try_from(index).unwrap_or(u64::MAX))
                        ),
                        (None, None) => "•".to_owned(),
                    };
                    let label = if tabbed {
                        format!("{label}\t")
                    } else {
                        format!("{label} ")
                    };
                    out.push_styled(&label, marker);
                    let mut first = true;
                    for (i, child) in item.blocks.iter().enumerate() {
                        if i > 0 {
                            self.gap(out, layout.between(&item.blocks[i - 1], child, false));
                        }
                        if first {
                            if let Block::Paragraph(text) = child {
                                self.inline(out, text, base);
                                first = false;
                                continue;
                            }
                            out.push_styled("\n", base);
                        }
                        first = false;
                        self.laid_out_block(out, layout, child, base, indent + layout.list_indent);
                    }
                }
            }
            Block::Quote(children) => {
                out.set_paragraph(Some(layout.paragraph(indent)));
                out.push_styled(
                    "▎",
                    TextStyle {
                        foreground: Some(Rgb::from_hex(self.palette.accent[4])),
                        ..base
                    },
                );
                self.laid_out(
                    out,
                    layout,
                    children,
                    TextStyle {
                        foreground: Some(Rgb::from_hex(self.palette.text[3])),
                        ..base
                    },
                    indent,
                    false,
                );
            }
            Block::Table { head, rows, .. } => {
                out.set_paragraph(Some(layout.paragraph(indent)));
                for (row, cells) in std::iter::once(head).chain(rows.iter()).enumerate() {
                    if row > 0 {
                        out.push_styled("\n", base);
                    }
                    for (column, cell) in cells.iter().enumerate() {
                        if column > 0 {
                            out.push_styled("\t", base);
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
            Block::Rule => {
                out.set_paragraph(Some(layout.paragraph(indent)));
                out.push_styled(
                    "────",
                    TextStyle {
                        foreground: Some(Rgb::from_hex(self.palette.surface[2])),
                        ..base
                    },
                );
            }
        }
    }

    pub(super) fn code_panel(
        &self,
        out: &mut TextBuffer,
        layout: &Layout,
        CodeSource {
            language,
            text,
            partial,
        }: CodeSource<'_>,
        base: TextStyle,
        indent: u16,
    ) {
        let panel = layout.code;
        let edge = panel.padding_x + u16::from(panel.border.is_some());
        out.set_paragraph(Some(Paragraph {
            inset: layout.inset + indent + edge,
            end_inset: layout.end_inset + edge,
            line_height: panel.line_height,
            line_halves: panel.line_halves,
            decoration: Some(TextDecoration::Background {
                color: panel.fill,
                radius: panel.radius,
                padding_x: edge,
                padding_y: panel.padding_y + u16::from(panel.border.is_some()),
                border: panel.border,
            }),
            ..Paragraph::default()
        }));
        let plain = TextStyle {
            font: self.code,
            size: panel.size,
            foreground: Some(Rgb::from_hex(self.palette.text[2])),
            ..base
        };
        panel.append_snippet(out, language, text, partial, plain);
    }
}
