use super::*;
use bruhs_models::logic::context_chip::{expand_prompt, insert_chip, ChipKind};

fn editor() -> (Session<Sidebar>, Log) {
    let (app, log) = test_model(None);
    (Session::new(app, 1120., 720.), log)
}

fn language_action() -> (&'static str, Input) {
    if cfg!(target_os = "macos") {
        ("draft", Input::EditorHeader(None, None))
    } else {
        ("draft-language", Input::Activate)
    }
}

fn open(ui: &mut Session<Sidebar>, selection: std::ops::Range<usize>) {
    let source = draft(ui).to_owned();
    let (target, event) = language_action();
    assert!(ui.input_with_selection(target, event, |key| {
        assert_eq!(key, "draft");
        Some((source, selection))
    }));
}

#[test]
fn composer_language_preserves_selected_block_metadata_and_chips() {
    let (mut app, log) = test_model(None);
    let text = "🍎\n```py\npass\n```\n~~~js title=demo\n🍊 café\n~~~\n";
    let (source, _, chips) = insert_chip(
        text,
        &[],
        text.len(),
        "source",
        ChipKind::File {
            path: "src/a.rs".into(),
        },
    );
    let thread = app.threads.get_mut(&app.current).unwrap();
    thread.draft.clone_from(&source);
    thread.chips = chips;
    let mut ui = Session::new(app, 1120., 720.);
    let start = source.find("🍊").unwrap();
    let end = start + "🍊 café".len();
    open(&mut ui, start..end);
    assert_eq!(ui.take_focus(), Some("language-search"));
    assert!(ui.input("language-search", Input::Edit("RS".into())));
    assert!(ui.input("language-search", Input::Activate));
    let expected = source.replace("~~~js", "~~~rust");
    assert_eq!(draft(&ui), expected);
    assert_eq!(
        ui.take_editor_selection(),
        Some(("draft", Some(start + 2..end + 2)))
    );
    let model = ui.model();
    let thread = &model.threads[&model.current];
    assert_eq!(thread.chips.len(), 1);
    assert!(expand_prompt(&thread.draft, &thread.chips).contains("File: src/a.rs"));
    assert!(log.borrow().is_empty());
}

#[test]
fn composer_language_ignores_inline_ticks_and_retains_original_tags() {
    let (mut ui, log) = editor();
    for text in ["x ```example```", "    ```rs\n    42", "x\n~\n"] {
        assert!(ui.input("draft", Input::Edit(text.into())));
        assert!(ui.node("draft-language").is_none(), "{text}");
    }
    for (tag, query, result) in [
        ("JS title=x", "javascript", "JS title=x"),
        ("custom語", "", "custom語"),
        ("ts title=x", "plaintext", "text title=x"),
        ("", "py", "python"),
        ("  rs  ", "text", ""),
    ] {
        let source = format!("```{tag}\n42\n```");
        assert!(ui.input("draft", Input::Edit(source.clone())));
        open(&mut ui, 0..0);
        if !query.is_empty() {
            assert!(ui.input("language-search", Input::Edit(query.into())));
        }
        assert!(ui.input("language-search", Input::Activate));
        assert_eq!(draft(&ui), format!("```{result}\n42\n```"));
        assert_eq!(ui.take_editor_selection(), Some(("draft", Some(0..0))));
    }
    assert!(log.borrow().is_empty());
}

