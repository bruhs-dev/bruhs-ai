#[cfg(target_os = "ios")]
#[path = "support/catalog.rs"]
mod catalog;

#[cfg(not(target_os = "ios"))]
fn main() {
    eprintln!("This check requires UIKit");
    std::process::exit(1);
}

#[cfg(target_os = "ios")]
fn main() -> std::io::Result<()> {
    std::thread::spawn(|| {
        let interval = if live::enabled() { 5 } else { 250 };
        let capture = std::env::args().any(|arg| arg == "--capture-review");
        let timeout = if capture { 90_000 } else { 15_000 };
        for _ in 0..timeout / interval {
            std::thread::sleep(std::time::Duration::from_millis(interval));
            dispatch2::DispatchQueue::main().exec_async(|| {
                match std::panic::catch_unwind(ios::check) {
                    Ok(Some(layout)) => {
                        println!("PEEL_UIKIT_PASS {layout}");
                        std::process::exit(0);
                    }
                    Ok(None) => {}
                    Err(_) => std::process::exit(1),
                }
            });
        }
        eprintln!("Timed out waiting for a presented window");
        std::process::exit(2);
    });
    if projects::keys::field_refresh::enabled() {
        return projects::keys::field_refresh::run();
    }
    if projects::connections::enabled() {
        return peel::run("Peel checks", 390, 844, projects::connections::app());
    }
    if std::env::args().any(|arg| arg == "--checks") {
        return peel::run("Peel checks", 390, 844, ios::Review::default());
    }
    if std::env::args().any(|arg| arg == "--pairing") {
        use bruhs_peel::companion::paired::{Catalog, Computer, Offer, Paired, Route, Source};
        let app = Paired::new(|| panic!("unexpected vault access")).with_pairing(|source| {
            let remote = matches!(source, Source::Paste);
            Ok(Box::new(move || {
                Ok(Some(Offer::new(
                    "https://computer.invalid".into(),
                    true,
                    if remote { Route::Remote } else { Route::Local },
                    move || {
                        assert!(remote);
                        assert_eq!(
                            ios::SUBMITS.fetch_add(1, std::sync::atomic::Ordering::SeqCst),
                            0
                        );
                        Ok(Computer::new("Computer".into(), || {
                            Ok(Catalog::new(
                                catalog::threads(),
                                Default::default(),
                                |_, _| unreachable!(),
                            ))
                        }))
                    },
                )))
            }))
        });
        peel::run("Peel checks", 390, 844, app)
    } else if std::env::args().any(|arg| arg == "--paired") {
        use bruhs_peel::companion::paired::{Catalog, Computer, Failure, Paired};
        let app = Paired::new(|| {
            if projects::preferences::mode().is_some() || live::details::enabled() {
                return Ok(vec![projects::preferences::computer()]);
            }
            Ok(vec![Computer::new("Test laptop".into(), || {
                if live::enabled() {
                    return Ok(live::catalog());
                }
                let reads = std::sync::atomic::AtomicUsize::new(0);
                let follow = std::env::args().any(|arg| arg == "--follow");
                let fail_once = std::sync::atomic::AtomicBool::new(follow);
                let mut threads = catalog::threads();
                threads[4].title = "Review the navigation changes".into();
                let catalog = Catalog::new(
                    threads,
                    ["phone-0".into()].into(),
                    move |id, before| {
                        let mut page = catalog::threads()
                            .into_iter()
                            .find(|t| t.id == id)
                            .map(catalog::history)
                            .ok_or(Failure::Unavailable)?;
                        if let Some(index) = before {
                            assert_eq!(index, 1);
                            if fail_once.swap(false, std::sync::atomic::Ordering::Relaxed) {
                                return Err(Failure::Unavailable);
                            }
                            page.messages.truncate(1);
                            let prompt = &mut page.messages[0];
                            prompt.text = "Earlier question 👩🏽‍💻\n".repeat(120);
                            prompt.full_bytes = prompt.text.len();
                        } else {
                            page.messages.remove(0);
                            page.next_before = Some(1);
                            let reply = &mut page.messages[0];
                            reply.text.push_str(
                                "\n\n1. Open **Settings** on your Mac.\n2. Select `Sharing & access` and pair again.\n\n- Keep both devices connected to the same wireless network while pairing.\n\n```rs\nlet fruit = '🍊';\nlet n = 42;\n\n```",
                            );
                            reply.full_bytes = reply.text.len();
                            let tail = page.messages.last_mut().expect("fixture reply");
                            let step = reads.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            if follow {
                                tail.text.push_str(&"\nA longer reply".repeat(80));
                                tail.full_bytes = tail.text.len();
                            }
                            tail.streaming = step == 0;
                            if step == 0 && !std::env::args().any(|arg| arg == "--capture-code") {
                                page.queued_prompts = 2;
                                if follow {
                                    page.thread.state =
                                        bruhs_models::mobile::MobileThreadState::Running;
                                }
                            }
                            if step > 0 {
                                tail.text.push_str("\n\nFinished 🍊");
                                tail.full_bytes = tail.text.len();
                            }
                        }
                        Ok(page)
                    },
                );
                if std::env::args().any(|arg| arg == "--diff") {
                    Ok(catalog.with_connection(diff::connection()))
                } else if std::env::args().any(|arg| arg == "--capture-code") {
                    Ok(catalog.with_connection(ios::read_only()))
                } else {
                    Ok(catalog)
                }
            })])
        });
        peel::run("Peel checks", 390, 844, app)
    } else if std::env::args().any(|arg| arg == "--companion") {
        peel::run("Peel checks", 390, 844, catalog::sample())
    } else {
        peel::run("Peel checks", 390, 844, bruhs_peel::sidebar())
    }
}

