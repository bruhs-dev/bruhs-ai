use super::*;

fn check_columns(doc: &gtk::TextView, content: &str) {
    use gtk::{cairo, TextWindowType};
    let mut surface = cairo::ImageSurface::create(
        cairo::Format::ARgb32,
        doc.allocated_width(),
        doc.allocated_height(),
    )
    .expect("capture");
    doc.draw(&cairo::Context::new(&surface).expect("context"));
    let buffer = doc.buffer().expect("document");
    let stride = usize::try_from(surface.stride()).expect("positive stride");
    let pixels = surface.data().expect("pixels");
    for (i, row) in content.lines().enumerate() {
        if row == "12 unmodified lines" {
            let at = buffer.iter_at_line(i32::try_from(i).expect("divider"));
            let x = doc.iter_location(&at).x();
            assert!(x > 60, "GTK divider starts at {x}");
        }
        if !row.starts_with("-old")
            && !row.starts_with("+historical")
            && !row.starts_with("-fn original")
            && !row.starts_with("+fn changed")
        {
            continue;
        }
        let rect = doc.iter_location(&buffer.iter_at_line(i32::try_from(i).expect("fixture line")));
        let (_, top) = doc.buffer_to_window_coords(TextWindowType::Widget, 0, rect.y());
        let ink = |x: usize| {
            (top..top + rect.height()).any(|y| {
                let start = usize::try_from(y).expect("visible row") * stride + 4 * x;
                pixels[start..start + 4 * 16]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|p| p[0] > 75 && p[1] > 75 && p[2] > 75)
            })
        };
        assert_eq!(
            (ink(22), ink(62)),
            (row.starts_with('-'), row.starts_with('+')),
            "GTK columns for {row}"
        );
    }
}

fn click_review_cell(table: &gtk::TreeView, index: i32, release: i32) {
    use glib::translate::ToGlibPtr;
    let path = gtk::TreePath::from_indicesv(&[0]);
    let column = table.column(index).expect("review column");
    let start = std::time::Instant::now();
    let (x, y) = loop {
        let area = table.background_area(Some(&path), Some(&column));
        let x = area.x() + area.width() / 2;
        let y = area.y() + area.height() / 2;
        if let Some((Some(row), Some(col), ..)) = table.path_at_pos(x, y) {
            if row == path && col == column {
                break (x, y);
            }
        }
        assert!(
            start.elapsed() < std::time::Duration::from_secs(5),
            "review cell {index}"
        );
        glib::MainContext::default().iteration(false);
    };
    let pointer = table
        .display()
        .default_seat()
        .and_then(|seat| seat.pointer());
    for (kind, signal) in [
        (gdk::EventType::ButtonPress, "button-press-event"),
        (gdk::EventType::ButtonRelease, "button-release-event"),
    ] {
        let mut click = gdk::Event::new(kind)
            .downcast::<gdk::EventButton>()
            .expect("click");
        click.as_mut().window = table.bin_window().expect("row window").to_glib_full();
        click.as_mut().button = 1;
        let x = if kind == gdk::EventType::ButtonRelease && release != index {
            let other = table.column(release).expect("release column");
            let area = table.background_area(Some(&path), Some(&other));
            area.x() + area.width() / 2
        } else {
            x
        };
        click.as_mut().x = f64::from(x);
        click.as_mut().y = f64::from(y);
        click.set_device(pointer.as_ref());
        let event: &gdk::Event = &click;
        table.emit_by_name::<bool>(signal, &[event]);
    }
}

fn check_review_button(button: &gtk::Button) {
    use gtk::cairo;
    let (width, height) = (button.allocated_width(), button.allocated_height());
    let mut surface =
        cairo::ImageSurface::create(cairo::Format::ARgb32, width, height).expect("button capture");
    button.draw(&cairo::Context::new(&surface).expect("button context"));
    let pixels = surface.data().expect("button pixels");
    let mut ink = 0;
    let mut paper = 0;
    for pixel in pixels.as_chunks::<4>().0 {
        if pixel[3] > 240 && pixel[..3].iter().all(|&c| c > 120) {
            ink += 1;
        }
        if pixel[3] < 16 || pixel[..3].iter().all(|&c| c < 80) {
            paper += 1;
        }
    }
    assert!(
        ink >= 10 && paper > pixels.len() / 8,
        "Unreadable Open button, {ink} bright and {paper} dark or clear pixels"
    );
    assert_eq!(
        (width, height),
        (56, 24),
        "GTK button exceeded its layout slot"
    );
    let accessible = button.accessible().expect("Open button accessibility");
    assert_eq!(
        gtk::atk::prelude::AtkObjectExt::name(&accessible).as_deref(),
        Some("Open demo.rs in editor")
    );
}

