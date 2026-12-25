use super::*;

#[test]
fn panel_turn_diff_card_draws_its_arrow_and_button_and_ends_counts_at_the_edge() {
    let (mut ui, log) = window();
    send(&mut ui, "First");
    let path = "/repo/src/fruit.rs";
    deliver(
        &mut ui,
        &log,
        [edit("a", path, "old", "new"), output("a", false)],
    );
    deliver(&mut ui, &log, [Event::Done]);
    let mark = |ui: &Session<Sidebar>, label: &str| {
        let Control::Document { text, actions, .. } = &ui.node("reply").unwrap().control else {
            panic!()
        };
        let body = text.text();
        let at = body.rfind(label).expect("card text");
        let run = text
            .runs()
            .into_iter()
            .find(|run| run.bytes.contains(&at))
            .expect("card run");
        let start = body[..at].encode_utf16().count();
        assert!(
            actions.iter().any(|a| a.utf16.start == start),
            "{label} has no action over its mark"
        );
        run.paragraph.and_then(|row| row.mark).expect("a mark")
    };
    let body = |ui: &Session<Sidebar>| {
        let Control::Document { text, .. } = &ui.node("reply").unwrap().control else {
            panic!()
        };
        text.text()
    };
    let card = "1 changed file +1 −1\tOpen diff\nM\tsrc/fruit.rs\t+1 −1";
    assert!(body(&ui).contains(card), "{:?}", body(&ui));
    let open = mark(&ui, "1 changed file");
    assert!(open.frame.is_none());
    let button = mark(&ui, "Open diff").frame.expect("a bordered button");
    assert_eq!((button.height, button.radius), (28, 8));
    let toggle = file_action(&ui, "1 changed file").unwrap();
    assert!(ui.input("reply", Input::Open(toggle)));
    let closed = mark(&ui, "1 changed file");
    assert!(closed.svg != open.svg, "the arrow does not turn");
    assert!(!body(&ui).contains(['⌄', '›']), "an arrow is in the text");
}

#[test]
fn panel_turn_diff_card_heading_keeps_the_desktop_gaps_and_faces() {
    let (mut ui, log) = window();
    send(&mut ui, "First");
    let calls = (0..4).flat_map(|at| {
        let id = format!("{at}");
        let path = format!("/repo/src/file-{at}.rs");
        [edit(&id, &path, "old", "new"), output(&id, false)]
    });
    deliver(&mut ui, &log, calls);
    deliver(&mut ui, &log, [Event::Done]);
    let Control::Document { text, .. } = &ui.node("reply").unwrap().control else {
        panic!()
    };
    let body = text.text();
    let style = |at: usize| {
        text.runs()
            .into_iter()
            .find(|run| run.bytes.contains(&at))
            .expect("card run")
            .style
    };
    let title = body.find("4 changed files +4 −4").expect("heading");
    let small = crate::appearance::small_label();
    let app = crate::appearance::theme().body.font;
    for (space, before) in [(15, "+4"), (18, "−4")] {
        let at = title + space;
        assert_eq!(&body[at..=at], " ");
        assert!(body[at + 1..].starts_with(before));
        // Argon advances 0.62 of its size, so 10 points leave the desktop's 6-point gap.
        assert!(
            style(at).font == app && style(at).size == 10,
            "the gap before {before} is a full letter wide"
        );
        assert!(style(at + 1).font == small.font && style(at + 1).size == small.size);
    }
    let more = body.find("Show 2 more").expect("more files");
    assert!(
        style(more).font == app,
        "the desktop draws this button in the app font, not the reply's"
    );
}