#[test]
fn composer_language_asks_which_block_and_keeps_selection_on_cancel() {
    let (mut ui, log) = editor();
    let source = "outside\n```rs\na\n```\n\n~~~py\nb\n~~~\nafter";
    assert!(ui.input("draft", Input::Edit(source.into())));
    open(&mut ui, 0..7);
    assert_eq!(ui.take_focus(), Some("language-blocks"));
    ui.resize(315., 540.);
    let bounds = ui.dialog_bounds().unwrap();
    assert!(bounds.x >= 8. && bounds.x + bounds.width <= 307.);
    assert!(bounds.y >= 8. && bounds.y + bounds.height <= 532.);
    assert!(ui.input("language-blocks", Input::Down));
    assert!(ui.input("language-blocks", Input::Activate));
    assert_eq!(ui.take_focus(), Some("language-search"));
    assert!(ui.input("language-search", Input::Edit("nothing matches".into())));
    assert!(ui.node("language-empty").is_some());
    assert!(ui.node("language-options").is_none());
    ui.input("language-search", Input::Activate);
    assert!(ui.node("language-empty").is_some());
    assert!(ui.input("language-search", Input::Cancel));
    assert_eq!(draft(&ui), source);
    assert_eq!(ui.take_editor_selection(), Some(("draft", Some(0..7))));
    open(&mut ui, 0..7);
    assert!(ui.input("language-blocks", Input::Down));
    assert!(ui.input("language-blocks", Input::Activate));
    assert!(ui.input("language-search", Input::Edit("c++".into())));
    assert!(ui.input("language-search", Input::Activate));
    assert_eq!(draft(&ui), source.replace("~~~py", "~~~cpp"));
    assert!(log.borrow().is_empty());
}

#[test]
fn composer_language_rejects_composition_stale_selection_and_late_results() {
    let (mut ui, log) = editor();
    let source = "🍎\n```rs\ncode\n```";
    assert!(ui.input("draft", Input::Edit(source.into())));
    for old in [
        None,
        Some(("old".to_string(), 0..0)),
        Some((source.to_owned(), 1..2)),
    ] {
        let (target, event) = language_action();
        assert!(!ui.input_with_selection(target, event, |_| old));
        assert!(ui.dialog_bounds().is_none());
    }
    open(&mut ui, 0..0);
    assert!(ui.input("language-search", Input::Edit("json".into())));
    let id = ui.node("language-options").unwrap().selected.unwrap();
    ui.dispatch(Action::Draft("updated".into()));
    assert!(ui.dialog_bounds().is_none());
    ui.dispatch(Action::Language(super::super::languages::Event::Choose(id)));
    assert_eq!(draft(&ui), "updated");
    assert!(ui.input("draft", Input::Edit(source.into())));
    open(&mut ui, 0..0);
    ui.dispatch(Action::Language(super::super::languages::Event::Choose(id)));
    assert!(ui.dismiss_dialog());
    assert_eq!(draft(&ui), source);
    assert!(log.borrow().is_empty());
}

#[test]
fn composer_language_survives_streaming_and_resize_without_sending() {
    let (mut ui, log) = editor();
    send(&mut ui, "first");
    let source = "```js\n42\n```";
    assert!(ui.input("draft", Input::Edit(source.into())));
    open(&mut ui, 6..8);
    assert!(ui.input("language-search", Input::Edit("toml".into())));
    let id = ui.node("language-options").unwrap().selected;
    log.borrow()[0]
        .borrow_mut()
        .send(Event::Text("answer".into()));
    ui.poll_local(|| {});
    ui.resize(640., 480.);
    assert_eq!(ui.node("language-options").unwrap().selected, id);
    assert!(ui.input("language-search", Input::Activate));
    assert_eq!(draft(&ui), source.replace("js", "toml"));
    assert_eq!(ui.take_editor_selection(), Some(("draft", Some(8..10))));
    assert!(reply(&ui).text().contains("answer"));
    assert_eq!(log.borrow().len(), 1);
}

