use alacritty_terminal::{event::EventListener, term::Term};
use alacritty_terminal::{
    term::{cell::Flags, color::Colors},
    vte::ansi::{Color, CursorShape, NamedColor},
};
use bruhs_terminal::input::{ANSI_BRIGHT, ANSI_DIM, ANSI_NORMAL, CUBE_STEPS, DEFAULT_FOREGROUND};
use peel::{DocumentId, Font, Rgb, TextBuffer, TextSnapshot, TextStyle};

const BG: Rgb = Rgb(20, 18, 16);
const CURSOR: Rgb = Rgb(235, 114, 25);

fn color(color: Color, colors: &Colors, bold: bool) -> Rgb {
    let index = match color {
        Color::Spec(c) => return Rgb(c.r, c.g, c.b),
        Color::Indexed(n) => usize::from(n),
        Color::Named(name) => name as usize,
    };
    if let Some(c) = colors[index] {
        return Rgb(c.r, c.g, c.b);
    }
    match index {
        0..=7 => Rgb::from_hex(if bold {
            ANSI_BRIGHT[index]
        } else {
            ANSI_NORMAL[index]
        }),
        8..=15 => Rgb::from_hex(ANSI_BRIGHT[index - 8]),
        16..=231 => {
            let n = index - 16;
            Rgb(
                CUBE_STEPS[n / 36],
                CUBE_STEPS[(n / 6) % 6],
                CUBE_STEPS[n % 6],
            )
        }
        232..=255 => {
            let v = 8 + 10 * u8::try_from(index - 232).expect("gray index");
            Rgb(v, v, v)
        }
        n if n == NamedColor::Background as usize => BG,
        n if n == NamedColor::Cursor as usize => CURSOR,
        n if (NamedColor::DimBlack as usize..=NamedColor::DimWhite as usize).contains(&n) => {
            Rgb::from_hex(ANSI_DIM[n - NamedColor::DimBlack as usize])
        }
        _ => Rgb::from_hex(DEFAULT_FOREGROUND),
    }
}
fn font(flags: Flags, family: Option<peel::FontFamily>) -> Font {
    if let Some(family) = family {
        return family.face(flags.contains(Flags::BOLD), flags.contains(Flags::ITALIC));
    }
    Font::Embedded(if flags.contains(Flags::BOLD) {
        include_bytes!("../../assets/fonts/MonaspaceNeon-Bold.otf")
    } else if flags.contains(Flags::ITALIC) {
        include_bytes!("../../assets/fonts/MonaspaceNeon-Italic.ttf")
    } else {
        include_bytes!("../../assets/fonts/MonaspaceNeon-Regular.otf")
    })
}

pub(super) fn render<T: EventListener>(
    term: &Term<T>,
    id: &DocumentId,
    family: Option<peel::FontFamily>,
) -> TextSnapshot {
    let mut out = TextBuffer::for_document(id);
    let grid = term.renderable_content();
    let mut run = String::new();
    let mut style = TextStyle {
        font: font(Flags::empty(), family),
        size: 12,
        ..Default::default()
    };
    let mut padding = 0;
    let mut row = None;
    for indexed in grid.display_iter {
        if row != Some(indexed.point.line) {
            if row.is_some() {
                run.push('\n');
            }
            row = Some(indexed.point.line);
            padding = 0;
        }
        let cell = indexed.cell;
        let flags = cell.flags;
        if flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
            continue;
        }
        let cursor = grid.cursor.shape != CursorShape::Hidden && indexed.point == grid.cursor.point;
        let hidden = flags.contains(Flags::HIDDEN) || cell.c.is_control();
        let mut fg = color(cell.fg, grid.colors, flags.contains(Flags::BOLD));
        let mut bg = color(cell.bg, grid.colors, false);
        if flags.contains(Flags::INVERSE) {
            std::mem::swap(&mut fg, &mut bg);
        }
        if cursor {
            fg = BG;
            bg = color(Color::Named(NamedColor::Cursor), grid.colors, false);
        }
        let next = TextStyle {
            font: font(flags, family),
            size: 12,
            foreground: Some(fg),
            background: (bg != BG).then_some(bg),
            underline: flags.intersects(
                Flags::UNDERLINE
                    | Flags::DOUBLE_UNDERLINE
                    | Flags::UNDERCURL
                    | Flags::DOTTED_UNDERLINE
                    | Flags::DASHED_UNDERLINE,
            ),
            strikethrough: flags.contains(Flags::STRIKEOUT),
        };
        let ch = if hidden { ' ' } else { cell.c };
        let combining = if hidden {
            &[][..]
        } else {
            cell.zerowidth().unwrap_or_default()
        };
        if ch == ' ' && bg == BG && !next.underline && !next.strikethrough && combining.is_empty() {
            padding += 1 + usize::from(hidden && flags.contains(Flags::WIDE_CHAR));
            continue;
        }
        if padding > 0 {
            if style.background.is_some() || style.underline || style.strikethrough {
                out.push_styled(&run, style);
                run.clear();
                style = TextStyle {
                    font: font(Flags::empty(), family),
                    size: 12,
                    ..Default::default()
                };
            }
            run.extend(std::iter::repeat_n(' ', padding));
            padding = 0;
        }
        if next != style {
            if !run.is_empty() {
                out.push_styled(&run, style);
                run.clear();
            }
            style = next;
        }
        run.push(ch);
        if hidden && flags.contains(Flags::WIDE_CHAR) {
            run.push(' ');
        }
        run.extend(combining.iter().copied().filter(|ch| !ch.is_control()));
    }
    if !run.is_empty() {
        out.push_styled(&run, style);
    }
    out.snapshot().start_at_top(true)
}
