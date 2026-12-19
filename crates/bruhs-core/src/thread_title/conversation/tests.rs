use super::*;
#[test]
fn recent_requests_and_assistant_context_share_space_with_the_first_request() {
    let huge = format!("Initial 🦀 {} original end", "界".repeat(8_000));
    let mut turns = vec![TitleTurn {
        role: Role::User,
        text: &huge,
        files: &[],
    }];
    let history: Vec<_> = (0..30)
        .map(|i| format!("Request {i} {} finish {i}", "内容".repeat(1000)))
        .collect();
    turns.extend(history.iter().map(|text| TitleTurn {
        role: Role::User,
        text,
        files: &[],
    }));
    turns.push(TitleTurn {
        role: Role::Tool,
        text: "SECRET TOOL OUTPUT",
        files: &[],
    });
    turns.push(TitleTurn {
        role: Role::Assistant,
        text: "The affected component is the compositor.",
        files: &[],
    });
    let result = conversation(turns);
    assert!(units(&result.text) <= 8_000);
    for value in [
        OMITTED,
        "Initial 🦀",
        "original end",
        "Request 29",
        "finish 29",
        "ASSISTANT:\nThe affected component",
    ] {
        assert!(result.text.contains(value), "{value}");
    }
    assert!(!result.text.contains("Request 2 ") && !result.text.contains("SECRET TOOL"));
}
#[test]
fn first_image_and_three_recent_attachments_keep_their_original_order() {
    let files: Vec<_> = (0..8)
        .map(|i| UploadedFile {
            name: format!("{i}.png"),
            path: i.to_string(),
        })
        .collect();
    let result = conversation(files.iter().map(|file| TitleTurn {
        role: Role::User,
        text: "",
        files: std::slice::from_ref(file),
    }));
    assert_eq!(
        result
            .files
            .iter()
            .map(|f| f.path.as_str())
            .collect::<Vec<_>>(),
        ["0", "5", "6", "7"]
    );
    assert!(result.text.ends_with("USER:\n[Attachments: 7.png]"));
}
