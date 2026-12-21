use super::{
    ansi_color, grid_size_for, keystroke_to_bytes, paste_bytes, rows_from_term, CellStyle,
    PtyBridge, TermSize, ANSI_BRIGHT, ANSI_NORMAL,
};
use alacritty_terminal::term::color::Colors;
use alacritty_terminal::term::{Config as TermConfig, Term, TermMode};
use alacritty_terminal::vte::ansi::{Color as AnsiColor, CursorShape, NamedColor, Processor, Rgb};
use gpui::{px, rgb, size, Hsla, Keystroke, Modifiers};

fn ks(key: &str, modifiers: Modifiers, key_char: Option<&str>) -> Keystroke {
    Keystroke {
        modifiers,
        key: key.to_string(),
        key_char: key_char.map(str::to_string),
    }
}

fn term_with(bytes: &[u8], cols: usize, rows: usize) -> Term<PtyBridge> {
    let bridge = PtyBridge {
        manager: None,
        id: "t".into(),
        title: std::rc::Rc::new(std::cell::RefCell::new(None)),
    };
    let mut term = Term::new(TermConfig::default(), &TermSize { cols, rows }, bridge);
    let mut parser: Processor = Processor::new();
    parser.advance(&mut term, bytes);
    term
}

fn hex(h: u32) -> Hsla {
    rgb(h).into()
}

#[test]
fn grid_size_floors_and_clamps() {
    assert_eq!(
        grid_size_for(size(px(720.0), px(170.0)), px(7.2), px(17.0)),
        TermSize {
            cols: 100,
            rows: 10
        }
    );
    assert_eq!(
        grid_size_for(size(px(0.0), px(0.0)), px(7.2), px(17.0)),
        TermSize { cols: 2, rows: 1 }
    );
}

#[test]
fn plain_keys_and_control_chords() {
    let none = Modifiers::default();
    let control = Modifiers {
        control: true,
        ..Modifiers::default()
    };
    let shift = Modifiers {
        shift: true,
        ..Modifiers::default()
    };
    let alt = Modifiers {
        alt: true,
        ..Modifiers::default()
    };
    let cmd = Modifiers {
        platform: true,
        ..Modifiers::default()
    };
    let mode = TermMode::empty();
    assert_eq!(
        keystroke_to_bytes(&ks("a", none, Some("a")), mode),
        Some(b"a".to_vec())
    );
    assert_eq!(
        keystroke_to_bytes(&ks("a", shift, Some("A")), mode),
        Some(b"A".to_vec())
    );
    assert_eq!(
        keystroke_to_bytes(&ks("enter", none, None), mode),
        Some(b"\r".to_vec())
    );
    assert_eq!(
        keystroke_to_bytes(&ks("backspace", none, None), mode),
        Some(b"\x7f".to_vec())
    );
    assert_eq!(
        keystroke_to_bytes(&ks("tab", shift, None), mode),
        Some(b"\x1b[Z".to_vec())
    );
    assert_eq!(
        keystroke_to_bytes(&ks("c", control, None), mode),
        Some(vec![0x03])
    );
    assert_eq!(
        keystroke_to_bytes(&ks("[", control, None), mode),
        Some(vec![0x1b])
    );
    assert_eq!(
        keystroke_to_bytes(&ks("b", alt, Some("∫")), mode),
        Some(b"\x1bb".to_vec())
    );
    assert_eq!(keystroke_to_bytes(&ks("k", cmd, None), mode), None);
    assert_eq!(
        keystroke_to_bytes(&ks("é", none, Some("é")), mode),
        Some("é".as_bytes().to_vec())
    );
}

#[test]
fn arrows_follow_application_cursor_mode() {
    let none = Modifiers::default();
    let shift = Modifiers {
        shift: true,
        ..Modifiers::default()
    };
    assert_eq!(
        keystroke_to_bytes(&ks("up", none, None), TermMode::empty()),
        Some(b"\x1b[A".to_vec())
    );
    assert_eq!(
        keystroke_to_bytes(&ks("up", none, None), TermMode::APP_CURSOR),
        Some(b"\x1bOA".to_vec())
    );
    assert_eq!(
        keystroke_to_bytes(&ks("left", shift, None), TermMode::APP_CURSOR),
        Some(b"\x1b[1;2D".to_vec())
    );
    assert_eq!(
        keystroke_to_bytes(&ks("pageup", none, None), TermMode::empty()),
        Some(b"\x1b[5~".to_vec())
    );
    assert_eq!(
        keystroke_to_bytes(&ks("delete", shift, None), TermMode::empty()),
        Some(b"\x1b[3;2~".to_vec())
    );
    assert_eq!(
        keystroke_to_bytes(&ks("f5", none, None), TermMode::empty()),
        Some(b"\x1b[15~".to_vec())
    );
}

