mod copy;
mod images;

use crate::{Font, Rgb, TextSnapshot, TextStyle, Theme};
use gtk::{gdk, pango, prelude::*};
use std::{
    cell::RefCell,
    ffi::{c_int, c_void, CStr, CString},
    fs::File,
    io::{self, Write},
    os::fd::{AsRawFd, FromRawFd},
    ptr,
};

#[link(name = "fontconfig")]
unsafe extern "C" {
    fn FcConfigAppFontAddFile(config: *mut c_void, file: *const u8) -> c_int;
    fn FcFreeTypeQuery(
        file: *const u8,
        id: u32,
        blanks: *mut c_void,
        count: *mut c_int,
    ) -> *mut c_void;
    fn FcPatternGetString(
        pattern: *mut c_void,
        object: *const libc::c_char,
        index: c_int,
        value: *mut *mut u8,
    ) -> c_int;
    fn FcPatternGetInteger(
        pattern: *mut c_void,
        object: *const libc::c_char,
        index: c_int,
        value: *mut c_int,
    ) -> c_int;
    fn FcPatternDestroy(pattern: *mut c_void);
}

#[derive(Clone)]
struct Face {
    family: String,
    weight: i32,
    italic: bool,
}

fn register(data: &[u8]) -> Option<(File, Face)> {
    // SAFETY: A constant nul-terminated name is valid for the duration of the call.
    let fd = unsafe { libc::memfd_create(c"peel-font".as_ptr(), libc::MFD_CLOEXEC) };
    if fd < 0 {
        return None;
    }
    // SAFETY: memfd_create returned an owned descriptor, adopted exactly once.
    let mut file = unsafe { File::from_raw_fd(fd) };
    file.write_all(data).ok()?;
    let path = CString::new(format!("/proc/self/fd/{}", file.as_raw_fd())).ok()?;
    let name = path.as_ptr().cast();
    let mut count = 0;
    let mut family = ptr::null_mut();
    let mut weight = 80;
    let mut slant = 0;
    // SAFETY: Fontconfig reads an existing file using a live C string. The
    // queried pattern owns the returned name until we copy it and destroy it.
    // A null config selects the current process config, and blanks is optional.
    let family = unsafe {
        let pattern = FcFreeTypeQuery(name, 0, ptr::null_mut(), &mut count);
        if pattern.is_null() {
            return None;
        }
        let matched = FcPatternGetString(pattern, c"family".as_ptr(), 0, &mut family) == 0;
        FcPatternGetInteger(pattern, c"weight".as_ptr(), 0, &mut weight);
        FcPatternGetInteger(pattern, c"slant".as_ptr(), 0, &mut slant);
        let family = (matched && !family.is_null())
            .then(|| CStr::from_ptr(family.cast()).to_string_lossy().into_owned());
        FcPatternDestroy(pattern);
        if FcConfigAppFontAddFile(ptr::null_mut(), name) == 0 {
            return None;
        }
        family?
    };
    let weight = match weight {
        200.. => 700,
        180.. => 600,
        100.. => 500,
        _ => 400,
    };
    Some((
        file,
        Face {
            family,
            weight,
            italic: slant != 0,
        },
    ))
}

thread_local! {
    static FONTS: RefCell<Vec<(&'static [u8],File,Face)>> = const {RefCell::new(Vec::new())};
}
fn face(font: Font) -> Face {
    if let Font::Embedded(bytes) = font {
        let found = FONTS.with_borrow_mut(|fonts| {
            if let Some((_, _, face)) = fonts.iter().find(|(key, ..)| std::ptr::eq(*key, bytes)) {
                return Some(face.clone());
            }
            let (file, face) = register(bytes)?;
            fonts.push((bytes, file, face.clone()));
            Some(face)
        });
        if let Some(face) = found {
            return face;
        }
    }
    Face {
        family: if font == Font::Monospace {
            "monospace"
        } else {
            "sans-serif"
        }
        .into(),
        weight: if font == Font::Bold { 700 } else { 400 },
        italic: false,
    }
}

pub fn components(Rgb(r, g, b): Rgb) -> (f64, f64, f64) {
    (
        f64::from(r) / 255.,
        f64::from(g) / 255.,
        f64::from(b) / 255.,
    )
}
fn hex(Rgb(r, g, b): Rgb) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}
fn css(style: TextStyle) -> String {
    let face = face(style.font);
    let family = face.family.replace('\\', "\\\\").replace('"', "\\\"");
    let mut css = format!(
        "font-family: \"{family}\"; font-size: {}px; font-weight: {};",
        style.size, face.weight
    );
    if let Some(ink) = style.foreground {
        css.push_str(&format!("color: {};", hex(ink)));
    }
    css
}

