use super::{Action, Context, Sidebar, Thread};
use bruhs_ui::input::markdown::{Mark, MarkEdit, Projection};
use peel::edit::{Command, TextEdit};
use std::ops::Range;

#[derive(Default)]
pub(crate) struct Formatting {
    pub(crate) plain: bool,
    pending: Option<Pending>,
}

struct Pending {
    key: u64,
    len: usize,
    caret: usize,
    marks: Vec<Mark>,
}

impl Formatting {
    pub(crate) fn pending(&self) -> bool {
        self.pending.is_some()
    }

    pub(crate) fn reconcile(&mut self, thread: Option<&Thread>) {
        if self.pending.as_ref().is_some_and(|p| {
            thread.is_none_or(|thread| p.key != thread.key || p.len != thread.draft.len())
        }) {
            self.pending = None;
        }
    }

    fn toggle(&mut self, thread: &Thread, caret: usize, mark: Mark) {
        let mut pending = self
            .pending
            .take()
            .filter(|p| p.caret == caret && p.key == thread.key)
            .unwrap_or_else(|| Pending {
                key: thread.key,
                len: thread.draft.len(),
                caret,
                marks: Vec::new(),
            });
        mark.toggle(&mut pending.marks);
        self.pending = (!pending.marks.is_empty()).then_some(pending);
    }

    pub(super) fn paste(
        &mut self,
        thread: &Thread,
        range: &Range<usize>,
        text: &str,
    ) -> Option<TextEdit> {
        let pending = self.pending.take()?;
        if pending.key != thread.key
            || !range.is_empty()
            || range.start != pending.caret
            || text.is_empty()
        {
            return None;
        }
        let source = &thread.draft;
        Some(
            Projection::new(source, Some(range.clone())).format_insertion(
                source,
                range.clone(),
                text,
                &pending.marks,
            ),
        )
    }

    fn inserted(&mut self, thread: &Thread, value: &str, caret: Option<usize>) -> Option<TextEdit> {
        let start = self.pending.as_ref()?.caret;
        let end = caret?;
        if start >= end
            || value.get(..start)? != thread.draft.get(..start)?
            || value.get(end..)? != thread.draft.get(start..)?
        {
            return None;
        }
        let mut edit = self.paste(thread, &(start..start), value.get(start..end)?)?;
        edit.range.end = end;
        Some(edit)
    }
}

impl Sidebar {
    pub(super) fn format_draft(
        &mut self,
        mark: Mark,
        range: Range<usize>,
        cx: &mut Context<Action>,
    ) {
        let Some(live) = self.live.as_mut().filter(|live| !live.formatting.plain) else {
            return;
        };
        let thread = &self.threads[&self.current];
        let source = &thread.draft;
        let projection = Projection::new(source, Some(range.clone()));
        let intent = projection.format_mark(source, range.clone(), mark);
        if matches!(intent, Some(MarkEdit::Pending)) {
            live.formatting.toggle(thread, range.start, mark);
            return;
        }
        live.formatting.pending = None;
        match intent {
            Some(MarkEdit::Move(byte)) => cx.focus_at("draft", byte),
            Some(MarkEdit::Replace(edit)) => self.apply_format(edit, cx),
            _ => {}
        }
    }

    pub(super) fn apply_format(&mut self, edit: TextEdit, cx: &mut Context<Action>) {
        let mut next = self.threads[&self.current].draft.clone();
        next.replace_range(edit.range.clone(), &edit.text);
        cx.focus_after_edit("draft", edit);
        self.edit_draft(next, None, cx);
    }

    pub(crate) fn commit_draft(
        &mut self,
        mut value: String,
        mut caret: Option<usize>,
        cx: &mut Context<Action>,
    ) {
        if let Some(live) = self.live.as_mut() {
            if let Some(edit) =
                live.formatting
                    .inserted(&self.threads[&self.current], &value, caret)
            {
                value.replace_range(edit.range.clone(), &edit.text);
                caret = Some(edit.selection.end);
                cx.focus_after_edit("draft", edit);
            }
            live.formatting.pending = None;
        }
        self.edit_draft(value, caret, cx);
    }
}

pub(crate) fn plain_newline(_: &str, range: Range<usize>, key: Command) -> Option<TextEdit> {
    let caret = range.start + 1;
    matches!(key, Command::Enter | Command::ShiftEnter)
        .then(|| TextEdit::insert(range, "\n".into(), caret))
}

pub(crate) fn plain_edit(source: &str, range: Range<usize>, key: Command) -> Option<TextEdit> {
    if key == Command::Enter {
        return None;
    }
    plain_newline(source, range, key)
}