fn click_link(view: &gtk::TextView, label: &str, drag: bool) {
    use glib::translate::ToGlibPtr;
    static TIME: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1000);
    let time = TIME.fetch_add(1000, std::sync::atomic::Ordering::Relaxed);
    let text = value(view);
    let offset = text[..text.rfind(label).expect("inline action")]
        .chars()
        .count();
    let buffer = view.buffer().expect("reply buffer");
    let window = TextViewExt::window(view, gtk::TextWindowType::Text).expect("text window");
    let pointer = view.display().default_seat().and_then(|s| s.pointer());
    for kind in [gdk::EventType::ButtonPress, gdk::EventType::ButtonRelease] {
        let at = if drag && kind == gdk::EventType::ButtonRelease {
            0
        } else {
            offset
        };
        let rect = view.iter_location(&buffer.iter_at_offset(at.try_into().expect("link offset")));
        let (x, y) =
            view.buffer_to_window_coords(gtk::TextWindowType::Text, rect.x() + 1, rect.y() + 2);
        let mut click = gdk::Event::new(kind)
            .downcast::<gdk::EventButton>()
            .expect("button event");
        click.as_mut().time = time + u32::from(kind == gdk::EventType::ButtonRelease) * 25;
        click.as_mut().window = window.to_glib_full();
        click.as_mut().button = 1;
        click.as_mut().x = x.into();
        click.as_mut().y = y.into();
        click.set_device(pointer.as_ref());
        let event: &gdk::Event = &click;
        view.event(event);
    }
}

