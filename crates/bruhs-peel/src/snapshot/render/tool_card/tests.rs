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
    let parts = parts(call, &text, &appearance::transcript(), row);
    let shown: Vec<_> = parts.iter().map(|part| part.text).collect();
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