#[test]
fn rich_composer_formats_the_selected_text_before_workspace_shortcuts() {
    let (mut ui, log) = editor();
    let source = "猫 draft";
    assert!(ui.input("draft", Input::Edit(source.into())));
    let bold = peel::Shortcut::character('b', false, false);
    assert!(ui.press_shortcut(bold, Some("draft"), 11, false, |_| Some((
        source.into(),
        0..3
    ))));
    assert_eq!(
        draft(&ui),
        "**猫** draft",
        "bold failed to format the focused composer"
    );
    assert!(ui.node("threads").is_some());
    assert_eq!(ui.take_editor_selection(), Some(("draft", Some(2..5))));
    assert!(ui.press_shortcut(bold, Some("draft"), 11, false, |_| Some((
        "**猫** draft".into(),
        2..5
    ))));
    assert_eq!(draft(&ui), source);
    assert_eq!(ui.take_editor_selection(), Some(("draft", Some(0..3))));
    let italic = peel::Shortcut::character('i', false, false);
    assert!(
        ui.press_shortcut(italic, Some("draft"), 34, false, |_| Some((
            source.into(),
            0..3
        )))
    );
    assert!(ui.input("draft", Input::Activate));
    assert_eq!(log.borrow()[0].borrow().request.prompt, "*猫* draft");
}

#[test]
fn rich_composer_plain_mode_disables_structural_edits_and_the_fence_picker() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    std::fs::write(
        &path,
        r#"{"threads":[],"composer_rich_text":false,"send_shortcut":"mod-enter"}"#,
    )
    .unwrap();
    let (app, log) = test_model(None);
    let app = recovery::open_store(app, dir.path(), &path).unwrap();
    let mut ui = Session::new(app, 1280., 740.);
    let source = "```rs\n42\n```";
    assert!(ui.input("draft", Input::Edit(source.into())));
    assert!(
        ui.node("draft-language").is_none(),
        "plain text still showed the code language picker"
    );
    assert!(ui.input("draft", Input::Edit("- list".into())));
    assert_eq!(
        ui.editor_command("draft", 6..6, edit::Command::Enter),
        Some(7..7)
    );
    assert_eq!(draft(&ui), "- list\n");
    assert!(ui.shortcut(peel::Shortcut::character('b', false, false), Some("draft")));
    assert!(ui.node("threads").is_none());
    assert!(log.borrow().is_empty());
}

#[test]
fn rich_composer_rejects_invalid_and_fenced_selections_without_falling_through() {
    let (mut ui, log) = editor();
    let source = "```rs\n猫\n```";
    assert!(ui.input("draft", Input::Edit(source.into())));
    let bold = peel::Shortcut::character('b', false, false);
    for selection in [
        None,
        Some(("old".to_owned(), 0..3)),
        Some((source.into(), 6..7)),
        Some((source.into(), 6..9)),
    ] {
        assert!(ui.press_shortcut(bold, Some("draft"), 11, false, |_| selection.clone()));
        assert_eq!(draft(&ui), source);
        assert!(ui.node("threads").is_some());
    }
    assert!(ui.shortcut(bold, Some("filter")));
    assert!(ui.node("threads").is_none());
    assert!(log.borrow().is_empty());
}

#[test]
fn rich_composer_pending_marks_toggle_once_and_require_the_same_insertion_point() {
    let (mut ui, _) = editor();
    let bold = peel::Shortcut::character('b', false, false);
    let italic = peel::Shortcut::character('i', false, false);
    for key in [bold, italic, bold] {
        assert!(ui.shortcut(key, Some("draft")));
        assert_eq!(draft(&ui), "");
    }
    assert!(
        ui.input_with_selection("draft", Input::Edit("猫".into()), |_| Some((
            "猫".into(),
            3..3
        )))
    );
    assert_eq!(draft(&ui), "*猫*");
    assert_eq!(ui.take_editor_selection(), Some(("draft", Some(4..4))));
    assert!(
        ui.press_shortcut(italic, Some("draft"), 34, false, |_| Some((
            "*猫*".into(),
            4..4
        )))
    );
    assert_eq!(ui.take_editor_selection(), Some(("draft", Some(5..5))));
    assert!(ui.shortcut(bold, Some("draft")));
    assert!(
        ui.input_with_selection("draft", Input::Edit("A*猫*".into()), |_| Some((
            "A*猫*".into(),
            1..1
        )))
    );
    assert_eq!(draft(&ui), "A*猫*");
    assert!(ui.input("draft", Input::Edit("A*猫*B".into())));
    assert_eq!(draft(&ui), "A*猫*B");
}