#[test]
fn paste_normalizes_newlines_and_brackets_on_request() {
    assert_eq!(
        paste_bytes("a\r\nb\nc", TermMode::empty()),
        b"a\rb\rc".to_vec()
    );
    assert_eq!(
        paste_bytes("ls\n", TermMode::BRACKETED_PASTE),
        b"\x1b[200~ls\r\x1b[201~".to_vec()
    );
}

#[test]
fn colors_map_to_bruhs_tones() {
    let colors = Colors::default();
    let palette = super::TerminalColors::resolve(&crate::theme::Theme::default(), &colors);
    assert_eq!(
        ansi_color(AnsiColor::Named(NamedColor::Red), &colors, false, &palette),
        hex(ANSI_NORMAL[1])
    );
    assert_eq!(
        ansi_color(AnsiColor::Named(NamedColor::Red), &colors, true, &palette),
        hex(ANSI_BRIGHT[1])
    );
    assert_eq!(
        ansi_color(AnsiColor::Indexed(9), &colors, false, &palette),
        hex(ANSI_BRIGHT[1])
    );
    assert_eq!(
        ansi_color(AnsiColor::Indexed(196), &colors, false, &palette),
        hex(0xff0000)
    );
    assert_eq!(
        ansi_color(AnsiColor::Indexed(232), &colors, false, &palette),
        hex(0x080808)
    );
    assert_eq!(
        ansi_color(
            AnsiColor::Spec(Rgb { r: 1, g: 2, b: 3 }),
            &colors,
            false,
            &palette
        ),
        hex(0x010203)
    );
}

#[gpui::test]
fn imported_terminal_roles_selection_and_program_overrides(cx: &mut gpui::TestAppContext) {
    use super::TerminalColors;
    use alacritty_terminal::{
        index::{Column, Line, Point, Side},
        selection::{Selection, SelectionType},
    };
    use bruhs_models::theme::Role;
    use bruhs_ui::{ActiveTheme, Theme, ThemeMode};
    let roles = [
        (Role::TerminalText, [0xdf, 0xec, 0xfa, 255]),
        (Role::Terminal, [0x11, 0x21, 0x32, 255]),
        (Role::TerminalCursor, [0xff, 0x79, 0x00, 255]),
        (Role::TerminalSelection, [0x24, 0xba, 0xca, 136]),
        (Role::TerminalScrollbar, [0xee, 0x99, 0xee, 255]),
        (Role::TerminalScrollbarHover, [0x87, 0xe3, 0x98, 255]),
    ]
    .into_iter()
    .map(|(role, value)| (role.id().to_owned(), value))
    .collect();
    cx.update(|cx| {
        let mode = ThemeMode::Dark;
        Theme::use_color_roles(
            *crate::theme::ThemeFamily::Bruhs.palette(mode),
            Some(std::sync::Arc::new(roles)),
            mode,
            None,
            cx,
        );
        let mut term = term_with(b"A\x1b[48;2;32;64;96mB\x1b[0mC", 10, 2);
        let mut selection = Selection::new(
            SelectionType::Simple,
            Point::new(Line(0), Column(0)),
            Side::Left,
        );
        selection.update(Point::new(Line(0), Column(1)), Side::Right);
        term.selection = Some(selection);
        let colors = TerminalColors::resolve(cx.theme(), term.colors());
        assert_eq!(colors.background, hex(0x112132));
        assert_eq!(colors.cursor, hex(0xff7900));
        assert_eq!(colors.scrollbar, hex(0xee99ee));
        assert_eq!(colors.scrollbar_hover, hex(0x87e398));
        let (rows, _) = rows_from_term(&term, &colors);
        let runs = &rows[0].runs;
        assert_eq!(runs[0].1.fg, hex(0xdfecfa));
        let selection = gpui::rgba(0x24baca88).into();
        assert_eq!(runs[0].1.bg, Some(hex(0x112132).blend(selection)));
        assert_eq!(runs[1].1.bg, Some(hex(0x204060).blend(selection)));
        assert_eq!(runs[2].1.bg, None);
        let mut parser: Processor = Processor::new();
        parser.advance(
            &mut term,
            b"\x1b]10;#abcdef\x07\x1b]11;#fedcba\x07\x1b]12;#112233\x07",
        );
        let colors = TerminalColors::resolve(cx.theme(), term.colors());
        assert_eq!(
            (colors.foreground, colors.background, colors.cursor),
            (hex(0xabcdef), hex(0xfedcba), hex(0x112233))
        );
        parser.advance(&mut term, b"\x1b]110\x07\x1b]111\x07\x1b]112\x07");
        assert_eq!(
            TerminalColors::resolve(cx.theme(), term.colors()).cursor,
            hex(0xff7900)
        );
        Theme::change(ThemeMode::Light, None, cx);
        let colors = TerminalColors::resolve(cx.theme(), term.colors());
        assert_eq!(colors.cursor, crate::theme::persimmon_400());
        assert_eq!(
            ansi_color(AnsiColor::Indexed(1), term.colors(), false, &colors),
            hex(bruhs_terminal::input::LIGHT_ANSI_NORMAL[1])
        );
        Theme::change(ThemeMode::Dark, None, cx);
    });
}