pub fn appearance(window: &gtk::Window, t: Theme) -> io::Result<()> {
    let provider = gtk::CssProvider::new();
    let rules = format!(
        ".peel-window {{ background-color: {window}; }}
         .peel, .peel text {{ {body} }}
         .peel-heading {{ {heading} }}
         #peel-row-preview {{ background-color: {surface}; border-radius: 6px;
            border: 1px solid {focus}; padding: 0 10px; }}
         entry.peel, textview.peel text, textview.peel border.left, treeview.peel {{
            background-color: {surface};
         }}
         button.peel {{
            min-width: 0; min-height: 0; padding: 0 2px;
            background-image: none; background-color: {surface};
            border: 1px solid transparent; box-shadow: none; text-shadow: none;
         }}
         button.peel label {{ color: inherit; text-shadow: none; }}
         button.peel.peel-hit {{ background-color: transparent; padding: 0; }}
         button.peel:focus {{ border-color: {focus}; }}
         button.peel:active {{ border-color: {focus}; }}
         button.peel:disabled {{ opacity: 0.55; }}
         treeview.peel:selected, button.peel:hover, button.peel:active {{
            background-color: {selection};
         }}",
        window = hex(t.window),
        surface = hex(t.surface),
        selection = hex(t.selection),
        focus = hex(t
            .secondary
            .foreground
            .or(t.body.foreground)
            .unwrap_or(t.selection)),
        body = css(t.body),
        heading = css(t.heading),
    );
    provider
        .load_from_data(rules.as_bytes())
        .map_err(|e| io::Error::other(e.to_string()))?;
    window.style_context().add_class("peel-window");
    let screen =
        gdk::Screen::default().ok_or_else(|| io::Error::other("GTK screen unavailable"))?;
    gtk::StyleContext::add_provider_for_screen(
        &screen,
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    Ok(())
}

#[derive(Default)]
pub struct Document {
    links: std::rc::Rc<RefCell<Vec<Link>>>,
    reveals: copy::Reveals,
    images: images::Images,
    shown: Option<TextSnapshot>,
    search: crate::search::Selection,
    gutter: Option<gtk::glib::SignalHandlerId>,
    tags: Vec<(TextStyle, gtk::TextTag)>,
    divider: Option<gtk::TextTag>,
}

struct Link {
    id: u64,
    units: std::ops::Range<usize>,
    chars: std::ops::Range<i32>,
}

pub(super) fn text_hit(view: &gtk::TextView, (x, y): (f64, f64)) -> Option<gtk::TextIter> {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "GTK hit testing uses integer widget coordinates"
    )]
    let (x, y) = view.window_to_buffer_coords(
        gtk::TextWindowType::Text,
        x.floor() as i32,
        y.floor() as i32,
    );
    let (iter, _) = view.iter_at_position(x, y)?;
    let rect = view.iter_location(&iter);
    if !(rect.x()..rect.x() + rect.width()).contains(&x)
        || !(rect.y()..rect.y() + rect.height()).contains(&y)
    {
        return None;
    }
    Some(iter)
}

impl Document {
    /// Leave `reveals`' shown text out of the view's copies.
    pub fn set_reveals(&self, reveals: &std::rc::Rc<[crate::HoverReveal]>) {
        if !std::rc::Rc::ptr_eq(&self.reveals.borrow(), reveals) {
            self.reveals.replace(reveals.clone());
        }
    }

