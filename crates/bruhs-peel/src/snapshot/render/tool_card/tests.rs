use super::*;

fn call(tool: &str, input: serde_json::Value, output: &str) -> ToolCall {
    ToolCall {
        id: "call".into(),
        tool: tool.into(),
        input,
        text_offset: None,
        output: Some(output.into()),
        is_error: false,
    }
}

fn drawn(call: &ToolCall) -> (String, Vec<Paragraph>) {
    let text = desktop_tool_body_text(call);
    let row = Paragraph {
        inset: 31,
        guides: [
            Some(Guide {
                color: Rgb(1, 2, 3),
                inset: 12,
                above: 0,
                below: 25,
            }),
            None,
        ],
        ..Paragraph::default()
    };
    let body = Body::of(call);
    let parts = parts(call, &body, &appearance::transcript(), row);
    let shown = shown(&parts);
    assert_eq!(shown.join("\n"), text.trim_end_matches('\n'));
    let layouts: Vec<_> = parts.iter().map(|part| part.layout).collect();
    assert!(layouts
        .iter()
        .all(|p| (p.inset, p.end_inset) == (56, 28) && p.decoration == layouts[0].decoration));
    assert!(layouts[0].separator.is_some_and(|line| line.offset == -22));
    let guide = |p: &Paragraph| p.guides[0].map(|g| (g.above, g.below)).unwrap();
    assert_eq!(guide(&layouts[0]).0, 22);
    assert_eq!(guide(&layouts[layouts.len() - 1]).1, 25);
    assert!(layouts[1..].iter().all(|p| guide(p).0 == 0));
    assert!(layouts[1..].iter().all(|p| p.before == 0));
    (text, layouts)
}

#[test]
fn tool_output_sits_in_a_card_under_its_command_without_changing_the_text() {
    let command = serde_json::json!({"command": "cargo test\ncargo doc"});
    let (_, layouts) = drawn(&call("Bash", command.clone(), "one\n\ntwo\n"));
    let dividers = layouts.iter().filter(|p| p.line_height == TITLE_GAP);
    assert_eq!(dividers.count(), 1);
    let (text, layouts) = drawn(&call("Bash", command, ""));
    assert_eq!(text, "$ cargo test\ncargo doc");
    assert!(layouts.iter().all(|p| p.line_height == LINE));

    let read = serde_json::json!({"file_path": "src/fruit.rs"});
    let (_, layouts) = drawn(&call("Read", read, "const ORANGE: u32 = 7;"));
    assert_eq!(layouts.len(), 3);
    let (_, layouts) = drawn(&call("Search", serde_json::json!({}), "A check failed."));
    assert_eq!(layouts.len(), 1);
}

fn card(call: ToolCall) -> Vec<Part<'static>> {
    let call: &ToolCall = Box::leak(Box::new(call));
    let body = Box::leak(Box::new(Body::of(call)));
    let row = Paragraph {
        inset: 31,
        ..Paragraph::default()
    };
    parts(call, body, &appearance::transcript(), row)
}