#[cfg(target_os = "ios")]
#[path = "uikit/live.rs"]
mod live;

#[cfg(target_os = "ios")]
#[path = "uikit/diff.rs"]
mod diff;

#[cfg(target_os = "ios")]
#[path = "uikit/projects.rs"]
mod projects;

#[cfg(target_os = "ios")]
#[path = "uikit/sidebar.rs"]
mod sidebar;

#[cfg(target_os = "ios")]
#[path = "uikit/control.rs"]
mod control;

#[cfg(target_os = "ios")]
mod ios {
    pub(super) use super::control::{control, press, select_first};
    use super::sidebar::{check_switch, check_thread_sidebar, select_thread, SWITCHING};
    use objc2_foundation::{MainThreadMarker, NSIndexPath, NSRange, NSString};
    use objc2_ui_kit::*;

    fn fold(table: &UITableView, name: &str, expected_state: &str) {
        let prefix = format!("{name} (");
        let mtm = MainThreadMarker::new().expect("main thread");
        let source = table.dataSource().expect("list data source");
        let delegate = table.delegate().expect("list delegate");
        let path = (0..table.numberOfRowsInSection(0))
            .map(|row| NSIndexPath::indexPathForRow_inSection(row, 0))
            .find(|path| {
                source
                    .tableView_cellForRowAtIndexPath(table, path)
                    .accessibilityLabel(mtm)
                    .is_some_and(|label| label.to_string().starts_with(&prefix))
            })
            .expect("shelf header");
        let cell = source.tableView_cellForRowAtIndexPath(table, &path);
        assert_eq!(
            cell.accessibilityValue(mtm)
                .expect("shelf state")
                .to_string(),
            expected_state
        );
        delegate.tableView_didSelectRowAtIndexPath(table, &path);
    }

    #[derive(Default)]
    pub struct Review {
        marked: bool,
        folded: bool,
    }
    impl peel::App for Review {
        type Action = (u64, Option<bool>);

        fn view(&self) -> peel::View<Self::Action> {
            let rows = peel::Rows::new([
                peel::Item::new(u64::MAX, "demo.rs").checked(self.marked),
                peel::Item::new(1, "Other"),
            ])
            .expect("distinct review files");
            peel::column([
                peel::label("fold", if self.folded { "Closed" } else { "Open" }),
                peel::list_box("review", "Files", rows, |id| (id, None))
                    .on_check(|id, checked| (id, Some(checked))),
            ])
        }

        fn update(&mut self, (id, mark): Self::Action, _: &mut peel::Context<Self::Action>) {
            assert_eq!(id, u64::MAX);
            if let Some(mark) = mark {
                self.marked = mark;
            } else {
                self.folded = !self.folded;
            }
        }
    }

