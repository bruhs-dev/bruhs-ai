use super::*;
use alacritty_terminal::event::VoidListener;

fn screen(cols: usize, rows: usize) -> Term<VoidListener> {
    Term::new(Config::default(), &TermSize { cols, rows }, VoidListener)
}

#[test]
fn phone_console_projects_only_visible_cells_with_the_real_session() {
    let id = Uuid::new_v4();
    let mut term = screen(40, 2);
    let mut parser: Processor = Processor::new();
    parser.advance(
        &mut term,
        "\x1b]0;hidden title\x07你好 e\u{301}\x1b[8mconcealed\x1b[0m\r\nnext".as_bytes(),
    );
    let frame = phone_frame(&id.to_string(), &term).unwrap();
    assert_eq!(frame.session, id);
    assert_eq!(frame.text, "你好 e\u{301}\nnext");
    assert!(phone_frame("invalid", &term).is_none());
    assert!(phone_frame(&Uuid::nil().to_string(), &term).is_none());
    assert!(phone_frame(&id.to_string(), &screen(400, 100)).is_none());
}

#[test]
fn phone_console_preserves_the_local_viewport_and_does_not_export_history() {
    let id = Uuid::new_v4();
    let mut term = screen(40, 2);
    let mut parser: Processor = Processor::new();
    parser.advance(&mut term, b"old one\r\nold two\r\nnew one\r\nnew two");
    assert_eq!(
        phone_frame(&id.to_string(), &term).unwrap().text,
        "new one\nnew two"
    );
    term.scroll_display(Scroll::Delta(1));
    let offset = term.grid().display_offset();
    assert!(offset > 0);
    assert_eq!(
        phone_frame(&id.to_string(), &term).unwrap().text,
        "old two\nnew one"
    );
    let text = TerminalInput::Text("draft".into());
    assert_eq!(
        phone_bytes(&id.to_string(), id, &text, *term.mode()).unwrap(),
        b"draft"
    );
    assert_eq!(term.grid().display_offset(), offset);
}

#[test]
fn phone_console_rejects_invalid_keys_and_never_appends_an_enter() {
    let id = Uuid::new_v4();
    let owner = id.to_string();
    let mode = TermMode::empty();
    let send = |input: TerminalInput| phone_bytes(&owner, id, &input, mode);
    assert!(phone_bytes(&owner, Uuid::new_v4(), &TerminalInput::Enter, mode).is_none());
    for text in ["", "a\n", "b\r", "\x1b", &"é".repeat(2049)] {
        assert!(send(TerminalInput::Text(text.into())).is_none());
    }
    let text = TerminalInput::Text("é".repeat(2048));
    assert_eq!(send(text).unwrap().len(), 4096);
    let input = TerminalInput::Text("draft".into());
    assert_eq!(
        phone_bytes(&owner, id, &input, TermMode::BRACKETED_PASTE).unwrap(),
        b"\x1b[200~draft\x1b[201~"
    );
    for (key, byte) in [
        (TerminalInput::Enter, 13),
        (TerminalInput::Tab, 9),
        (TerminalInput::Escape, 27),
        (TerminalInput::Backspace, 127),
        (TerminalInput::Interrupt, 3),
    ] {
        assert_eq!(send(key).unwrap(), [byte]);
    }
    for (key, suffix) in [
        (TerminalInput::Up, b'A'),
        (TerminalInput::Down, b'B'),
        (TerminalInput::Right, b'C'),
        (TerminalInput::Left, b'D'),
    ] {
        assert_eq!(
            phone_bytes(&owner, id, &key, TermMode::APP_CURSOR).unwrap(),
            [27, b'O', suffix]
        );
        assert_eq!(send(key).unwrap(), [27, b'[', suffix]);
    }
}