    pub fn connect(&self, view: &gtk::TextView, key: crate::Key) {
        use std::{cell::Cell, rc::Rc};
        copy::connect(view, self.reveals.clone());
        self.images.connect(view);
        let links = self.links.clone();
        let hit = move |view: &gtk::TextView, (x, y): (f64, f64)| {
            let links = links.borrow();
            if links.is_empty() {
                return None;
            }
            let iter = text_hit(view, (x, y))?;
            links
                .iter()
                .find(|link| link.chars.contains(&iter.offset()))
                .map(|link| link.id)
        };
        let down = Rc::new(Cell::new(None));
        let press = down.clone();
        let start = hit.clone();
        view.connect_button_press_event(move |v, e| {
            press.set(
                if e.button() == 1 && e.event_type() == gdk::EventType::ButtonPress {
                    start(v, e.position())
                } else {
                    None
                },
            );
            gtk::glib::Propagation::Proceed
        });
        let release = hit.clone();
        view.connect_button_release_event(move |v, e| {
            if let Some(id) = down.take() {
                if e.button() == 1
                    && release(v, e.position()) == Some(id)
                    && v.buffer().is_some_and(|b| !b.has_selection())
                {
                    super::send(super::Event::Input(key, crate::Input::Open(id)));
                }
            }
            gtk::glib::Propagation::Proceed
        });
        let hover = Cell::new(false);
        view.connect_motion_notify_event(move |v, e| {
            let over = hit(v, e.position()).is_some();
            if hover.replace(over) != over {
                if let Some(window) = TextViewExt::window(v, gtk::TextWindowType::Text) {
                    window.set_cursor(
                        gdk::Cursor::from_name(&v.display(), if over { "pointer" } else { "text" })
                            .as_ref(),
                    );
                }
            }
            gtk::glib::Propagation::Proceed
        });
    }

    fn sync_links<A>(&self, next: &TextSnapshot, actions: &[crate::TextAction<A>]) {
        let mut links = self.links.borrow_mut();
        if self
            .shown
            .as_ref()
            .is_some_and(|old| next.appended_since(old).is_some())
            && links.len() == actions.len()
            && links
                .iter()
                .zip(actions)
                .all(|(l, a)| l.id == a.id() && l.units == a.utf16)
        {
            return;
        }
        links.clear();
        if actions.is_empty() {
            return;
        }
        let text = next.slice(0);
        let (mut bytes, mut units, mut chars) = (0, 0, 0);
        let mut scalar = |pos: usize| {
            if pos < units {
                (bytes, units, chars) = (0, 0, 0);
            }
            let n = crate::edit::from_utf16(&text[bytes..], pos - units);
            chars +=
                i32::try_from(text[bytes..bytes + n].chars().count()).expect("GTK document length");
            bytes += n;
            units = pos;
            chars
        };
        for a in actions {
            if !a.utf16.is_empty() && a.utf16.end <= next.utf16_len() {
                links.push(Link {
                    id: a.id(),
                    units: a.utf16.clone(),
                    chars: scalar(a.utf16.start)..scalar(a.utf16.end),
                });
            }
        }
    }

    fn tag(&mut self, buffer: &gtk::TextBuffer, style: TextStyle) -> gtk::TextTag {
        if let Some((_, tag)) = self.tags.iter().find(|(s, _)| *s == style) {
            return tag.clone();
        }
        let face = face(style.font);
        let tag = gtk::TextTag::new(None);
        tag.set_family(Some(&face.family));
        tag.set_weight(face.weight);
        tag.set_size_points(f64::from(style.size) * 0.75);
        if face.italic {
            tag.set_style(pango::Style::Italic);
        }
        if let Some(ink) = style.foreground {
            tag.set_foreground(Some(&hex(ink)));
        }
        if let Some(bg) = style.background {
            tag.set_background(Some(&hex(bg)));
        }
        if style.underline {
            tag.set_underline(pango::Underline::Single);
        }
        tag.set_strikethrough(style.strikethrough);
        buffer.tag_table().expect("document tag table").add(&tag);
        self.tags.push((style, tag.clone()));
        tag
    }

