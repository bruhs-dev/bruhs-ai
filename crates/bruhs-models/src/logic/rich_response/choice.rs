use super::closed_fence;
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag};
use std::ops::Range;

pub const CHOICE_FENCE: &str = "bruhs-choice";

/// The source stays ordinary fenced text for export and readers without controls.
#[derive(Debug, PartialEq, Eq)]
pub struct ChoiceBlock<'a> {
    pub range: Range<usize>,
    pub title: &'a str,
    pub views: Vec<(&'a str, &'a str)>,
}

fn label(text: &str, limit: usize) -> Option<&str> {
    let text = text.trim();
    (!text.is_empty() && text.chars().count() <= limit && !text.chars().any(char::is_control))
        .then_some(text)
}

fn parse(markdown: &str, range: Range<usize>) -> Option<ChoiceBlock<'_>> {
    let source = &markdown[range.clone()];
    if source.len() > 32 * 1024 || !closed_fence(source) {
        return None;
    }
    let (_, body) = source.split_once('\n')?;
    let (body, _) = body.trim_end().rsplit_once('\n')?;
    let (title, body) = body.split_once('\n')?;
    let title = label(title, 80)?;
    let mut views = Vec::new();
    for section in body.trim_start().strip_prefix("## ")?.split("\n## ") {
        let (name, content) = section.split_once('\n')?;
        let name = label(name, 18)?;
        if views.len() == 4
            || views.iter().any(|(previous, _)| *previous == name)
            || content.trim().is_empty()
        {
            return None;
        }
        views.push((name, content.trim_end()));
    }
    (views.len() >= 2).then_some(ChoiceBlock {
        range,
        title,
        views,
    })
}

/// Recognize only complete, top-level choices. Leave all other source to Markdown.
pub fn choice_blocks(markdown: &str) -> Vec<ChoiceBlock<'_>> {
    if !markdown.contains(CHOICE_FENCE) {
        return Vec::new();
    }
    let mut choices = Vec::new();
    let mut depth = 0usize;
    for (event, range) in Parser::new_ext(markdown, Options::all()).into_offset_iter() {
        match event {
            Event::Start(tag) => {
                if depth == 0
                    && matches!(tag, Tag::CodeBlock(CodeBlockKind::Fenced(info)) if info.trim() == CHOICE_FENCE)
                {
                    if let Some(block) = parse(markdown, range) {
                        choices.push(block);
                    }
                }
                depth += 1;
            }
            Event::End(_) => depth -= 1,
            _ => {}
        }
    }
    choices
}

#[cfg(test)]
mod tests;