#[test]
fn rich_composer_preserves_the_shortcut_edited_markdown_in_the_queue() {
    let (mut ui, _) = editor();
    send(&mut ui, "start");
    let source = "猫 draft";
    assert!(ui.input("draft", Input::Edit(source.into())));
    assert!(ui.press_shortcut(
        peel::Shortcut::character('i', false, false),
        Some("draft"),
        34,
        false,
        |_| Some((source.into(), 0..3))
    ));
    assert!(ui.input("draft", Input::Activate));
    assert!(draft(&ui).is_empty());
    assert_eq!(queued(&ui)[0].1, "*猫* draft");
}

#[test]
fn rich_composer_toggles_only_the_clicked_markdown_task_and_keeps_selection() {
    let (mut ui, log) = editor();
    let source = "- [X] 🍊\n- [ ] Review\n\n```md\n- [ ] Example\n```\n\nProse [x] tail";
    assert!(ui.input("draft", Input::Edit(source.into())));
    let emoji = source.find('🍊').unwrap();
    let selected = emoji..emoji + '🍊'.len_utf8();
    let marker = source.find("[ ]").unwrap();
    for at in [marker + 1, marker + 2, marker] {
        assert_eq!(
            ui.editor_command("draft", selected.clone(), edit::Command::Click(at)),
            Some(selected.clone()),
            "clicking the task marker should preserve the draft selection"
        );
    }
    let checked = source.replacen("[ ]", "[x]", 1);
    assert_eq!(draft(&ui), checked);
    for at in [
        0,
        marker - 1,
        marker + 3,
        emoji + 1,
        source.rfind("[ ]").unwrap(),
        source.rfind("[x]").unwrap(),
        source.len(),
        usize::MAX,
    ] {
        assert_eq!(
            ui.editor_command("draft", selected.clone(), edit::Command::Click(at)),
            None
        );
        assert_eq!(draft(&ui), checked);
    }
    assert_eq!(
        ui.editor_command("draft", 0..0, edit::Command::Click(3)),
        Some(0..0)
    );
    let sent = checked.replacen("[X]", "[ ]", 1);
    assert_eq!(draft(&ui), sent);
    assert!(log.borrow().is_empty());
    assert!(ui.input("draft", Input::Activate));
    assert_eq!(log.borrow()[0].borrow().request.prompt, sent);
}

#[test]
fn rich_composer_plain_mode_leaves_task_clicks_to_text_selection() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    std::fs::write(&path, r#"{"threads":[],"composer_rich_text":false}"#).unwrap();
    let (app, log) = test_model(None);
    let mut ui = Session::new(
        recovery::open_store(app, dir.path(), &path).unwrap(),
        1280.,
        740.,
    );
    let source = "- [ ] Review";
    assert!(matches!(
        &ui.node("draft").unwrap().control,
        peel::Control::Editor {
            presentation: None,
            ..
        }
    ));
    assert!(ui.input("draft", Input::Edit(source.into())));
    assert_eq!(
        ui.editor_command("draft", 6..6, edit::Command::Click(3)),
        None
    );
    assert_eq!(draft(&ui), source);
    assert!(log.borrow().is_empty());
}

