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
