use super::*;
use bruhs_models::logic::mobile_reply::{Block, Inline};
use bruhs_ui::zoom::px as scaled;

fn styled(line: Inline) -> StyledText {
    let marks = line.marks.into_iter().map(|(range, style)| {
        let mut highlight = HighlightStyle::default();
        if style.strong {
            highlight.font_weight = Some(FontWeight::SEMIBOLD);
        }
        if style.emphasis {
            highlight.font_style = Some(FontStyle::Italic);
        }
        if style.code {
            highlight.color = Some(theme::accent_soft_text());
            highlight.background_color = Some(theme::accent_soft());
        }
        (range, highlight)
    });
    StyledText::new(line.text).with_highlights(marks)
}

pub(super) fn body(blocks: Vec<Block>) -> AnyElement {
    let mut body = div().min_w_0().flex().flex_col().gap_3();
    for block in blocks {
        let mut row = div().min_w_0();
        match block {
            Block::List(items) => {
                row = row.flex().flex_col().gap_1();
                for (marker, line) in items {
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
                            .child(div().min_w_0().flex_1().child(styled(line))),
                    );
                }
            }
            Block::Heading(line) => {
                row = row
                    .text_size(scaled(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(styled(line))
            }
            Block::Code { text: code, .. } => {
                row = row
                    .font_family(theme::FontFace::Code)
                    .text_size(scaled(14.))
                    .bg(theme::longan_900())
                    .rounded(px(12.))
                    .p_3()
                    .child(code);
            }
            Block::Paragraph(line) => row = row.child(styled(line)),
        }
        body = body.child(row);
    }
    body.into_any_element()
}
