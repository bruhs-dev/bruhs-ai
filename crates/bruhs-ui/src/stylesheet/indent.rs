use std::ops::Range;

/// The source range, replacement text and optional selection after a CSS indentation edit.
pub type IndentEdit = (Range<usize>, String, Option<Range<usize>>);

/// Indent or unindent the current line or a UTF-8 selection by two spaces.
pub fn indent_edit(text: &str, selection: Range<usize>, reverse: bool) -> Option<IndentEdit> {
    text.get(selection.clone())?;
    let start = text[..selection.start].rfind('\n').map_or(0, |i| i + 1);
    let strip = |line: &str| {
        if line.starts_with("  ") {
            2
        } else if line.starts_with([' ', '\t']) {
            1
        } else {
            0
        }
    };
    if selection.is_empty() {
        if !reverse {
            return Some((selection, "  ".into(), None));
        }
        let length = strip(&text[start..]);
        let caret = selection.start.saturating_sub(length).max(start);
        return (length > 0).then_some((start..start + length, String::new(), Some(caret..caret)));
    }
    let end = selection.end - usize::from(text[..selection.end].ends_with('\n'));
    let lines = text[start..end]
        .split('\n')
        .map(|line| {
            if reverse {
                line[strip(line)..].to_owned()
            } else {
                format!("  {line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    let after = start..start + lines.len();
    Some((start..end, lines, Some(after)))
}
