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

#[test]
fn terminal_theme_honors_light_ansi_and_program_color_overrides() {
    use peel::Rgb;
    let mut term = screen(32, 2);
    let mut parser: Processor = Processor::new();
    let identity = DocumentId::default();
    parser.advance(&mut term, b"X\x1b[31mR\x1b[0m");
    let palette = super::screen::Palette {
        dark: false,
        background: Rgb(250, 240, 220),
        foreground: Rgb(3, 4, 5),
        cursor: Rgb(6, 7, 8),
    };
    let check = |term: &Term<VoidListener>, fg, bg, cursor| {
        assert_eq!(palette.fill(term.colors()), bg);
        let frame = super::screen::render_with(term, &identity, None, palette);
        let at = |index| {
            frame
                .runs()
                .iter()
                .find(|run| run.bytes.contains(&index))
                .unwrap()
                .style
        };
        assert_eq!(at(0).foreground, Some(fg));
        assert_eq!(
            at(1).foreground,
            Some(Rgb::from_hex(bruhs_terminal::input::LIGHT_ANSI_NORMAL[1]))
        );
        assert_eq!(at(2).foreground, Some(bg));
        assert_eq!(at(2).background, Some(cursor));
    };
    check(
        &term,
        palette.foreground,
        palette.background,
        palette.cursor,
    );
    parser.advance(
        &mut term,
        b"\x1b]10;#112233\x07\x1b]11;#224466\x07\x1b]12;#ff7900\x07",
    );
    check(
        &term,
        Rgb::from_hex(0x112233),
        Rgb::from_hex(0x224466),
        Rgb::from_hex(0xff7900),
    );
    parser.advance(&mut term, b"\x1b]110\x07\x1b]111\x07\x1b]112\x07");
    check(
        &term,
        palette.foreground,
        palette.background,
        palette.cursor,
    );
}

#[test]
fn terminal_large_scrollback_only_renders_the_visible_grid() {
    let size = TermSize {
        cols: 100,
        rows: 24,
    };
    let mut term = Term::new(
        Config {
            scrolling_history: 5000,
            ..Default::default()
        },
        &size,
        VoidListener,
    );
    let mut parser: Processor = Processor::new();
    let identity = DocumentId::default();
    for i in 0..15000 {
        parser.advance(&mut term, format!("Row {i} 👒\r\n").as_bytes());
    }
    assert_eq!(term.grid().history_size(), 5000);
    let start = std::time::Instant::now();
    for i in 0..128 {
        term.scroll_display(Scroll::Delta(39));
        let frame = super::screen::render(&term, &identity, None);
        assert_eq!(
            frame.text().lines().count(),
            24,
            "wrong viewport at step {i}"
        );
        assert!(frame.utf16_len() <= 2400);
    }
    eprintln!("128 synthetic scrollback frames in {:?}", start.elapsed());
    term.scroll_display(Scroll::Top);
    let top = super::screen::render(&term, &identity, None);
    assert!(top.text().starts_with("Row 9977 "));
    term.scroll_display(Scroll::Bottom);
    assert!(super::screen::render(&term, &identity, None)
        .text()
        .contains("Row 14999"));
}