    fn check_review(root: &UIView) -> Option<&'static str> {
        let table = control(root, "review")?
            .downcast::<UITableView>()
            .expect("file list");
        let path = NSIndexPath::indexPathForRow_inSection(0, 0);
        let button = || {
            table.layoutIfNeeded();
            let other = NSIndexPath::indexPathForRow_inSection(1, 0);
            assert!(table
                .cellForRowAtIndexPath(&other)
                .expect("plain row")
                .accessoryView()
                .is_none());
            table
                .cellForRowAtIndexPath(&path)
                .expect("review row")
                .accessoryView()
                .expect("accessory")
                .downcast::<UIButton>()
                .expect("review checkbox")
        };
        let status = || {
            control(root, "fold")
                .expect("fold label")
                .downcast::<UILabel>()
                .expect("label")
                .text()
                .expect("fold state")
                .to_string()
        };
        assert!(!button().isSelected());
        assert_eq!(status(), "Open");
        button().sendActionsForControlEvents(UIControlEvents::TouchUpInside);
        assert!(button().isSelected());
        assert_eq!(status(), "Open");
        table
            .delegate()
            .expect("list delegate")
            .tableView_didSelectRowAtIndexPath(&table, &path);
        assert!(button().isSelected());
        assert_eq!(status(), "Closed");
        button().sendActionsForControlEvents(UIControlEvents::TouchUpInside);
        assert!(!button().isSelected());
        assert_eq!(status(), "Closed");
        Some("checks")
    }

    pub(super) fn check_directory(root: &UIView) {
        let list = |key| {
            control(root, key)
                .expect("visible list")
                .downcast::<UITableView>()
                .expect("table")
        };
        let threads = list("results");
        let combined = peel::ios_text_scale() >= 1.5;
        if combined {
            assert!(control(root, "working").is_none());
            assert_eq!(threads.numberOfRowsInSection(0), 6);
        } else {
            assert_eq!(list("working").numberOfRowsInSection(0), 2);
            assert_eq!(threads.numberOfRowsInSection(0), 3);
        }
        threads.layoutIfNeeded();
        let first = threads
            .cellForRowAtIndexPath(&NSIndexPath::indexPathForRow_inSection(0, 0))
            .expect("visible thread");
        if combined {
            assert!(first.bounds().size.height > 100.);
        } else {
            assert_eq!(threads.rowHeight(), 73.);
        }
        assert!(threads.indexPathForSelectedRow().is_none());
        let children = first.contentView().subviews().to_vec();
        assert!(children
            .iter()
            .filter_map(|v| v.downcast_ref::<UILabel>())
            .any(|v| v
                .text()
                .is_some_and(|s| s.to_string() == "Update the guide")));
        assert!(children
            .iter()
            .filter_map(|v| v.downcast_ref::<UIImageView>())
            .any(|v| v.image().is_some()));
        if std::env::args().any(|arg| arg == "--companion") {
            super::projects::check(root);
        }
        press(root, "filter");
        press(root, "active");
        assert!(control(root, "working").is_none());
        assert_eq!(list("results").numberOfRowsInSection(0), 4);
        press(root, "search-inbox");
        let search = control(root, "search")
            .expect("search")
            .downcast::<UITextField>()
            .expect("field");
        search.setText(Some(&NSString::from_str("approval CAFÉ")));
        search.sendActionsForControlEvents(UIControlEvents::EditingChanged);
        let results = list("results");
        assert_eq!(results.numberOfRowsInSection(0), 1);
        select_first(&results);
        let state = control(root, "status")
            .expect("status")
            .downcast::<UILabel>()
            .expect("label");
        assert_eq!(state.text().expect("state").to_string(), "Needs approval");
    }

    pub(super) fn read_only() -> bruhs_peel::companion::pages::Connection {
        use bruhs_models::mobile::{MobileDevice, MobileScope};
        bruhs_peel::companion::pages::Connection {
            host: "Test laptop".into(),
            terminal: None,
            device: MobileDevice {
                id: bruhs_models::Uuid::from_u128(9),
                name: "Test".into(),
                scopes: [MobileScope::Read].into(),
                revoked: false,
                expires_at_ms: i64::MAX,
                last_seen_ms: None,
            },
            answer_files: None,
            device_inputs: None,
            open_web: None,
            read: std::sync::Arc::new(|_| panic!("unexpected read")),
            model: None,
            save_model: None,
            save_pin: None,
            appearance: None,
            save_appearance: None,
            saved: None,
            submit: None,
            drafts: None,
        }
    }

    fn check_snippet(history: &UITextView, text: &str) -> bool {
        assert!(!text.contains("Earlier messages omitted"));
        let mtm = MainThreadMarker::new().expect("UIKit thread");
        let copy = control(history, "copy-snippet-0")
            .expect("missing code copy control")
            .downcast::<UIButton>()
            .expect("copy is a button");
        let label = || {
            copy.accessibilityLabel(mtm)
                .expect("code action label")
                .to_string()
        };
        assert_eq!(label(), "Copy Rust code");
        let frame = copy.frame();
        assert!(frame.size.height >= 44. && frame.size.width >= 44.);
        assert!(frame.origin.x + frame.size.width <= history.bounds().size.width);
        let caret = |word| {
            let unit = text[..text.find(word).expect("fixture code")]
                .encode_utf16()
                .count();
            let pos = history
                .positionFromPosition_offset(
                    &history.beginningOfDocument(),
                    isize::try_from(unit).expect("UTF-16 offset"),
                )
                .expect("code position");
            history.caretRectForPosition(&pos)
        };
        let first = caret("let fruit");
        let second = caret("let n = 42");
        let scale = peel::ios_text_scale();
        let first_end = caret("🍊';");
        assert!((frame.origin.y + frame.size.height - first.origin.y).abs() < 1.);
        assert!(
            (second.origin.y - first_end.origin.y - 21. * scale).abs() < 1.,
            "extra space inside code block"
        );
        let original = history.contentOffset();
        let mut offset = original;
        offset.y = (frame.origin.y - 80.).clamp(
            0.,
            (history.contentSize().height - history.bounds().size.height).max(0.),
        );
        history.setContentOffset(offset);
        history.layoutIfNeeded();
        if scale > 1.5 && super::live::review::hold_at("code") {
            return false;
        }
        if std::env::args().any(|arg| arg == "--capture-code") {
            thread_local! { static FRAMES: std::cell::Cell<u8> = const { std::cell::Cell::new(0) }; }
            let frame = FRAMES.get();
            if frame < 12 {
                if frame == 0 {
                    println!("PEEL_CODE_VISIBLE");
                }
                FRAMES.set(frame + 1);
                return false;
            }
        }
        super::live::arrivals::code_line(history, &copy, text);
        let hit = history
            .hitTest_withEvent(copy.center(), None)
            .expect("copy hit");
        assert_eq!(
            &*hit,
            copy.as_ref() as &UIView,
            "message action intercepted Copy"
        );
        let selection = || {
            history.selectedTextRange().map(|range| {
                let first = history.beginningOfDocument();
                (
                    history.offsetFromPosition_toPosition(&first, &range.start()),
                    history.offsetFromPosition_toPosition(&first, &range.end()),
                )
            })
        };
        let before = selection();
        let offset = history.contentOffset();
        let board = UIPasteboard::pasteboardWithUniqueName();
        // SAFETY: The synthetic control accepts a private pasteboard. Only this test accesses it.
        unsafe {
            let _: () = objc2::msg_send![&copy,peelUseTestBoard:&*board];
            copy.sendActionsForControlEvents(UIControlEvents::TouchUpInside);
            assert_eq!(
                board.string().expect("private clipboard text").to_string(),
                "let fruit = '🍊';\nlet n = 42;\n"
            );
            UIPasteboard::removePasteboardWithName(&board.name());
        }
        assert_eq!(label(), "Copied Rust code");
        assert_eq!(selection(), before);
        assert_eq!(history.contentOffset(), offset);
        assert_eq!(history.text().to_string(), text);
        let following = || caret("See [details]").origin.y;
        let closed = following();
        let first_end = caret("🍊';");
        let distance = closed - first_end.origin.y - 79. * (scale - 1.);
        println!("AX_CODE gap={distance}");
        assert!(
            (80.0..=98.0).contains(&distance),
            "blank action row after code: {distance}"
        );
        let action = |name: &str| {
            history
                .subviews()
                .to_vec()
                .into_iter()
                .filter_map(|v| v.downcast::<UIButton>().ok())
                .find(|b| {
                    b.accessibilityLabel(mtm)
                        .is_some_and(|t| t.to_string().starts_with(name))
                })
        };
        let toggle = || {
            action("Bruhs, ## Summary")
                .expect("first reply")
                .sendActionsForControlEvents(UIControlEvents::TouchUpInside)
        };
        toggle();
        let button = action("Copy message").expect("message menu");
        let rect = button.frame();
        assert!(rect.size.height >= 44. && rect.size.width >= 44.);
        assert!(rect.origin.y >= first_end.origin.y + 3. * 21. * scale - 1.);
        assert!(rect.origin.y + rect.size.height <= following() + 1.);
        assert!(following() - closed >= 27.);
        toggle();
        assert!(action("Copy message").is_none());
        assert!((following() - closed).abs() <= 1.);
        assert_eq!(history.text().to_string(), text);
        assert_eq!(selection(), before);
        history.setContentOffset(original);
        true
    }

    pub(super) fn selected(history: &UITextView) -> NSRange {
        let selected = history.selectedTextRange().expect("selection");
        let location = history
            .offsetFromPosition_toPosition(&history.beginningOfDocument(), &selected.start());
        let len = history.offsetFromPosition_toPosition(&selected.start(), &selected.end());
        NSRange::new(
            usize::try_from(location).expect("nonnegative position"),
            usize::try_from(len).expect("nonnegative length"),
        )
    }

    pub(super) fn select_range(history: &UITextView, range: NSRange) {
        let at = history
            .positionFromPosition_offset(
                &history.beginningOfDocument(),
                isize::try_from(range.location).expect("selection fits UITextInput"),
            )
            .expect("selection start");
        let bottom = history.contentSize().height - history.bounds().size.height;
        let mut offset = history.contentOffset();
        offset.y = history.caretRectForPosition(&at).origin.y - 60.;
        assert!(offset.y > 0. && offset.y < bottom);
        let end = history
            .positionFromPosition_offset(&at, isize::try_from(range.length).expect("short emoji"))
            .expect("selection end");
        let selection = history
            .textRangeFromPosition_toPosition(&at, &end)
            .expect("selectable emoji");
        history.setSelectedTextRange(Some(&selection));
        history.setContentOffset(offset);
    }

    fn check_history(root: &UIView) -> bool {
        thread_local! {
            static READING: std::cell::Cell<Option<(NSRange, f64)>> = const { std::cell::Cell::new(None) };
            static REFRESHED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        }
        let history = control(root, "history")
            .expect("loaded transcript")
            .downcast::<UITextView>()
            .expect("document");
        assert!(history.bounds().size.height > 0.);
        assert!(
            history.clipsToBounds(),
            "messages must not cover the header"
        );
        let bottom = (history.contentSize().height - history.bounds().size.height).max(0.);
        assert!(
            history.contentOffset().y <= bottom + 1.,
            "the document overscrolled its final line"
        );
        let text = history.text().to_string();
        assert!(!text.contains("Streaming\n"));
        assert!(text.contains("Reviewed café 👩🏽‍💻."));
        assert!(text.contains("See [details](https://example.org)"));
        assert!(text.contains("Worked for 1m 1s"));
        let refresh = control(root, "refresh")
            .expect("refresh")
            .downcast::<UIButton>()
            .expect("button");
        if std::env::args().any(|arg| arg == "--paired") {
            assert!(
                control(root, "earlier").is_none(),
                "pagination is pinned outside the transcript"
            );
            if !std::env::args().any(|arg| arg == "--capture-code") {
                let complete = text.contains("Finished 🍊");
                assert_eq!(text.ends_with("Queued on computer (2)"), !complete);
                assert_eq!(
                    text.matches("Queued on computer").count(),
                    usize::from(!complete)
                );
                let retry = control(&history, "earlier").is_some_and(|v| {
                    v.downcast::<UIButton>()
                        .expect("history paging button")
                        .currentTitle()
                        .expect("history paging label")
                        .to_string()
                        == "Retry earlier messages"
                });
                if refresh.isEnabled() {
                    let working =
                        std::env::args().any(|arg| arg == "--follow") && !complete && !retry;
                    assert_eq!(text.matches("Working…").count(), usize::from(working));
                }
            }
            if let Some(earlier) = control(&history, "earlier") {
                let earlier = earlier.downcast::<UIButton>().expect("history button");
                assert_eq!(earlier.bounds().size.height, 44.);
                assert!(!text.contains("Earlier messages"));
                assert!(!text.contains("Earlier question"));
                if refresh.isEnabled() {
                    let follow = std::env::args().any(|arg| arg == "--follow");
                    thread_local! {static TRIED: std::cell::Cell<bool> = const {std::cell::Cell::new(false)};}
                    let retry = TRIED.get();
                    assert_eq!(
                        earlier
                            .currentTitle()
                            .expect("pagination title")
                            .to_string(),
                        if retry {
                            "Retry earlier messages"
                        } else {
                            "Earlier messages"
                        }
                    );
                    if follow && !retry {
                        assert!(history.contentOffset().y > earlier.frame().origin.y + 44.);
                        if super::live::review::hold_at("reading") {
                            return false;
                        }
                    }
                    if !retry {
                        if !check_snippet(&history, &text) {
                            return false;
                        }
                        super::live::arrivals::check_list(&history, &text);
                    }
                    if retry {
                        assert!(follow && history.contentOffset().y.abs() <= 1.);
                        if super::live::review::hold_at("retry") {
                            return false;
                        }
                        super::live::arrivals::retry(&earlier);
                    }
                    history.setContentOffset(Default::default());
                    let hit = history
                        .hitTest_withEvent(earlier.center(), None)
                        .expect("history hit");
                    assert_eq!(&*hit, earlier.as_ref() as &UIView);
                    TRIED.set(true);
                    press(&history, "earlier");
                    assert!(!refresh.isEnabled());
                    assert!(!earlier.isEnabled());
                }
                return false;
            }
            assert_eq!(text.matches("Earlier question").count(), 120);
            assert!(history.contentSize().height > history.bounds().size.height);
            if std::env::args().any(|arg| arg == "--follow") {
                if !REFRESHED.get() {
                    assert!(history.contentOffset().y < 1.);
                    if super::live::review::hold_at("earlier") {
                        return false;
                    }
                    let jump = control(&history, "scroll-to-end")
                        .expect("Jump to latest after loading earlier messages")
                        .downcast::<UIButton>()
                        .expect("button");
                    assert!(!jump.isHidden());
                    assert_eq!(
                        jump.accessibilityLabel(MainThreadMarker::new().expect("main thread"))
                            .expect("accessible jump label")
                            .to_string(),
                        "Jump to latest"
                    );
                    assert_eq!(jump.bounds().size.height, 44.);
                    if peel::ios_text_scale() > 1.5 {
                        jump.sendActionsForControlEvents(UIControlEvents::TouchUpInside);
                        history.layoutIfNeeded();
                    }
                    let bottom = history.contentSize().height - history.bounds().size.height;
                    let mut offset = history.contentOffset();
                    offset.y = bottom - 59.;
                    history.setContentOffset(offset);
                    assert!(jump.isHidden());
                    offset.y = bottom - 61.;
                    history.setContentOffset(offset);
                    assert!(!jump.isHidden());
                    assert!(jump.frame().origin.y >= offset.y);
                    assert!(jump.frame().origin.y + 44. <= offset.y + history.bounds().size.height);
                    jump.sendActionsForControlEvents(UIControlEvents::TouchUpInside);
                    assert!((history.contentOffset().y - bottom).abs() <= 1.);
                    assert!(jump.isHidden());
                } else if refresh.isEnabled() {
                    assert!(text.contains("Finished 🍊"));
                    assert!(
                        (history.contentOffset().y - bottom).abs() <= 2.,
                        "completion left the end at {} of {bottom}",
                        history.contentOffset().y
                    );
                }
            } else if let Some((range, offset)) = READING.get() {
                if !refresh.isEnabled() {
                    return false;
                }
                assert!(text.contains("Finished 🍊"));
                assert_eq!(selected(&history), range, "completion lost the selection");
                assert_eq!(history.text().substringWithRange(range).to_string(), "👩🏽‍💻");
                assert!(
                    (history.contentOffset().y - offset).abs() <= 2.,
                    "completion moved the reader from {offset} to {}",
                    history.contentOffset().y
                );
            } else {
                assert!(
                    history.contentOffset().y < 1.,
                    "earlier messages should be visible"
                );
                let (start, emoji) = text
                    .match_indices("👩🏽‍💻")
                    .nth(48)
                    .expect("middle of earlier message");
                let range = NSRange::new(
                    text[..start].encode_utf16().count(),
                    emoji.encode_utf16().count(),
                );
                select_range(&history, range);
                assert_eq!(selected(&history), range);
                READING.set(Some((range, history.contentOffset().y)));
            }
        }
        if !REFRESHED.with(|flag| flag.replace(true)) {
            press(root, "refresh");
            assert!(!refresh.isEnabled());
            return false;
        }
        if !refresh.isEnabled() {
            return false;
        }
        if control(root, "disconnect").is_some() {
            assert!(control(root, "pin").is_none());
            press(root, "disconnect");
            assert!(control(root, "history").is_none());
            assert!(control(root, "results").is_none());
            assert!(control(root, "computers").is_some());
            return true;
        }
        if std::env::args().any(|arg| arg == "--capture-code") {
            assert!(control(root, "project-only").is_none());
            if root.bounds().size.width >= 720. {
                select_thread(root, 2);
                return false;
            }
            press(root, "back");
            assert!(control(root, "history").is_none());
            return true;
        }
        press(root, "pin");
        press(root, "back");
        let results = control(root, "results")
            .expect("return to results")
            .downcast::<UITableView>()
            .expect("table");
        assert_eq!(results.numberOfRowsInSection(0), 1);
        true
    }

    pub(super) static SUBMITS: std::sync::atomic::AtomicUsize =
        std::sync::atomic::AtomicUsize::new(0);

    fn check_pairing(root: &UIView) -> Option<&'static str> {
        use std::sync::atomic::Ordering;
        thread_local! {static STEP:std::cell::Cell<u8>=const {std::cell::Cell::new(0)};}
        assert!(control(root, "problem").is_none());
        STEP.with(|step| {
            match step.get() {
                0 => {
                    let scan = control(root, "scan")?;
                    for key in ["setup-title", "setup-caption", "wifi", "sharing", "access"] {
                        assert!(
                            !control(root, key).expect("visible label").isOpaque(),
                            "{key} must let the window surface show through"
                        );
                    }
                    assert_eq!(scan.bounds().size.height, 44.);
                    assert!(control(root, "pairing-art")
                        .expect("pairing art")
                        .downcast::<UIImageView>()
                        .expect("native image view")
                        .image()
                        .is_some());
                    press(root, "scan");
                }
                1 | 2 => {
                    let details = control(root, "pair-origin")?
                        .downcast::<UITextView>()
                        .expect("scrollable review");
                    let text = details.text().to_string();
                    assert!(
                        text.contains("https://computer.invalid")
                            && text.contains("only this computer")
                    );
                    assert!(details.bounds().size.height > 0.);
                    assert_eq!(SUBMITS.load(Ordering::SeqCst), 0);
                    if step.get() == 1 {
                        assert!(text.contains("private QUIC"));
                        press(root, "back");
                        press(root, "advanced");
                        assert!(control(root, "computers").is_some());
                        press(root, "back");
                        press(root, "paste");
                    } else {
                        assert!(text.contains("relay.bruhs.ai"));
                        press(root, "pair");
                        assert!(control(root, "pair").is_none());
                    }
                }
                _ => {
                    control(root, "directory")?;
                    assert_eq!(SUBMITS.load(Ordering::SeqCst), 1);
                    press(root, "disconnect");
                    assert!(control(root, "scan").is_some());
                    return Some("pairing");
                }
            }
            step.set(step.get() + 1);
            None
        })
    }

    pub fn check() -> Option<&'static str> {
        let mtm = MainThreadMarker::new().expect("main thread");
        let app = UIApplication::sharedApplication(mtm);
        let scene = app
            .connectedScenes()
            .anyObject()?
            .downcast::<UIWindowScene>()
            .ok()?;
        let window = scene.keyWindow()?;
        let root = window.rootViewController()?.view()?;
        if super::projects::keys::field_refresh::enabled() {
            return super::projects::keys::field_refresh::check(&root);
        }
        if super::projects::connections::enabled() {
            return super::projects::connections::check(&root);
        }
        if std::env::args().any(|arg| arg == "--checks") {
            return check_review(&root);
        }
        if std::env::args().any(|arg| arg == "--pairing") {
            return check_pairing(&root);
        }
        if control(&root, "computers").is_some() && !super::live::expect_revoked() {
            assert!(control(&root, "error").is_none());
            assert!(control(&root, "empty").is_none());
            press(&root, "computers");
            return None;
        }
        if let Some(hosts) = control(&root, "hosts") {
            let hosts = hosts.downcast::<UITableView>().expect("computer table");
            assert_eq!(hosts.numberOfRowsInSection(0), 1);
            assert!(hosts.bounds().size.height > 0.);
            select_first(&hosts);
            return None;
        }
        if super::live::enabled() {
            return super::live::check(&root);
        }
        if std::env::args().any(|arg| arg == "--diff") {
            return super::diff::check(&root);
        }
        if control(&root, "directory").is_some() {
            check_directory(&root);
            return None;
        }
        if std::env::args().any(|arg| arg == "--capture-code") {
            thread_local! { static OPENED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
            if let Some(row) = SWITCHING.get() {
                return check_switch(&root, row);
            }
            if control(&root, "access-title").is_some() {
                assert!(OPENED.get());
                assert!(control(&root, "history").is_none());
                press(&root, "back");
                return None;
            }
            if control(&root, "history").is_some() && !OPENED.get() {
                let access = control(&root, "reply-access")
                    .expect("read-only footer")
                    .downcast::<UIButton>()
                    .expect("details button");
                assert_eq!(
                    access
                        .accessibilityLabel(mtm)
                        .expect("footer accessibility label")
                        .to_string(),
                    "Read only. View connection details"
                );
                assert!(access.bounds().size.height >= 44.);
                assert!(access.currentImage().is_some());
                let hit = root
                    .hitTest_withEvent(access.center(), None)
                    .expect("details hit");
                assert_eq!(&*hit, access.as_ref() as &UIView);
                OPENED.set(true);
                press(&root, "reply-access");
                return None;
            }
        }
        if control(&root, "history").is_some() {
            let mode = if std::env::args().any(|arg| arg == "--follow") {
                "paired-follow"
            } else if std::env::args().any(|arg| arg == "--paired") {
                "paired"
            } else {
                "companion"
            };
            if mode != "companion" {
                check_thread_sidebar(&root);
            }
            return check_history(&root).then_some(mode);
        }
        if control(&root, "unavailable").is_some() {
            panic!("synthetic history did not load");
        }
        let table = control(&root, "threads")?
            .downcast::<UITableView>()
            .expect("thread list");
        let compact = root.bounds().size.width < 680.;
        assert_eq!(table.numberOfRowsInSection(0), 514);
        assert!(table.bounds().size.height > 0.);
        let insets = root.safeAreaInsets();
        if compact {
            let available = root.bounds().size.width - insets.left - insets.right;
            assert_eq!(table.bounds().size.width, available - 24.);
        } else {
            assert_eq!(table.frame().origin.x, insets.left + 8.);
            let divider = insets.left + f64::from(bruhs_ui::tokens::SIDEBAR_WIDTH) - 1.;
            assert_eq!(
                table.frame().origin.x + table.bounds().size.width,
                divider - 8.
            );
        }
        assert_eq!(table.rowHeight(), 70.);
        assert_eq!(control(&root, "draft").is_none(), compact);
        fold(&table, "Settled", "Expanded");
        assert_eq!(table.numberOfRowsInSection(0), 386);
        fold(&table, "Settled", "Collapsed");
        assert_eq!(table.numberOfRowsInSection(0), 514);
        let filter = control(&root, "filter")
            .expect("search field")
            .downcast::<UITextField>()
            .expect("text field");
        filter.setText(Some(&NSString::from_str("101: CAFÉ")));
        filter.sendActionsForControlEvents(UIControlEvents::EditingChanged);
        assert_eq!(table.numberOfRowsInSection(0), 1);
        let first = NSIndexPath::indexPathForRow_inSection(0, 0);
        table
            .delegate()
            .expect("table delegate")
            .tableView_didSelectRowAtIndexPath(&table, &first);
        let draft = control(&root, "draft")
            .expect("composer")
            .downcast::<UITextView>()
            .expect("editable view");
        assert!(draft.isEditable());
        draft.insertText(&NSString::from_str("- Test 🍊 日本語"));
        draft.insertText(&NSString::from_str("\n"));
        assert_eq!(draft.text().to_string(), "- Test 🍊 日本語\n- ");
        let reply = control(&root, "reply")
            .expect("reply")
            .downcast::<UITextView>()
            .expect("document");
        assert!(!reply.isEditable() && reply.isSelectable());
        assert!(reply
            .text()
            .to_string()
            .contains("with Markdown, café and 日本語."));
        if compact {
            assert!(control(&root, "threads").is_none());
            press(&root, "back");
            let list = control(&root, "threads")
                .expect("restored list")
                .downcast::<UITableView>()
                .expect("table");
            assert_eq!(list.numberOfRowsInSection(0), 1);
            list.delegate()
                .expect("list delegate")
                .tableView_didSelectRowAtIndexPath(&list, &first);
        } else {
            press(&root, "toggle");
            assert!(control(&root, "threads").is_none());
            press(&root, "toggle");
            assert!(control(&root, "threads").is_some());
        }
        let stored = control(&root, "draft")
            .expect("reopened composer")
            .downcast::<UITextView>()
            .expect("draft");
        assert_eq!(stored.text().to_string(), "- Test 🍊 日本語\n- ");
        if compact {
            press(&root, "back");
        }
        press(&root, "new");
        let fresh = control(&root, "draft")
            .expect("new composer")
            .downcast::<UITextView>()
            .expect("draft");
        assert_eq!(fresh.text().length(), 0);
        assert!(control(&root, "hero").is_some());
        assert!(control(&root, "reply").is_none());
        Some(if compact { "compact" } else { "wide" })
    }
}
