use super::{
    document::{parse_markdown, Block, Document},
    Prose,
};
use peel::{TextBuffer, TextSnapshot};

pub struct MarkdownStream {
    prose: Prose,
    body: TextBuffer,
    plain_tail: bool,
    newlines: u8,
}

fn plain_tail(source: &str, parsed: &Document) -> bool {
    matches!(parsed.blocks.last(),Some(Block::Paragraph(line))
        if !line.text.is_empty() && source.ends_with(&line.text)
        && line.text.chars().all(|c| c.is_alphanumeric() || c==' ')
        && line.spans.iter().all(|(_,s)| *s == Default::default())
        && (source == line.text || source[..source.len()-line.text.len()].ends_with("\n\n")))
}

impl Prose {
    /// Freeze the rendered prefix while a response is still arriving.
    pub fn stream(&self, source: &str) -> MarkdownStream {
        let parsed = parse_markdown(source);
        MarkdownStream {
            prose: *self,
            body: self.render(&parsed),
            plain_tail: plain_tail(source, &parsed),
            newlines: 0,
        }
    }
}

impl MarkdownStream {
    pub fn snapshot(&self) -> TextSnapshot {
        self.body.snapshot()
    }

    /// Append a source delta when it cannot reinterpret existing blocks.
    /// On false the stream is unchanged. Rebuild from the complete source
    /// before accepting another delta, including any pending line breaks.
    pub fn try_append(&mut self, delta: &str) -> bool {
        if delta.is_empty() {
            return true;
        }
        if !self.plain_tail {
            return false;
        }
        let text = delta.trim_start_matches('\n');
        let breaks = self
            .newlines
            .saturating_add(u8::try_from(delta.len() - text.len()).unwrap_or(u8::MAX));
        if text.is_empty() {
            self.newlines = breaks;
            return true;
        }
        if breaks == 0 {
            if text.ends_with(' ') || !text.chars().all(|c| c.is_alphanumeric() || c == ' ') {
                return false;
            }
            self.body.push_styled(text, self.prose.body);
            return true;
        }
        if breaks < 2 || text.contains(['[', '<']) {
            return false;
        }
        let parsed = parse_markdown(text);
        if let Some(next) = parsed.blocks.first() {
            self.prose
                .separate(&mut self.body, &Block::Paragraph(Default::default()), next);
            self.prose.append(&mut self.body, &parsed);
        }
        self.plain_tail = plain_tail(text, &parsed);
        self.newlines = 0;
        true
    }
}
