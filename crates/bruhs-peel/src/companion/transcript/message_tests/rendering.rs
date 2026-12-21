use super::*;

#[test]
fn phone_list_markers_use_their_visible_width_and_keep_copyable_spaces() {
    let source = "- café 🍊\n\n9. **first**\n10. second";
    let page: MobileThreadSnapshot = serde_json::from_value(serde_json::json!({
        "thread":{"id":"test","title":"Test","project":"local","state":"idle","updated_at_ms":1},
        "messages":[{"index":0,"reference":"list","role":"assistant","at_ms":1,
            "text":source,"full_bytes":source.len(),"byte_offset":0,"streaming":false}],
        "model":"","queued_prompts":0,"laptop_action_required":false
    }))
    .unwrap();
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        let transcript = Transcript::new(Arc::new(page.clone()), mode, true, true);
        let snapshot = transcript.snapshot();
        let text = snapshot.text();
        assert!(text.starts_with("• café 🍊\n9. first\n10. second"));
        let runs = snapshot.runs();
        for (label, indent, before) in [("•", 18, 0), ("9.", 28, 12), ("10.", 38, 4)] {
            let run = runs
                .iter()
                .find(|r| &text[r.bytes.clone()] == label)
                .unwrap();
            let p = run.paragraph.unwrap();
            assert_eq!(p.first_line_inset, Some(0));
            assert_eq!(p.inset, indent, "{label} continuation");
            assert_eq!(p.before, before);
            assert_eq!(
                run.style.foreground,
                Some(peel::Rgb::from_hex(
                    appearance::prose_for(mode).palette.text[3]
                ))
            );
        }
    }
}

#[test]
fn phone_reply_snippet_preserves_the_language_body_and_token_colors() {
    let source =
        "🍊\n\n```rs example\nlet item = 42;\n\tprintln!(\"🍊\");\n\n```\n\n~~~unknown\nplain\n~~~";
    let page: MobileThreadSnapshot = serde_json::from_value(serde_json::json!({
        "thread":{"id":"test","title":"Test","project":"local","state":"idle","updated_at_ms":1},
        "messages":[{"index":0,"reference":"code","role":"assistant","at_ms":1,
            "text":source,"full_bytes":source.len(),"byte_offset":0,"streaming":false}],
        "model":"","queued_prompts":0,"laptop_action_required":false
    }))
    .unwrap();
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        let transcript = Transcript::new(Arc::new(page.clone()), mode, true, true);
        let snapshot = transcript.snapshot();
        let text = snapshot.text();
        let units: Vec<_> = text.encode_utf16().collect();
        let mut blocks = Vec::new();
        snapshot.visit_snippets(0..units.len(), |_, s| {
            blocks.push((s.label, String::from_utf16(&units[s.utf16]).unwrap()));
        });
        assert_eq!(blocks.len(), 2, "phone reply lost its code blocks");
        assert_eq!(
            blocks[0],
            ("Rust", "let item = 42;\n\tprintln!(\"🍊\");\n".into())
        );
        assert_eq!(blocks[1], ("Code", "plain".into()));
        let color = |needle: &str| {
            let at = text.find(needle).unwrap();
            snapshot
                .runs()
                .iter()
                .find(|r| r.bytes.contains(&at))
                .unwrap()
                .style
                .foreground
        };
        assert_ne!(color("let"), color("item"));
        assert_ne!(color("42"), color("item"));
        assert!(!text.contains("Copy"));
    }

    let mut page = page;
    page.messages[0].full_bytes += 1;
    let short = Transcript::new(Arc::new(page.clone()), ThemeMode::Dark, true, true);
    let snapshot = short.snapshot();
    let start = snapshot
        .text()
        .split("let item")
        .next()
        .unwrap()
        .encode_utf16()
        .count();
    assert!(snapshot.snippet_at(start).unwrap().partial);
    page.messages[0].byte_offset = 1;
    let tail = Transcript::new(Arc::new(page), ThemeMode::Dark, true, true);
    assert!(!tail.snapshot().has_snippets());
}

#[test]
fn phone_transcript_notices_are_distinct_from_the_selectable_reply_source() {
    let model = inbox(true, "");
    let Some(History::Ready(page)) = model.history else {
        panic!("loaded thread")
    };
    let mut page = page.source().clone();
    let raw = "See [details](https://example.org)";
    let warning = "Build stopped. Check the project on your computer.";
    page.messages[0].role = "assistant".into();
    page.messages[0].text = raw.into();
    page.messages[0].full_bytes = raw.len();
    page.messages[1].text = warning.into();
    page.messages[1].full_bytes = warning.len();
    page.messages[1].notice = Some(warning.into());
    let mut empty = page.messages[1].clone();
    empty.index += 1;
    empty.reference = "missing".into();
    empty.text.clear();
    empty.full_bytes = 0;
    empty.notice = None;
    page.messages.push(empty);
    let page = Arc::new(page);
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
        let transcript = Transcript::new(page.clone(), mode, true, true);
        let snapshot = transcript.snapshot();
        let text = snapshot.text();
        assert!(text.starts_with(raw));
        for notice in [
            warning,
            "No reply received. Check the agent on your computer.",
        ] {
            assert_eq!(text.matches(notice).count(), 1);
            let at = text.find(notice).unwrap();
            let run = snapshot
                .runs()
                .into_iter()
                .find(|run| run.bytes.contains(&at))
                .unwrap();
            let paragraph = run.paragraph.expect("reply warning lost its layout");
            assert_eq!(paragraph.inset, 25);
            assert_eq!(paragraph.line_height, 21);
            assert_eq!(run.style.size, 14);
            assert_eq!(
                run.style.foreground,
                Some(peel::Rgb::from_hex(
                    appearance::prose_for(mode).palette.text[2]
                ))
            );
        }
        assert_eq!(
            transcript
                .menu
                .targets
                .iter()
                .filter(|t| t.name.ends_with("Message actions"))
                .count(),
            1
        );
        let desktop = Transcript::new(page.clone(), mode, false, true).snapshot();
        assert!(desktop.text().contains(warning));
    }
}
