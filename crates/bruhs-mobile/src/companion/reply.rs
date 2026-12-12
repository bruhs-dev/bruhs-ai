//! Native text only. Keep the original message for copying, quoting and any
//! unsupported markup, particularly links whose destination must stay visible.
use super::*;
use bruhs_models::mobile::{MobileMarkdownNode as Node, MobileMarkdownTag as Tag};
use bruhs_ui::zoom::px as scaled;

#[derive(Default)]
struct Inline {
    text: String,
    marks: Vec<(std::ops::Range<usize>, HighlightStyle)>,
}

impl Inline {
    fn push(&mut self, nodes: &[Node], style: HighlightStyle) -> Option<()> {
        for node in nodes {
            match node {
                Node::Text(text) => {
                    let start = self.text.len();
                    self.text.push_str(text);
                    if !text.is_empty() && style != HighlightStyle::default() {
                        self.marks.push((start..self.text.len(), style));
                    }
                }
                Node::Element { tag, children, .. } => {
                    let mut nested = style;
                    match tag {
                        Tag::Strong => nested.font_weight = Some(FontWeight::SEMIBOLD),
                        Tag::Emphasis => nested.font_style = Some(FontStyle::Italic),
                        Tag::Code => {
                            nested.color = Some(theme::accent_soft_text());
                            nested.background_color = Some(theme::accent_soft());
                        }
                        Tag::Paragraph => {}
                        _ => return None,
                    }
                    self.push(children, nested)?;
                }
            }
        }
        Some(())
    }

    fn render(nodes: &[Node]) -> Option<StyledText> {
        let mut line = Self::default();
        line.push(nodes, HighlightStyle::default())?;
        Some(StyledText::new(line.text).with_highlights(line.marks))
    }
}

fn formatted(source: &str) -> Option<Div> {
    let blocks = mobile_question_markdown(source)?;
    let mut body = div().min_w_0().flex().flex_col().gap_3();
    for block in blocks {
        let Node::Element {
            tag,
            children,
            start,
            ..
        } = block
        else {
            return None;
        };
        let mut row = div().min_w_0();
        match tag {
            Tag::List | Tag::OrderedList => {
                row = row.flex().flex_col().gap_1();
                let mut number = start;
                for item in children {
                    let Node::Element {
                        tag: Tag::Item,
                        children,
                        ..
                    } = item
                    else {
                        return None;
                    };
                    let marker = number.map_or_else(|| "•".into(), |n| format!("{n}."));
                    number = number.map(|n| n.saturating_add(1));
                    row = row.child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                div()
                                    .flex_none()
                                    .text_color(theme::rambutan_400())
                                    .child(marker),
                            )
                            .child(div().min_w_0().flex_1().child(Inline::render(&children)?)),
                    );
                }
            }
            Tag::Heading => {
                row = row
                    .text_size(scaled(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(Inline::render(&children)?)
            }
            Tag::CodeBlock => {
                let mut code = Inline::default();
                code.push(&children, HighlightStyle::default())?;
                row = row
                    .font_family(theme::FontFace::Code)
                    .text_size(scaled(14.))
                    .bg(theme::longan_900())
                    .rounded(px(12.))
                    .p_3()
                    .child(code.text.trim_end_matches('\n').to_owned());
            }
            Tag::Paragraph => row = row.child(Inline::render(&children)?),
            _ => return None,
        }
        body = body.child(row);
    }
    Some(body)
}

pub(super) fn body(source: &str) -> AnyElement {
    match formatted(source) {
        Some(content) => content.into_any_element(),
        None => source.to_owned().into_any_element(),
    }
}

#[cfg(test)]
mod tests {
    use super::{formatted, mobile_question_markdown, HighlightStyle, Inline};

    #[test]
    fn highlights_use_utf8_offsets_and_preserve_link_targets() {
        let mut line = Inline::default();
        line.push(
            &mobile_question_markdown("東京 **ready**").unwrap(),
            HighlightStyle::default(),
        )
        .unwrap();
        assert_eq!(&line.text[line.marks[0].0.clone()], "ready");
        assert!(formatted("See [details](https://example.org)").is_none());
    }
}
