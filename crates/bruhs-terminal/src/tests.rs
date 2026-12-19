use super::*;
use alacritty_terminal::{event::VoidListener, vte::ansi::Processor};
struct Size;
impl Dimensions for Size {
    fn columns(&self) -> usize {
        40
    }
    fn screen_lines(&self) -> usize {
        2
    }
    fn total_lines(&self) -> usize {
        2
    }
}
#[test]
fn remote_sync_viewport_hides_concealed_cells_and_control_payloads() {
    let mut term = Term::new(Default::default(), &Size, VoidListener);
    let mut parser: Processor = Processor::new();
    parser.advance(
        &mut term,
        "\x1b]0;private\x07你好 e\u{301}\x1b[8msecret\x1b[0m\r\nnext".as_bytes(),
    );
    assert_eq!(visible_text(&term, 256).unwrap(), "你好 e\u{301}\nnext");
    assert_eq!(visible_text(&term, 20), None);
    parser.advance(&mut term, b"\x1b[?1049h\x1b[Hother");
    assert_eq!(visible_text(&term, 256).unwrap(), "other\n");
    parser.advance(&mut term, b"\x1b[?1049l");
    assert_eq!(visible_text(&term, 256).unwrap(), "你好 e\u{301}\nnext");
}