pub fn turn_diff() {
    let mut card_step = 0;
    let mut stage = 0;
    let mut ticks = 0;
    glib::timeout_add_local(std::time::Duration::from_millis(80), move || {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            ticks += 1;
            assert!(ticks < 160, "GTK turn diff stalled at {stage}");
            let Some(root) = gtk::Window::list_toplevels()
                .into_iter()
                .find(|w| find(w, "draft").is_some())
            else {
                return glib::ControlFlow::Continue;
            };
            let draft = get::<gtk::TextView>(&root, "draft");
            match stage {
                0 => {
                    draft.buffer().expect("draft").set_text("Review");
                    get::<gtk::Button>(&root, "send").emit_clicked();
                }
                1 => {
                    let reply = get::<gtk::TextView>(&root, "reply");
                    let text = value(&reply);
                    let buffer = reply.buffer().expect("reply buffer");
                    let code = crate::chat::SELECTED_CODE;
                    if let Some(wake) = crate::chat::pending_edit() {
                        assert!(!text.contains("Open diff"));
                        let start = text[..text.find(code).expect("selected code")]
                            .chars()
                            .count();
                        let at =
                            |n: usize| buffer.iter_at_offset(n.try_into().expect("code offset"));
                        buffer.select_range(&at(start), &at(start + code.len()));
                        wake.wake();
                    }
                    if !text.contains("Tail Done") {
                        return glib::ControlFlow::Continue;
                    }
                    if card_step == 0 {
                        let (a, b) = buffer.selection_bounds().expect("selected code");
                        assert_eq!(buffer.text(&a, &b, true).as_deref(), Some(code));
                        println!("GTK code selection survived edit output and completion");
                    }
                    match card_step {
                        0 => {
                            draft.buffer().expect("draft").set_text("keep 🍊");
                            click_link(&reply, "changed file", true);
                            assert!(value(&reply).contains("⌄"));
                        }
                        1 => {
                            click_link(&reply, "file  +", false);
                            assert!(value(&reply).contains("›"));
                        }
                        2 => {
                            click_link(&reply, "changed file", false);
                            assert!(value(&reply).contains("⌄"));
                        }
                        _ => click_link(&reply, "Open diff", false),
                    }
                    card_step += 1;
                    if card_step <= 3 {
                        return glib::ControlFlow::Continue;
                    }
                }
                2..=4 => {
                    if find(&root, "panel-content").is_none() {
                        return glib::ControlFlow::Continue;
                    }
                    let doc = get::<gtk::TextView>(&root, "panel-content");
                    let content = value(&doc);
                    assert!(doc.border_window_size(gtk::TextWindowType::Left) >= 80);
                    root.downcast_ref::<gtk::Window>()
                        .expect("fixture window")
                        .check_resize();
                    if !doc.is_mapped() || doc.allocated_width() < 80 {
                        return glib::ControlFlow::Continue;
                    }
                    doc.size_allocate(&doc.allocation());
                    check_columns(&doc, &content);
                    check_review_button(&get(&root, "panel-open-editor"));
                    let git = stage == 3;
                    assert!(content.contains(if git {
                        "-fn original()"
                    } else {
                        "-old\n+historical"
                    }));
                    assert_eq!(content.contains("+historical 🍊"), !git, "{content}");
                    assert_eq!(content.contains("+fn changed()"), git, "{content}");
                    if stage == 2 {
                        get::<gtk::Button>(&root, "panel-docs").emit_clicked();
                        assert!(find(&root, "panel-content").is_none());
                        get::<gtk::Button>(&root, "panel-all").emit_clicked();
                        let files = get::<gtk::TreeView>(&root, "panel-review");
                        click_review_cell(&files, 0, 1);
                        assert_eq!(value(&get(&root, "panel-content")), content);
                        assert_eq!(
                            get::<gtk::Label>(&root, "panel-viewed").text(),
                            "0 of 1 viewed"
                        );
                        click_review_cell(&files, 1, 1);
                        assert_eq!(
                            get::<gtk::Label>(&root, "panel-viewed").text(),
                            "0 of 1 viewed"
                        );
                        assert!(!value(&get(&root, "panel-content")).contains("+historical"));
                        click_review_cell(&files, 1, 1);
                        assert_eq!(value(&get(&root, "panel-content")), content);
                        click_review_cell(&files, 0, 0);
                        assert_eq!(
                            get::<gtk::Label>(&root, "panel-viewed").text(),
                            "1 of 1 viewed"
                        );
                        assert!(!value(&get(&root, "panel-content")).contains("+historical"));
                        let mut key = gdk::Event::new(gdk::EventType::KeyPress)
                            .downcast::<gdk::EventKey>()
                            .expect("key press");
                        key.as_mut().keyval = *gdk::keys::constants::space;
                        let event: &gdk::Event = &key;
                        assert!(files.emit_by_name::<bool>("key-press-event", &[event]));
                        assert_eq!(
                            get::<gtk::Label>(&root, "panel-viewed").text(),
                            "0 of 1 viewed"
                        );
                        assert_eq!(value(&get(&root, "panel-content")), content);
                        println!("GTK review filters, marking and folding passed");
                    }
                    if stage == 4 {
                        get::<gtk::Button>(&root, "panel-close").emit_clicked();
                        assert_eq!(value(&draft), "keep 🍊");
                        println!("GTK recorded turn, working tree and draft passed");
                        gtk::main_quit();
                        return glib::ControlFlow::Break;
                    }
                    if git {
                        crate::chat::check_git_review(&content);
                        stage = 8;
                    } else {
                        get::<gtk::Button>(&root, "panel-open-editor").emit_clicked();
                        stage = 5;
                    }
                    return glib::ControlFlow::Continue;
                }
                5 => {
                    if find(&root, "panel-editor-choices").is_none() {
                        return glib::ControlFlow::Continue;
                    }
                    let list = get::<gtk::TreeView>(&root, "panel-editor-choices");
                    assert_eq!(list.model().expect("editors").iter_n_children(None), 1);
                    list.row_activated(
                        &gtk::TreePath::from_indicesv(&[0]),
                        &list.column(0).expect("editor column"),
                    );
                }
                8..=11 => {
                    let doc = get::<gtk::TextView>(&root, "panel-content");
                    let content = value(&doc);
                    let buf = doc.buffer().expect("patch buffer");
                    let at = |s: &str| {
                        buf.iter_at_offset(
                            i32::try_from(
                                content[..content.find(s).expect("long line")]
                                    .chars()
                                    .count(),
                            )
                            .expect("offset"),
                        )
                    };
                    let first = doc.iter_location(&at("+fn changed"));
                    let last = at("THE_LINE_END");
                    let pos = doc.iter_location(&last);
                    let scroll = doc.hadjustment().expect("horizontal adjustment");
                    if stage == 8 {
                        let mut end = last;
                        end.forward_chars(
                            i32::try_from("THE_LINE_END".len()).expect("marker length"),
                        );
                        buf.select_range(&last, &end);
                    }
                    let (a, b) = buf.selection_bounds().expect("selection");
                    assert_eq!(buf.text(&a, &b, true).as_deref(), Some("THE_LINE_END"));
                    if stage == 8 || stage == 11 {
                        assert!(pos.y() > first.y());
                        assert_eq!(scroll.value(), 0.);
                    } else {
                        assert_eq!(pos.y(), first.y());
                        assert!(scroll.upper() > scroll.page_size());
                        assert!(pos.x() > doc.visible_rect().width());
                    }
                    match stage {
                        8 => get::<gtk::Button>(&root, "panel-wrap").emit_clicked(),
                        9 => scroll.set_value(scroll.upper() - scroll.page_size()),
                        10 => {
                            let visible = doc.visible_rect();
                            assert!(
                                visible.x() > 0
                                    && (visible.x()..visible.x() + visible.width())
                                        .contains(&pos.x())
                            );
                            get::<gtk::Button>(&root, "panel-wrap").emit_clicked();
                        }
                        _ => {
                            crate::chat::check_git_review(&content);
                            println!("GTK diff wrap, selection and horizontal scroll passed");
                            let start = at("+fn changed");
                            let mut end = start;
                            end.forward_chars(3);
                            buf.select_range(&start, &end);
                            get::<gtk::Button>(&root, "panel-wrap").emit_clicked();
                        }
                    }
                }
                12..=14 => {
                    let doc = get::<gtk::TextView>(&root, "panel-content");
                    let buf = doc.buffer().expect("document");
                    let selected = || {
                        let (a, b) = buf.selection_bounds().expect("selection");
                        buf.text(&a, &b, true).expect("text")
                    };
                    match stage {
                        12 => {
                            doc.grab_focus();
                            shortcut(&root, gdk::keys::constants::f);
                            let query = get::<gtk::Entry>(&root, "panel-find");
                            assert!(query.is_focus());
                            query.set_text("the_line_end");
                        }
                        13 => {
                            assert_eq!(selected(), "THE_LINE_END");
                            let (a, _) = buf.selection_bounds().expect("match");
                            let x = doc.iter_location(&a).x();
                            let rect = doc.visible_rect();
                            if !(rect.x()..rect.x() + rect.width()).contains(&x) {
                                return glib::ControlFlow::Continue;
                            }
                            assert!(get::<gtk::Entry>(&root, "panel-find").is_focus());
                            get::<gtk::Button>(&root, "panel-find-close").emit_clicked();
                        }
                        _ => {
                            assert_eq!(selected(), "+fn");
                            assert!(doc.is_focus());
                            assert!(find(&root, "panel-find").is_none());
                            println!("GTK diff find, selection, scrolling and focus passed");
                            get::<gtk::Button>(&root, "panel-wrap").emit_clicked();
                            get::<gtk::Button>(&root, "panel-open-editor").emit_clicked();
                            stage = 7;
                            return glib::ControlFlow::Continue;
                        }
                    }
                }
                6 | 7 => {
                    let git = stage == 7;
                    let message = get::<gtk::Label>(&root, "panel-editor-status").text();
                    if message == "Opening…" {
                        return glib::ControlFlow::Continue;
                    }
                    assert_eq!(
                        message,
                        if git {
                            "Opened in fixture Git"
                        } else {
                            "Opened in fixture turn"
                        }
                    );
                    println!("GTK editor intent passed, {message}");
                    stage = if git { 3 } else { 2 };
                    get::<gtk::Button>(&root, "panel-scope").emit_clicked();
                    let list = get::<gtk::TreeView>(&root, "panel-scopes");
                    assert_eq!(list.model().expect("scopes").iter_n_children(None), 2);
                    list.row_activated(
                        &gtk::TreePath::from_indicesv(&[i32::from(git)]),
                        &list.column(0).expect("scope column"),
                    );
                }
                _ => unreachable!(),
            }
            stage += 1;
            glib::ControlFlow::Continue
        }))
        .unwrap_or_else(|_| std::process::exit(1))
    });
}
