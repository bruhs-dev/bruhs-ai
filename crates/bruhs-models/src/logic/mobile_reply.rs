//! Shared companion message presentation. Preserve the literal source of partial
//! messages and unsupported Markdown so destinations always remain visible.
use crate::mobile::{
    mobile_question_markdown, MobileMarkdownNode as Node, MobileMarkdownTag as Tag, MobileMessage,
    MobileThreadSnapshot,
};
use std::ops::Range;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Style {
    pub strong: bool,
    pub emphasis: bool,
    pub code: bool,
}

#[derive(Default)]
pub struct Inline {
    pub text: String,
    /// Disjoint marked runs in UTF-8 byte offsets.
    pub marks: Vec<(Range<usize>, Style)>,
}

impl Inline {
    fn push(&mut self, nodes: &[Node], style: Style) -> Option<()> {
        for node in nodes {
            match node {
                Node::Text(text) => {
                    let start = self.text.len();
                    self.text.push_str(text);
                    if !text.is_empty() && style != Style::default() {
                        self.marks.push((start..self.text.len(), style));
                    }
                }
                Node::Element { tag, children, .. } => {
                    let mut nested = style;
                    match tag {
                        Tag::Strong => nested.strong = true,
                        Tag::Emphasis => nested.emphasis = true,
                        Tag::Code => nested.code = true,
                        Tag::Paragraph => {}
                        _ => return None,
                    }
                    self.push(children, nested)?;
                }
            }
        }
        Some(())
    }

    fn new(nodes: &[Node]) -> Option<Self> {
        let mut line = Self::default();
        line.push(nodes, Style::default())?;
        Some(line)
    }
}

pub enum Block {
    Heading(Inline),
    Paragraph(Inline),
    Code(String),
    List(Vec<(String, Inline)>),
}

pub fn formatted(source: &str) -> Option<Vec<Block>> {
    mobile_question_markdown(source)?
        .into_iter()
        .map(|node| {
            let Node::Element {
                tag,
                children,
                start,
                ..
            } = node
            else {
                return None;
            };
            Some(match tag {
                Tag::List | Tag::OrderedList => {
                    let mut number = start;
                    let mut items = Vec::with_capacity(children.len());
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
                        items.push((marker, Inline::new(&children)?));
                    }
                    Block::List(items)
                }
                Tag::Heading => Block::Heading(Inline::new(&children)?),
                Tag::CodeBlock => Block::Code(
                    Inline::new(&children)?
                        .text
                        .trim_end_matches('\n')
                        .to_owned(),
                ),
                Tag::Paragraph => Block::Paragraph(Inline::new(&children)?),
                _ => return None,
            })
        })
        .collect()
}

pub struct Message<'a> {
    pub author: &'static str,
    pub has_text: bool,
    pub rich: Option<Vec<Block>>,
    pub worked: Option<String>,
    pub notice: Option<&'a str>,
}

pub fn present(message: &MobileMessage) -> Message<'_> {
    let notice = message.notice.as_deref();
    let has_text = !message.text.trim().is_empty() && notice != Some(&message.text);
    let finished = message.role == "assistant" && !message.streaming;
    let worked = message
        .duration_ms
        .filter(|ms| finished && has_text && *ms >= 1000)
        .map(|ms| {
            let seconds = ms / 1000;
            if seconds < 60 {
                format!("Worked for {seconds}s")
            } else {
                format!("Worked for {}m {}s", seconds / 60, seconds % 60)
            }
        });
    Message {
        author: match message.role.as_str() {
            "user" => "You",
            "assistant" => "Bruhs",
            _ => "Tool",
        },
        has_text,
        rich: if finished && has_text && message.byte_offset == 0 {
            formatted(&message.text)
        } else {
            None
        },
        worked,
        notice: notice.or_else(|| {
            (!has_text && finished)
                .then_some("No reply received. Check the agent on your computer.")
        }),
    }
}

/// Merge a page from "Earlier messages" while keeping the current thread
/// metadata and the most recent version of rows present in both responses.
pub fn prepend(current: &mut MobileThreadSnapshot, mut page: MobileThreadSnapshot) -> bool {
    if page.thread.id != current.thread.id {
        return false;
    }
    let first = current.messages.first().map(|m| m.index);
    page.messages
        .retain(|m| first.is_none_or(|index| m.index < index));
    if page.messages.is_empty()
        || page
            .messages
            .windows(2)
            .any(|rows| rows[0].index >= rows[1].index)
        || page
            .next_before
            .is_some_and(|cursor| cursor == 0 || cursor != page.messages[0].index)
    {
        return false;
    }
    page.messages.append(&mut current.messages);
    current.messages = page.messages;
    current.next_before = page.next_before;
    true
}

/// When refreshing a bounded tail, retain messages the user already loaded.
/// A different thread or an empty response always replaces the visible page.
pub fn retain_earlier(snapshot: &mut MobileThreadSnapshot, old: &MobileThreadSnapshot) {
    if old.thread.id != snapshot.thread.id {
        return;
    }
    let Some(first) = snapshot.messages.first().map(|m| m.index) else {
        return;
    };
    let mut earlier: Vec<_> = old
        .messages
        .iter()
        .take_while(|m| m.index < first)
        .cloned()
        .collect();
    if !earlier.is_empty() {
        earlier.append(&mut snapshot.messages);
        snapshot.messages = earlier;
        snapshot.next_before = old.next_before;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mobile_reply_preserves_unicode_offsets_and_visible_link_destinations() {
        let blocks = formatted("東京 **ready**").unwrap();
        let Block::Paragraph(line) = &blocks[0] else {
            panic!("paragraph")
        };
        assert_eq!(&line.text[line.marks[0].0.clone()], "ready");
        assert!(line.marks[0].1.strong);
        assert!(formatted("See [details](https://example.org)").is_none());
        assert!(formatted("**Title**\n\n- nested\n  - unsupported").is_none());
    }

    #[test]
    fn mobile_reply_handles_ordered_lists_code_and_nested_marks() {
        let blocks = formatted("## Title\n\n7. ***café***\n8. text\n\n```rs\na()\n```").unwrap();
        assert!(matches!(&blocks[0], Block::Heading(line) if line.text == "Title"));
        let Block::List(items) = &blocks[1] else {
            panic!("list")
        };
        assert_eq!(items[0].0, "7.");
        assert_eq!(items[1].0, "8.");
        let style = items[0].1.marks[0].1;
        assert!(style.strong && style.emphasis);
        assert!(matches!(&blocks[2], Block::Code(code) if code == "a()"));
    }
}