#[test]
fn rich_composer_presents_the_same_tasks_and_inline_marks_as_gpui() {
    use peel::edit::Display;
    let (mut ui, log) = editor();
    let source = "- [x] 🍊 **Bold** and *italic*\n- [ ] Review ~~obsolete~~ and `code`";
    assert!(ui.input("draft", Input::Edit(source.into())));
    let peel::Control::Editor {
        style: Some(style),
        presentation,
        ..
    } = &ui.node("draft").unwrap().control
    else {
        panic!("missing styled draft")
    };
    let paint = presentation.expect("rich draft still displays raw Markdown");
    let spans = (paint.render)(source, style, paint.accent).spans;
    let at = |needle: &str| {
        let pos = source.find(needle).unwrap();
        &spans.iter().find(|s| s.range.contains(&pos)).unwrap().style
    };
    assert!(at("Bold").font != style.text.font);
    assert!(at("italic").font != style.text.font);
    assert!(at("Bold").font != at("italic").font);
    assert!(at("obsolete").strikethrough);
    assert!(at("code").background.is_some());
    for caret in [
        6,
        source.find("Bold").unwrap(),
        source.find("code").unwrap(),
        source.len(),
    ] {
        let mut display = String::new();
        let mut start = 0;
        for span in &spans {
            display.push_str(&source[start..span.range.start]);
            let raw = &source[span.range.clone()];
            match &span.display {
                Display::Text => display.push_str(raw),
                Display::Delimiter(outer) if outer.start <= caret && caret <= outer.end => {
                    display.push_str(raw)
                }
                Display::Symbol(symbol) => display.push(*symbol),
                _ => {}
            }
            start = span.range.end;
        }
        display.push_str(&source[start..]);
        let expected = bruhs_ui::input::markdown::Projection::new(source, Some(caret..caret));
        assert_eq!(display, expected.text);
    }
    assert_eq!(draft(&ui), source);
    assert!(ui.input("draft", Input::Activate));
    assert_eq!(log.borrow()[0].borrow().request.prompt, source);
}

#[test]
fn rich_composer_wraps_list_bodies_at_the_shared_gutter() {
    let (mut ui, _) = editor();
    let source =
        "🍊\n\n- [x] First\n  continued\n  - [ ] Nested\n\n9. One\n10. Two\n\n~~~\n- example\n~~~";
    assert!(ui.input("draft", Input::Edit(source.into())));
    let peel::Control::Editor {
        style: Some(style),
        presentation: Some(paint),
        ..
    } = &ui.node("draft").unwrap().control
    else {
        panic!("missing rich presentation")
    };
    let layout = (paint.render)(source, style, paint.accent);
    let line = |prefix: &str| {
        layout
            .indents
            .iter()
            .find(|i| source[i.start..].starts_with(prefix))
            .expect("list continuation has no gutter")
    };
    let first = line("- [x]");
    let other = line("  continued");
    assert!((first.continuation - 23.2).abs() < 0.01);
    assert!((first.first_line + 2. * 0.62 * 14. - first.continuation).abs() < 0.01);
    assert_eq!(other.continuation, first.continuation);
    assert!((line("  - [ ]").continuation - 68.4).abs() < 0.01);
    assert_eq!(line("9.").continuation, line("10.").continuation);
    assert!(line("9.").first_line > line("10.").first_line);
    assert_eq!(layout.headers.len(), 1);
    let body = &layout.headers[0].body;
    assert_eq!(&source[body.clone()], "- example\n");
    let code = line("- example");
    assert_eq!(code.start, body.start);
    assert_eq!(code.body, code.start, "code must not acquire a bullet");
    assert_eq!(code.first_line, code.continuation);
    assert!((code.first_line - 2. * 0.62 * 14.).abs() < 0.01);
    assert_eq!(
        layout
            .indents
            .iter()
            .filter(|i| !body.contains(&i.start))
            .count(),
        5
    );
    assert_eq!(layout.indents.len(), 6);
    assert_eq!(
        (paint.render)("1. Item", style, paint.accent).indents.len(),
        1
    );
    assert_eq!(draft(&ui), source);
}