fn shown(parts: &[Part<'_>]) -> Vec<String> {
    parts
        .iter()
        .map(|part| part.runs.iter().map(|(text, _)| text.as_ref()).collect())
        .collect()
}

fn ink(part: &Part<'_>, run: usize) -> Rgb {
    part.runs[run].1.foreground.expect("ink")
}

#[test]
fn an_edit_opens_as_a_diff_with_counts_and_a_sign_on_every_line() {
    let edit = serde_json::json!({
        "file_path": "src/fruit.rs",
        "old_string": "let a = 1;\nlet b = 2;\n",
        "new_string": "let a = 1;\nlet b = 3;\nlet c = 4;\n",
    });
    let parts = card(call("Edit", edit, "The file was updated."));
    assert_eq!(
        shown(&parts),
        [
            "src/fruit.rs\t+2 -1",
            "",
            "  let a = 1;",
            "- let b = 2;",
            "+ let b = 3;",
            "+ let c = 4;"
        ]
    );
    let decoration = parts[0].layout.decoration;
    assert!(decoration.is_some());
    assert!(parts.iter().all(|part| part.layout.decoration == decoration
        && part.layout.inset == parts[0].layout.inset
        && part.layout.end_inset == parts[0].layout.end_inset));
    assert!(parts[2..]
        .iter()
        .all(|part| part.layout.first_line_inset < Some(part.layout.inset)));
    assert_eq!(
        parts.last().unwrap().layout.after,
        0,
        "the space after the last row breaks the guide"
    );
    let (context, removed, added) = (ink(&parts[2], 0), ink(&parts[3], 0), ink(&parts[4], 0));
    assert!(context != removed && removed != added && added != context);
    assert_eq!(added, appearance::fruit(0x7fcc6e, 0x245521));
    assert_eq!(removed, appearance::danger_text());
    let header = parts[0].layout;
    assert_eq!(
        header.trailing.expect("counts at the edge").end,
        header.end_inset
    );
    assert!(parts[1..].iter().all(|part| part.layout.trailing.is_none()));
}

#[test]
fn a_new_file_opens_as_added_lines_without_a_phantom_removal() {
    let write = serde_json::json!({"file_path": "notes.md", "content": "One\n\nTwo\n"});
    let parts = card(call("Write", write, ""));
    assert_eq!(shown(&parts), ["notes.md\t+3", "", "+ One", "+ ", "+ Two"]);
}

#[test]
fn several_edits_in_one_call_share_a_card_and_total_their_lines() {
    let edits = serde_json::json!({"file_path": "a.rs", "edits": [
        {"old_string": "one", "new_string": "two"},
        {"old_string": "three", "new_string": ""},
    ]});
    let parts = card(call("MultiEdit", edits, "ok"));
    assert_eq!(
        shown(&parts),
        ["a.rs\t+1 -2", "", "- one", "+ two", "- three"]
    );
}

#[test]
fn a_long_new_file_says_how_many_lines_are_left_out() {
    let content = vec!["0123456789"; 1_000].join("\n");
    let write = serde_json::json!({"file_path": "long.txt", "content": content});
    let parts = card(call("Write", write, ""));
    let shown = shown(&parts);
    assert_eq!(shown[0], "long.txt\t+1000");
    let drawn = shown.len() - 3;
    assert_eq!(
        shown.last().unwrap(),
        &format!("  ... ({} more lines)", 1_000 - drawn)
    );
    assert!(shown[2..].iter().map(String::len).sum::<usize>() < 2_600);
}

#[test]
fn an_edit_without_both_sides_keeps_the_plain_card() {
    let input = serde_json::json!({"file_path": "a.rs", "new_string": "x"});
    let parts = card(call("Edit", input, "Updated"));
    assert_eq!(shown(&parts), ["a.rs", "", "Updated"]);
}

#[test]
fn a_question_lists_its_options_above_a_boxed_answer() {
    let input = serde_json::json!({
        "question": "Which fruit?", "options": ["Pear", {"label": "Plum"}]
    });
    let parts = card(call("AskUserQuestion", input, "Plum\nRipe"));
    assert_eq!(
        shown(&parts),
        ["Which fruit?", "Pear", "Plum", "Answer", "Plum", "Ripe"]
    );
    assert!(parts[..3]
        .iter()
        .all(|part| part.layout.decoration.is_none()));
    assert!(parts[3].layout.decoration.is_some());
    assert!(parts[3..]
        .iter()
        .all(|part| part.layout.decoration == parts[3].layout.decoration));
    assert!(parts[0].runs[0].1.size > parts[1].runs[0].1.size);
    assert!(parts[0].layout.separator.is_some());
}

#[test]
fn every_question_in_one_request_is_shown_before_it_is_answered() {
    let input = serde_json::json!({"questions": [
        {"header": "Fruit", "question": "Which fruit?", "options": [{"label": "Pear"}]},
        {"header": "Count", "question": "How many?", "options": [{"label": "One"}]},
    ]});
    let mut call = call("AskUserQuestion", input, "");
    call.output = None;
    assert!(!Body::of(&call).is_empty());
    assert_eq!(
        shown(&card(call)),
        ["Which fruit?", "Pear", "How many?", "One"]
    );
}

#[test]
fn guides_run_beside_a_question_without_an_answer_box() {
    let input = serde_json::json!({"question": "Which?", "options": ["Pear"]});
    let body = Body::of(&call("AskUserQuestion", input, ""));
    assert!(body.after() < AFTER);
    let row = Paragraph {
        guides: [
            Some(Guide {
                color: Rgb(1, 2, 3),
                inset: 12,
                above: 0,
                below: body.after() + 3,
            }),
            None,
        ],
        ..Paragraph::default()
    };
    let asked = call("AskUserQuestion", serde_json::json!({}), "");
    let parts = parts(&asked, &body, &appearance::transcript(), row);
    let last = parts.last().unwrap().layout.guides[0].unwrap();
    assert_eq!(last.below, body.after() + 3);
}

fn luminance(Rgb(r, g, b): Rgb) -> f64 {
    let linear = |v| {
        let x = f64::from(v) / 255.;
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

#[test]
fn changed_lines_are_tinted_and_unchanged_lines_are_not() {
    let edit = serde_json::json!({
        "file_path": "src/fruit.rs",
        "old_string": "one\ntwo\nthree",
        "new_string": "one\nTwo\nthree",
    });
    let parts = card(call("Edit", edit, "ok"));
    let fill = |at: usize| parts[at].layout.fill;
    assert!(
        fill(3).is_some() && fill(4).is_some(),
        "changed rows have no tint"
    );
    assert_ne!(fill(3).unwrap().color, fill(4).unwrap().color);
    for plain in [1, 2, 5] {
        assert_eq!(fill(plain), None);
    }
    for row in &parts[3..5] {
        let fill = row.layout.fill.unwrap();
        assert_eq!(
            (u16::from(fill.above), u16::from(fill.below)),
            (row.layout.before, row.layout.after),
            "neighboring tints must meet"
        );
        assert!(row.layout.decoration == parts[0].layout.decoration);
    }
}

#[test]
fn diff_lines_wrap_at_the_same_right_edge_as_other_tool_output() {
    let edit = serde_json::json!({"file_path": "a", "old_string": "x", "new_string": "y"});
    let read = serde_json::json!({"file_path": "a"});
    let end = |tool, input| card(call(tool, input, "one"))[0].layout.end_inset;
    assert_eq!(
        end("Edit", edit),
        end("Read", read),
        "diff lines wrap before other tool output"
    );
}

#[test]
fn an_opened_diff_touches_its_card_and_its_title_rule_like_the_desktop() {
    let edit = serde_json::json!({
        "file_path": "src/fruit.rs", "old_string": "one", "new_string": "two",
    });
    let diff = card(call("Edit", edit, "ok"));
    let first = diff[0].layout;
    let sides = first.card_padding.expect("sides");
    assert_eq!(
        (first.inset - sides.left, sides.right, sides.top),
        (31 + MARGIN, PADDING_X, PADDING_Y),
        "the card keeps its edges and its title"
    );
    let last = diff.last().unwrap().layout;
    assert_eq!(u16::from(last.fill.unwrap().below), sides.bottom);
    assert_eq!(sides.bottom, changes::BELOW, "one row edge and the border");
    let (rule, row) = (diff[1].layout, diff[2].layout);
    assert_eq!(
        rule.line_height,
        TITLE_RULE + BORDER,
        "rows touch the title's rule"
    );
    assert_eq!(u16::from(row.fill.unwrap().above), row.before);
    assert!(diff
        .iter()
        .all(|part| part.layout.card_padding == first.card_padding));
}

#[test]
fn a_diff_without_a_path_starts_at_the_top_of_its_card() {
    let edit = serde_json::json!({"old_string": "one", "new_string": "two"});
    let diff = card(call("Edit", edit, "ok"));
    assert_eq!(shown(&diff), ["- one", "+ two"]);
    let first = diff[0].layout;
    let sides = first.card_padding.expect("sides");
    assert_eq!(sides.top, sides.bottom);
    assert_eq!(first.before, BORDER + MARGIN + sides.top);
    assert_eq!(u16::from(first.fill.unwrap().above), sides.top);
}

#[test]
fn diff_text_stays_readable_on_its_tint_in_every_theme() {
    let edit = serde_json::json!({"file_path": "a", "old_string": "x", "new_string": "y"});
    for scheme in ["dark", "light"] {
        for theme in ["bruhs", "grove", "ocean", "ember", "iris"] {
            let key = format!("{scheme}_theme");
            let saved = serde_json::json!({"scheme": scheme, key: theme});
            let _guard = appearance::Desktop::from_saved(&saved).enter();
            let parts = card(call("Edit", edit.clone(), "ok"));
            for part in parts.iter().filter(|part| !part.runs[0].0.is_empty()) {
                let ground = luminance(part.layout.fill.unwrap().color);
                for run in 0..part.runs.len() {
                    let text = luminance(ink(part, run));
                    let ratio = (text.max(ground) + 0.05) / (text.min(ground) + 0.05);
                    assert!(ratio >= 4.5, "{scheme} {theme} diff text is {ratio:.2}:1");
                }
            }
        }
    }
}

#[test]
fn an_answer_box_is_as_tall_as_the_desktop_one() {
    let input = serde_json::json!({"question": "Which fruit?", "options": ["Pear"]});
    let parts = card(call("AskUserQuestion", input, "Pear"));
    let halves: u16 = parts[2..]
        .iter()
        .map(|part| part.layout.line_halves + part.layout.after * 2)
        .sum();
    assert_eq!(
        f64::from(halves + PADDING_Y * 4) / 2.,
        60.,
        "the answer box is not as tall as the desktop's"
    );
}