    pub fn sync<A>(
        &mut self,
        view: &gtk::TextView,
        next: &TextSnapshot,
        actions: &[crate::TextAction<A>],
        style: Option<&crate::ControlStyle>,
    ) {
        let replaced = self
            .shown
            .as_ref()
            .is_none_or(|old| next.appended_since(old) != Some(next.byte_len()));
        self.sync_links(next, actions);
        self.update_text(view, next);
        let target = self.search.update(next, style, replaced, || {
            let buffer = view.buffer().expect("document");
            let (a, b) = buffer.selection_bounds().unwrap_or_else(|| {
                let cursor = buffer.iter_at_offset(buffer.cursor_position());
                (cursor, cursor)
            });
            usize::try_from(a.offset()).expect("start")..usize::try_from(b.offset()).expect("end")
        });
        if let Some(target) = target {
            let buffer = view.buffer().expect("document");
            let iter = |n| buffer.iter_at_offset(i32::try_from(n).expect("GTK scalar"));
            buffer.select_range(&iter(target.start), &iter(target.end));
            view.scroll_to_mark(&buffer.get_insert().expect("cursor"), 0.1, true, 0.5, 0.5);
        }
    }

    fn update_text(&mut self, view: &gtk::TextView, next: &TextSnapshot) {
        let delta = self.shown.as_ref().and_then(|old| next.appended_since(old));
        let start = delta.unwrap_or_default();
        let text = next.slice(start);
        if delta.is_some() && text.is_empty() {
            return;
        }
        if let Some(signal) = self.gutter.take() {
            view.disconnect(signal);
            if next.line_numbers().is_none() {
                view.set_border_window_size(gtk::TextWindowType::Left, 0);
            }
        }
        if let Some(index) = next.line_numbers() {
            self.gutter = Some(attach_numbers(view, index.clone()));
        }
        let buffer = view.buffer().expect("document buffer");
        let same = self.shown.as_ref().filter(|old| next.same_document(old));
        let replacement = same.is_none();
        let follow = replacement
            || (!buffer.has_selection()
                && view
                    .vadjustment()
                    .is_none_or(|a| a.value() + a.page_size() >= a.upper() - 1.));
        let directed = |left: &gtk::TextIter, a, b| {
            if buffer.cursor_position() == left.offset() {
                (a, b)
            } else {
                (b, a)
            }
        };
        let mut selection = delta.and_then(|_| {
            let (left, right) = buffer.selection_bounds()?;
            right
                .is_end()
                .then(|| directed(&left, left.offset(), right.offset()))
        });
        let mut top = None;
        if let Some(old) = same.filter(|_| delta.is_none() && !follow) {
            let units = |at: &gtk::TextIter| {
                old.slice(0)
                    .chars()
                    .take(usize::try_from(at.offset()).expect("text offset"))
                    .map(char::len_utf16)
                    .sum::<usize>()
            };
            let scalar = |at| {
                let bytes = crate::edit::from_utf16(&text, at);
                i32::try_from(text[..bytes].chars().count()).expect("GTK document length")
            };
            selection = buffer.selection_bounds().and_then(|(left, right)| {
                let range = next.remap_utf16(old, units(&left)..units(&right))?;
                Some(directed(&left, scalar(range.start), scalar(range.end)))
            });
            let visible = view.visible_rect();
            top = view
                .iter_at_location(visible.x(), visible.y())
                .and_then(|first| {
                    let at = units(&first);
                    next.remap_utf16(old, at..at)
                        .map(|range| scalar(range.start))
                });
        }
        if delta.is_none() {
            self.images.reset(replacement);
            buffer.set_text("");
        }
        let mut chars = buffer.char_count();
        buffer.insert(&mut buffer.end_iter(), &text);
        let mut previous = 0;
        for run in next.suffix_runs(start).iter() {
            let first = run.bytes.start - start;
            let last = run.bytes.end - start;
            let count = |s: &str| i32::try_from(s.chars().count()).expect("GTK text length");
            chars += count(&text[previous..first]);
            let begin = buffer.iter_at_offset(chars);
            chars += count(&text[first..last]);
            let tag = self.tag(&buffer, run.style);
            let end = buffer.iter_at_offset(chars);
            buffer.apply_tag(&tag, &begin, &end);
            if let Some(paragraph) = run.paragraph {
                self.images
                    .append(&buffer, paragraph, &text[first..last], end);
            }
            previous = last;
        }
        if let Some(index) = next.line_numbers().filter(|n| !n.dividers.is_empty()) {
            let tag = self.divider.get_or_insert_with(|| {
                let tag = gtk::TextTag::new(None);
                tag.set_justification(gtk::Justification::Center);
                buffer.tag_table().expect("document tag table").add(&tag);
                tag
            });
            for &i in &index.dividers {
                let begin = buffer.iter_at_line(i32::try_from(i).expect("line index"));
                let mut end = begin;
                end.forward_line();
                buffer.apply_tag(tag, &begin, &end);
            }
        }
        if let Some((cursor, bound)) = selection {
            buffer.select_range(
                &buffer.iter_at_offset(cursor),
                &buffer.iter_at_offset(bound),
            );
        }
        if let Some(at) = top {
            view.scroll_to_iter(&mut buffer.iter_at_offset(at), 0., true, 0., 0.);
        } else if replacement && next.starts_at_top() {
            view.scroll_to_iter(&mut buffer.start_iter(), 0., true, 0., 0.);
        } else if follow {
            view.scroll_to_iter(&mut buffer.end_iter(), 0., false, 0., 1.);
        }
        self.shown = Some(next.clone());
    }
}