#[test]
fn composer_language_header_targets_its_block_with_the_selection_elsewhere() {
    let (mut ui, log) = editor();
    let source = "🍎\n```py\npass\n```\n\n~~~js title=demo\n🍊 café\n~~~\nDone";
    assert!(ui.input("draft", Input::Edit(source.into())));
    let start = source.find("~~~js").unwrap();
    let input = Input::EditorHeader(Some(start), Some([20, 32, 140, 32]));
    assert!(ui.input_with_selection("draft", input, |_| Some((source.into(), 0..4))));
    assert_eq!(ui.take_focus(), Some("language-search"));
    assert!(ui.input("language-search", Input::Edit("rs".into())));
    assert!(ui.input("language-search", Input::Activate));
    assert_eq!(draft(&ui), source.replace("~~~js", "~~~rust"));
    assert_eq!(ui.take_editor_selection(), Some(("draft", Some(0..4))));
    assert!(log.borrow().is_empty());
}

#[test]
fn composer_language_headers_preserve_source_and_bound_controls() {
    let (mut ui, _) = editor();
    let source = "```py\npass\n```\n\n~~~js title=demo\n🍊 café\n~~~";
    assert!(ui.input("draft", Input::Edit(source.into())));
    let peel::Control::Editor {
        style: Some(style),
        presentation: Some(paint),
        ..
    } = &ui.node("draft").unwrap().control
    else {
        unreachable!()
    };
    let layout = (paint.render)(source, style, paint.accent);
    let labels: Vec<_> = layout
        .headers
        .iter()
        .map(|h| (h.label.as_str(), &source[h.body.clone()]))
        .collect();
    assert_eq!(labels, [("Python", "pass\n"), ("JavaScript", "🍊 café\n")]);
    assert_eq!(draft(&ui), source);
    let many = "```rs\n42\n```\n".repeat(bruhs_ui::input::code_fence::MAX_INLINE_HEADERS + 1);
    assert!(ui.input("draft", Input::Edit(many)));
    assert!(ui.node("draft-language").is_some());
}

#[test]
fn draft_code_tokens_stay_readable_on_their_actual_panel() {
    let (mut ui, _) = window();
    let source = "```rs\nfn greet(name: String) { let n = 42; println!(\"🍊\"); } // café\n```";
    assert!(ui.input("draft", Input::Edit(source.into())));
    let peel::Control::Editor {
        style: Some(style),
        presentation: Some(paint),
        ..
    } = &ui.node("draft").unwrap().control
    else {
        unreachable!()
    };
    let layout = (paint.render)(source, style, paint.accent);
    let color = |peel::Rgb(r, g, b)| bruhs_models::theme::color::Rgb::from_rgba8([r, g, b, 255]);
    let panel = color(layout.headers[0].background);
    for token in ["fn", "greet", "String", "42", "\"🍊\"", "// café"] {
        let start = source.find(token).unwrap();
        let span = layout
            .spans
            .iter()
            .find(|s| s.range.contains(&start))
            .unwrap();
        let ink = color(span.style.foreground.unwrap());
        let ratio = ink.contrast(panel);
        assert!(
            ratio >= 4.5,
            "draft code contrast is below 4.5 for {token}: {ratio}"
        );
    }
}

#[test]
fn reply_snippet_finishes_even_when_the_last_fence_is_missing() {
    let (mut ui, log) = window();
    let snippets = |text: &peel::TextSnapshot| {
        let mut flags = vec![];
        text.visit_snippets(0..text.utf16_len(), |_, item| {
            assert_eq!(
                text.snippet_at(item.utf16.start).unwrap().partial,
                item.partial
            );
            flags.push(item.partial);
        });
        flags
    };
    for i in 0..2 {
        send(&mut ui, "question");
        log.borrow()[i]
            .borrow_mut()
            .send(Event::Text("```rs\nlet n = 42;".into()));
        ui.poll_local(|| {});
        let open = reply(&ui);
        let mut expected = vec![false; i];
        expected.push(true);
        assert_eq!(snippets(&open), expected);
        log.borrow()[i].borrow_mut().send(Event::Done);
        ui.poll_local(|| {});
        let closed = reply(&ui);
        assert_eq!(
            snippets(&closed),
            vec![false; i + 1],
            "completed reply still offers a partial copy"
        );
        assert_eq!(snippets(&open), expected);
    }
}
