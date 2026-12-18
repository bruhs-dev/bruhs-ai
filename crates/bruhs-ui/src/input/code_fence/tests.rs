use super::*;
use crate::input::markdown::Projection;
#[test]
fn fence_language_alias_preserves_source_and_highlights_pasted_code() {
    let source = "~~~GoLang   title=猫.go\nfunc main() {}\n~~~";
    let projection = Projection::new(source, None);
    let fence = &projection.fences[0];
    let (range, replacement) = fence.language_edit(source, "go");
    assert_eq!(replacement, "GoLang", "choosing Go rewrote its fence alias");
    assert_eq!(&source[range], replacement);
    assert!(highlight(source, &projection.fences)
        .iter()
        .any(|(range, kind)| { *kind == TokenColor::Keyword && &source[range.clone()] == "func" }));
}

#[test]
fn fence_language_powershell_marks_keywords_names_and_strings() {
    let mut colors = Vec::new();
    syntax::highlight_code("powershell", "if ($x) { Get-Item '猫' }", 0, &mut colors);
    assert!(colors.iter().any(|(_, color)| *color == TokenKind::Keyword));
    assert!(colors.iter().any(|(_, color)| *color == TokenKind::Name));
    assert!(colors.iter().any(|(_, color)| *color == TokenKind::String));
}

#[test]
fn indentation_projection_and_language_edits_preserve_source_boundaries() {
    let source = "~~~~  rs  extra\n猫\n  友\n~~~~";
    let projection = Projection::new(source, None);
    let fence = &projection.fences[0];
    let (tag, plain) = fence.language_edit(source, "");
    assert_eq!(plain, "text");
    assert_eq!(&source[tag], "rs");
    assert_eq!(fence.language_edit(source, "rust").1, "rs");
    for ch in ['猫', '友'] {
        let at = source.find(ch).unwrap();
        let drawn = projection.to_display(at);
        assert_eq!(projection.text[drawn..].chars().next(), Some(ch));
        assert_eq!(projection.to_value(drawn), at);
    }
    let selected = source.find('猫').unwrap()..source.find('友').unwrap() + '友'.len_utf8();
    let edit = indent(source, selected.clone(), &projection.fences, false).unwrap();
    let mut next = source.to_owned();
    next.replace_range(edit.range, &edit.text);
    assert!(next.contains("  猫\n    友"));
    let unindent = indent(
        &next,
        edit.selection,
        &Projection::new(&next, None).fences,
        true,
    )
    .unwrap();
    next.replace_range(unindent.range, &unindent.text);
    assert_eq!(next, source);
    assert_eq!(unindent.selection, selected);

    let source = "```py\nfield\n```\n```";
    let cursor = source.find("\n```\n").unwrap() + 4;
    let edit = newline(
        source,
        cursor..cursor,
        &Projection::new(source, None).fences,
    )
    .unwrap();
    let mut next = source.to_owned();
    next.replace_range(edit.range, &edit.text);
    assert_eq!(next, "```py\nfield\n```\n");
}
#[test]
fn fenced_source_ranges_keep_metadata_and_multiline_colors() {
    let source = "~~~~rs extra\n/* 猫\nstill */ let x = 42;\n~~~\n~~~~\nnext";
    let projection = Projection::new(source, None);
    let fence = &projection.fences[0];
    assert_eq!(&source[fence.tag.clone()], "rs");
    assert_eq!(
        &source[fence.body.clone()],
        "/* 猫\nstill */ let x = 42;\n~~~\n"
    );
    assert_eq!(source[fence.closing.clone()].trim(), "~~~~");
    let tokens = highlight(source, &projection.fences);
    for (pattern, color) in [("still", TokenColor::Comment), ("42", TokenColor::Constant)] {
        let position = source.find(pattern).unwrap();
        assert!(tokens
            .iter()
            .any(|(range, c)| range.contains(&position) && *c == color));
    }
    assert!(!projection.text.contains("~~~~"));
    let unfinished = Projection::new("```py\nprint('猫')", None);
    assert!(unfinished.fences[0].closing.is_empty());
}