#[test]
fn terminal_view_matches_peel_on_split_output_resize_and_scrollback() {
    use alacritty_terminal::grid::Scroll;
    let mut term = term_with(b"", 24, 4);
    let mut parser: Processor = Processor::new();
    let identity = peel::DocumentId::default();
    let compare = |term: &Term<PtyBridge>| {
        let (rows, cursor) = rows_from_term(
            term,
            &super::TerminalColors::resolve(&crate::theme::Theme::default(), term.colors()),
        );
        let screen = super::peel_screen::render(term, &identity, None);
        let text = screen.text();
        let lines: Vec<_> = text.split('\n').collect();
        assert_eq!(lines.len(), rows.len());
        for (line, row) in lines.iter().zip(&rows) {
            assert_eq!(line.trim_end_matches(' '), row.text.trim_end_matches(' '));
        }
        if let Some(cursor) = cursor {
            let line = lines[cursor.row];
            let start = lines[..cursor.row]
                .iter()
                .map(|s| s.len() + 1)
                .sum::<usize>();
            let pos = start + line.char_indices().nth(cursor.col).unwrap().0;
            assert!(
                screen
                    .runs()
                    .iter()
                    .any(|r| r.bytes.contains(&pos) && r.style.background.is_some()),
                "missing cursor at {pos} in {text:?}"
            );
        }
        if let Some(pos) = text.find("red") {
            let runs = screen.runs();
            let run = runs.iter().find(|r| r.bytes.contains(&pos)).unwrap();
            assert_eq!(
                run.style.foreground,
                Some(peel::Rgb::from_hex(ANSI_NORMAL[1]))
            );
            assert!(rows.iter().any(|row| row
                .runs
                .iter()
                .any(|(_, style)| style.fg == hex(ANSI_NORMAL[1]))));
        }
    };
    for bytes in [
        b"head\r\n\x1b[3".as_slice(),
        b"1mred\x1b[0m\r\n",
        "wide 🍊\r\n".as_bytes(),
        b"progress 0%\rprogress 100%\r\n",
        b"more\r\nlast",
        b"\x1b[?1049h\x1b[Halt",
        b"\x1b[?1049l",
    ] {
        parser.advance(&mut term, bytes);
        compare(&term);
    }
    term.resize(TermSize { cols: 18, rows: 3 });
    compare(&term);
    term.scroll_display(Scroll::Top);
    compare(&term);
    term.scroll_display(Scroll::Bottom);
    parser.advance(&mut term, b"\x1b[?25l");
    compare(&term);
}

#[test]
fn rows_merge_runs_and_track_the_cursor() {
    let term = term_with(b"hi \x1b[31mred\x1b[0m!\r\nnext", 20, 3);
    let (rows, cursor) = rows_from_term(
        &term,
        &super::TerminalColors::resolve(&crate::theme::Theme::default(), term.colors()),
    );
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].text, "hi red!");
    let styles: Vec<(usize, bool)> = rows[0]
        .runs
        .iter()
        .map(|(len, s)| (*len, s.fg == hex(ANSI_NORMAL[1])))
        .collect();
    assert_eq!(styles, vec![(3, false), (3, true), (1, false)]);
    assert_eq!(rows[1].text, "next");
    assert!(rows[2].text.is_empty() && rows[2].runs.is_empty());
    let cursor = cursor.expect("cursor visible");
    assert_eq!((cursor.row, cursor.col), (1, 4));
    assert_eq!(cursor.shape, CursorShape::Block);
}

#[test]
fn osc_titles_reach_the_bridge_and_reset() {
    let title = std::rc::Rc::new(std::cell::RefCell::new(None));
    let bridge = PtyBridge {
        manager: None,
        id: "t".into(),
        title: std::rc::Rc::clone(&title),
    };
    let mut term = Term::new(
        TermConfig::default(),
        &TermSize { cols: 20, rows: 2 },
        bridge,
    );
    let mut parser: Processor = Processor::new();
    parser.advance(&mut term, b"\x1b]0;my shell\x07");
    assert_eq!(title.borrow().as_deref(), Some("my shell"));
    parser.advance(&mut term, b"\x1b]2;\x07");
    assert!(title.borrow().as_deref().is_none_or(str::is_empty));
}

#[test]
fn inverse_and_hidden_cells_swap_or_erase() {
    let term = term_with(b"\x1b[7mX\x1b[0m\x1b[8mY", 10, 1);
    let (rows, _) = rows_from_term(
        &term,
        &super::TerminalColors::resolve(&crate::theme::Theme::default(), term.colors()),
    );
    let (_, inverse) = &rows[0].runs[0];
    let plain = CellStyle {
        fg: hex(0xd9cdb9),
        bg: None,
        bold: false,
        italic: false,
        underline: false,
        strike: false,
    };
    assert_eq!(inverse.bg, Some(plain.fg));
    let (_, hidden) = &rows[0].runs[1];
    assert_eq!(hidden.fg, crate::theme::longan_950());
}