fn attach_numbers(
    view: &gtk::TextView,
    index: std::rc::Rc<crate::LineNumbers>,
) -> gtk::glib::SignalHandlerId {
    use gtk::{cairo, TextWindowType::Left};
    let width = i32::from(index.column_width);
    view.set_border_window_size(Left, 2 * width);
    let family = face(index.style.font).family;
    view.connect_local("draw", true, move |args| {
        let view = args[0].get::<gtk::TextView>().expect("document");
        let cr = args[1].get::<cairo::Context>().expect("draw context");
        let Some(window) = gtk::prelude::TextViewExt::window(&view, Left) else {
            return Some(false.to_value());
        };
        if !gtk::cairo_should_draw_window(&cr, &window) {
            return Some(false.to_value());
        }
        let buffer = view.buffer().expect("document buffer");
        let visible = view.visible_rect();
        let (first, _) = view.line_at_y(visible.y());
        if cr.save().is_err() {
            return Some(false.to_value());
        }
        gtk::cairo_transform_to_window(&cr, &view, &window);
        cr.rectangle(0., 0., f64::from(width * 2), f64::from(window.height()));
        cr.clip();
        let Rgb(r, g, b) = index.style.foreground.unwrap_or(Rgb(128, 128, 128));
        cr.set_source_rgb(
            f64::from(r) / 255.,
            f64::from(g) / 255.,
            f64::from(b) / 255.,
        );
        cr.select_font_face(&family, cairo::FontSlant::Normal, cairo::FontWeight::Normal);
        cr.set_font_size(f64::from(index.style.size));
        let ascent = cr
            .font_extents()
            .map_or(f64::from(index.style.size), |m| m.ascent());
        for i in first.line()..buffer.line_count() {
            let Some(line) = index.lines.get(usize::try_from(i).expect("line")) else {
                break;
            };
            let rect = view.iter_location(&buffer.iter_at_line(i));
            let (_, y) = view.buffer_to_window_coords(Left, 0, rect.y());
            if y >= window.height() {
                break;
            }
            let mut right = -4;
            for value in line.columns {
                right += width;
                let Some(n) = value else { continue };
                let label = n.to_string();
                if let Ok(extents) = cr.text_extents(&label) {
                    cr.move_to(
                        f64::from(right) - extents.x_advance(),
                        f64::from(y) + ascent,
                    );
                    let _ = cr.show_text(&label);
                }
            }
        }
        let _ = cr.restore();
        Some(false.to_value())
    })
}
