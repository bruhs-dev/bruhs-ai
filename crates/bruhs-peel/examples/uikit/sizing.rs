use super::*;
use bruhs_models::mobile::MobileScope;
use bruhs_peel::companion::pages::Drafts;
use bruhs_peel::companion::prompts::Saved;
use objc2::AnyThread;
use objc2_foundation::NSIndexPath;

const DRAFT: &str = "Keep the café open until six.";
thread_local! {
    static STAGE: Cell<Stage> = const { Cell::new(Stage::Directory) };
    static STARTED: Cell<Option<Instant>> = const { Cell::new(None) };
}

pub(super) fn enabled() -> bool {
    std::env::args().any(|arg| arg == "--sizing")
}

pub(super) fn catalog() -> Catalog {
    let mut connection = read_only();
    connection.device.scopes.insert(MobileScope::Prompt);
    connection.drafts = Some(Drafts {
        values: [("phone-3".to_owned(), DRAFT.to_owned())].into(),
        save: Arc::new(|_, _| Ok(())),
    });
    connection.saved = Some(Saved::new(Vec::new(), Arc::new(|_, _| Ok(()))));
    connection.submit = Some(Arc::new(|_| panic!("No live sends")));
    let mut threads = crate::catalog::threads();
    threads[3].needs_answer = false;
    Catalog::new(threads, ["phone-0".into()].into(), |id, before| {
        assert_eq!(id, "phone-3");
        assert_eq!(before, None);
        let mut thread = crate::catalog::threads().remove(3);
        thread.needs_answer = false;
        let mut page = crate::catalog::history(thread);
        page.model = page.thread.model.clone();
        let last = page.messages.last_mut().expect("reply");
        last.text = "The new guide includes a map of the garden and a list of opening hours.\n\nSummer hours start on June 1. The café opens at nine every morning and closes at five on weekdays.\n\nThe west gate closes an hour later. Should I update the weekend schedule too?".into();
        last.full_bytes = last.text.len();
        Ok(page)
    }).with_connection(connection)
}

fn size(face: &UIFont) -> f64 {
    // SAFETY: UIKit returned the live font on its main thread.
    unsafe { face.pointSize() }
}

fn report(root: &UIView) {
    let mtm = MainThreadMarker::new().expect("main thread");
    for view in root.subviews().to_vec() {
        let Some(key) = view.accessibilityIdentifier() else {
            continue;
        };
        let b = view.frame();
        let name = view
            .accessibilityLabel(mtm)
            .map(|s| s.to_string())
            .unwrap_or_default();
        println!(
            "PEEL_AX {key} x={} y={} w={} h={} element={} name={name:?}",
            b.origin.x,
            b.origin.y,
            b.size.width,
            b.size.height,
            view.isAccessibilityElement(mtm)
        );
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Directory,
    Thread,
    Landscape,
    Keyboard,
    Restored,
    Options,
    Closed,
    Quoted,
    Edited,
    DraftStart,
    DraftEnd,
}

fn advance(stage: Stage) {
    STAGE.set(stage);
    STARTED.set(None);
}

pub(super) fn rotate(root: &UIView, mask: UIInterfaceOrientationMask) {
    let scene = root
        .window()
        .and_then(|w| w.windowScene())
        .expect("window scene");
    let prefs = UIWindowSceneGeometryPreferencesIOS::initWithInterfaceOrientations(
        UIWindowSceneGeometryPreferencesIOS::alloc(),
        mask,
    );
    scene.requestGeometryUpdateWithPreferences_errorHandler(&prefs, None);
}

fn order(root: &UIView, expected: &[&str]) {
    let mtm = MainThreadMarker::new().expect("main thread");
    let keys: Vec<_> = root
        .accessibilityElements(mtm)
        .expect("explicit reading order")
        .to_vec()
        .iter()
        .filter_map(|obj| obj.downcast_ref::<UIView>()?.accessibilityIdentifier())
        .map(|key| key.to_string())
        .collect();
    println!("PEEL_ORDER {keys:?}");
    let relevant: Vec<_> = keys
        .iter()
        .map(String::as_str)
        .filter(|k| expected.contains(k))
        .collect();
    assert_eq!(relevant, expected);
}

fn button(root: &UIView, key: &str, name: &str) {
    let mtm = MainThreadMarker::new().expect("main thread");
    let view = control(root, key).expect("button");
    let frame = view.frame();
    assert!(
        frame.size.width >= 44. && frame.size.height >= 44.,
        "{key} too small"
    );
    assert!(
        frame.origin.x >= 0. && frame.origin.x + frame.size.width <= root.bounds().size.width,
        "{key} beyond view"
    );
    assert!(
        view.isAccessibilityElement(mtm),
        "{key} missing accessibility"
    );
    assert_eq!(
        view.accessibilityLabel(mtm).expect("label").to_string(),
        name
    );
    // SAFETY: UIKit's button trait is a process-lifetime constant.
    let role = unsafe { UIAccessibilityTraitButton };
    assert_ne!(view.accessibilityTraits(mtm) & role, 0);
}

pub(super) fn check(root: &UIView) -> Option<&'static str> {
    let stage = STAGE.get();
    let size_now = root.bounds().size;
    match stage {
        Stage::Directory => {
            control(root, "directory")?;
        }
        Stage::Landscape if size_now.width < size_now.height => return None,
        Stage::Restored if size_now.width > size_now.height => return None,
        Stage::Options => {
            control(root, "panel-title")?;
            press(root, "close-panel");
            advance(Stage::Closed);
            return None;
        }
        _ => {
            control(root, "message")?;
        }
    }
    let Some(since) = STARTED.get() else {
        println!("PEEL_READY {stage:?}");
        STARTED.set(Some(Instant::now()));
        return None;
    };
    let capture = std::env::args().any(|arg| arg == "--capture-sizing")
        && matches!(
            stage,
            Stage::Directory | Stage::Thread | Stage::Landscape | Stage::Keyboard | Stage::Restored
        );
    let draft = matches!(stage, Stage::DraftStart | Stage::DraftEnd);
    let capture_draft = draft && std::env::args().any(|arg| arg == "--capture-draft");
    if since.elapsed()
        < Duration::from_millis(if capture_draft {
            1800
        } else if draft {
            800
        } else if capture {
            2200
        } else if matches!(stage, Stage::Landscape | Stage::Keyboard | Stage::Restored) {
            1200
        } else {
            240
        })
    {
        return None;
    }
    if capture {
        report(root);
    }
    let enlarged = std::env::args().any(|arg| arg == "--accessibility-size");
    if stage == Stage::Directory {
        let style = peel::TextStyle::default();
        assert_eq!(style.wrapped_lines("Text", 0., 4), None);
        assert_eq!(style.wrapped_lines("", 120., 4), Some(1));
        assert_eq!(style.wrapped_lines("Hello\n東京 🍊\n", 120., 4), Some(3));
        assert_eq!(style.wrapped_lines("Hello\n東京 🍊\n", 120., 2), Some(2));
        assert_eq!(style.wrapped_lines("a b c d e f g h i j", 200., 5), Some(1));
        assert_eq!(style.wrapped_lines("a b c d e f g h i j", 15., 5), Some(5));
        let table = control(root, "results")?
            .downcast::<UITableView>()
            .expect("directory");
        let cell = table
            .cellForRowAtIndexPath(&NSIndexPath::indexPathForRow_inSection(0, 0))
            .expect("first visible thread");
        for label in cell
            .contentView()
            .subviews()
            .to_vec()
            .iter()
            .filter_map(|v| v.downcast_ref::<UILabel>())
        {
            println!(
                "PEEL_ROW font={} h={} name={:?}",
                size(&label.font().expect("label font")),
                label.bounds().size.height,
                label.text().map(|s| s.to_string())
            );
        }
        println!("PEEL_SIZE directory row={}", table.rowHeight());
        if enlarged {
            assert!(table.rowHeight() > 73., "directory ignored Dynamic Type");
        } else {
            assert_eq!(table.rowHeight(), 73.);
        }
        let mut directory = vec![
            "directory",
            "search-inbox",
            "disconnect",
            "filter",
            "results",
        ];
        if enlarged {
            assert_eq!(
                table.numberOfRowsInSection(0),
                6,
                "three recent threads, Working and two active threads"
            );
        } else {
            assert_eq!(table.numberOfRowsInSection(0), 3);
            directory.extend(["working-toggle", "working"]);
        }
        directory.extend(["threads", "usage", "settings"]);
        order(root, &directory);
        button(root, "search-inbox", "Search threads");
        advance(Stage::Thread);
        select_first(&table);
        return None;
    }
    let title = control(root, "title")?
        .downcast::<UILabel>()
        .expect("heading");
    let history = control(root, "history")?
        .downcast::<UITextView>()
        .expect("transcript");
    let message = control(root, "message")?
        .downcast::<UITextView>()
        .expect("editor");
    let move_caret = |position: &UITextPosition| {
        let selection = message
            .textRangeFromPosition_toPosition(position, position)
            .expect("caret at a document boundary");
        message.setSelectedTextRange(Some(&selection));
    };
    if stage == Stage::Quoted {
        assert!(message
            .text()
            .to_string()
            .starts_with(&format!("{DRAFT}\n\n> The new guide")));
        assert!(message.isFirstResponder());
        move_caret(&message.endOfDocument());
        message.insertText(&objc2_foundation::NSString::from_str(
            "\nOne\nTwo\nThree\nFour\nFive\nSix\nTokyo 東京 🍊",
        ));
        advance(Stage::Edited);
        return None;
    }
    if stage == Stage::Edited {
        move_caret(&message.beginningOfDocument());
        message.scrollRangeToVisible(NSRange::new(0, 1));
        advance(Stage::DraftStart);
        return None;
    }
    if draft {
        let mtm = MainThreadMarker::new().expect("main thread");
        assert!(message.isFirstResponder() && message.isScrollEnabled() && message.clipsToBounds());
        assert!(message.isAccessibilityElement(mtm));
        assert_eq!(
            message
                .accessibilityLabel(mtm)
                .expect("editor label")
                .to_string(),
            "Message Bruhs"
        );
        let text = message.text();
        assert!(text.to_string().starts_with(DRAFT));
        assert!(text.to_string().ends_with("Tokyo 東京 🍊"));
        let first = stage == Stage::DraftStart;
        let position = if first {
            message.beginningOfDocument()
        } else {
            message.endOfDocument()
        };
        let caret = message.caretRectForPosition(&position);
        let y = message.contentOffset().y;
        let height = message.bounds().size.height;
        let keyboard = root.keyboardLayoutGuide().layoutFrame().origin.y;
        let send = control(root, "send")?.frame();
        let bottom = send.origin.y + send.size.height;
        println!("PEEL_OVERSIZE {stage:?} editor_h={height} content_h={} offset={y} caret_y={} caret_h={} history_h={} send_bottom={bottom} keyboard_y={keyboard}",
            message.contentSize().height, caret.origin.y, caret.size.height, history.frame().size.height);
        assert!(message.contentSize().height > height);
        assert!(height > caret.size.height * 3., "draft did not grow");
        assert!(
            height <= caret.size.height * 5. + 24.,
            "draft exceeded five lines"
        );
        assert!(caret.origin.y >= y - 1. && caret.origin.y + caret.size.height <= y + height + 1.);
        assert!(history.frame().size.height >= 44.);
        assert!(message.frame().origin.y + height <= send.origin.y);
        assert!(bottom <= keyboard + 1.);
        if first {
            assert!(y <= message.textContainerInset().top + 1.);
            move_caret(&message.endOfDocument());
            message.scrollRangeToVisible(NSRange::new(text.length() - 2, 2));
            advance(Stage::DraftEnd);
            return None;
        }
        assert!(y > 0.);
        return Some(if enlarged {
            "paired-accessibility"
        } else {
            "paired-sizing"
        });
    }
    assert_eq!(message.text().to_string(), DRAFT);
    assert!(message.clipsToBounds(), "draft can draw over transcript");
    if matches!(stage, Stage::Thread | Stage::Closed) {
        let mtm = MainThreadMarker::new().expect("main thread");
        let elements = history
            .accessibilityElements(mtm)
            .expect("chronological transcript")
            .to_vec();
        let names: Vec<_> = elements
            .iter()
            .map(|e| {
                e.downcast_ref::<UIView>()
                    .expect("action or label")
                    .accessibilityLabel(mtm)
                    .expect("accessible text")
                    .to_string()
            })
            .collect();
        println!("PEEL_MESSAGES {names:?}");
        let expected = [
            "You,",
            "Worked for",
            "Bruhs, ## Summary",
            "Worked for",
            "Bruhs, The new guide",
        ];
        assert!(
            names.len() >= expected.len()
                && names.iter().zip(expected).all(|(s, p)| s.starts_with(p)),
            "transcript actions out of order"
        );
    }
    println!(
        "PEEL_SIZE thread title={} editor={} editor_h={} content_h={} viewport_h={}",
        size(&title.font().expect("heading font")),
        size(&message.font().expect("editor font")),
        message.bounds().size.height,
        history.contentSize().height,
        history.bounds().size.height
    );
    let storage = history.textStorage();
    let source = storage.string().to_string();
    let start = source.find("The new guide").expect("reply body");
    let index = source[..start].encode_utf16().count();
    // SAFETY: The UTF-16 index is in a live body run with UIKit's font attribute.
    let face = unsafe {
        storage.attribute_atIndex_effectiveRange(NSFontAttributeName, index, std::ptr::null_mut())
    }
    .expect("attributed reply")
    .downcast::<UIFont>()
    .expect("native font");
    println!("PEEL_REPLY font={}", size(&face));
    if enlarged {
        assert!(size(&face) > 20., "transcript ignored Dynamic Type");
        assert!(size(&title.font().expect("heading font")) > 13.);
        assert!(
            size(&message.font().expect("editor font")) > 16.,
            "composer ignored Dynamic Type"
        );
    } else {
        assert_eq!(size(&title.font().expect("heading font")), 13.);
        assert_eq!(size(&message.font().expect("editor font")), 16.);
    }
    let mtm = MainThreadMarker::new().expect("main thread");
    // SAFETY: UIKit's header trait is a process-lifetime constant.
    let role = unsafe { UIAccessibilityTraitHeader };
    assert_ne!(title.accessibilityTraits(mtm) & role, 0);
    order(
        root,
        &[
            "back",
            "title",
            "status",
            "history",
            "message",
            "refresh",
            "thread-model",
            "thread-options",
            "send",
        ],
    );
    button(root, "thread-options", "Thread options");
    button(root, "send", "Send");
    assert_eq!(
        message
            .accessibilityLabel(mtm)
            .expect("editor label")
            .to_string(),
        "Message Bruhs"
    );
    println!(
        "PEEL_SHAPE container={} offset={} keyboard={:?}",
        history.textContainer().size().width,
        history.contentOffset().y,
        root.keyboardLayoutGuide().layoutFrame()
    );
    assert!(history.frame().size.height >= 44., "transcript hidden");
    if stage == Stage::Keyboard {
        assert!(message.isFirstResponder());
        assert!(message.bounds().size.height >= 37.);
        assert!(message.bounds().size.width >= 120.);
        let selection = message.selectedTextRange().expect("keyboard caret");
        let caret = message.caretRectForPosition(&selection.end());
        let offset = message.contentOffset().y;
        let height = message.bounds().size.height;
        let y = caret.origin.y - offset;
        println!(
            "PEEL_INLINE y={y} h={} editor_h={height} offset={offset}",
            caret.size.height
        );
        assert!(
            height >= caret.size.height && y >= -1. && y + caret.size.height <= height + 1.,
            "The landscape composer clips the active draft line"
        );
    }
    let keyboard = root.keyboardLayoutGuide().layoutFrame();
    if keyboard.size.height > 0. && keyboard.origin.y > 0. {
        assert!(control(root, "send")?.frame().origin.y + 44. <= keyboard.origin.y);
    }
    assert!(history.frame().origin.y + history.frame().size.height <= message.frame().origin.y);
    assert!(control(root, "send")?.frame().origin.y + 44. <= size_now.height);
    match stage {
        Stage::Thread if std::env::args().any(|arg| arg == "--rotate") => {
            advance(Stage::Landscape);
            rotate(root, UIInterfaceOrientationMask::Landscape);
        }
        Stage::Landscape => {
            advance(Stage::Keyboard);
            assert!(message.becomeFirstResponder());
        }
        Stage::Keyboard => {
            assert!(message.resignFirstResponder());
            advance(Stage::Restored);
            rotate(root, UIInterfaceOrientationMask::Portrait);
        }
        Stage::Thread | Stage::Restored => {
            advance(Stage::Options);
            let activated = control(root, "thread-options")?.accessibilityActivate(mtm);
            println!("PEEL_ACTIVATED {activated}");
            if !activated {
                press(root, "thread-options");
            }
        }
        Stage::Closed => {
            let activate = |prefix: &str| {
                let children = history
                    .accessibilityElements(mtm)
                    .expect("actions")
                    .to_vec();
                let button = children
                    .iter()
                    .filter_map(|child| child.downcast_ref::<UIButton>())
                    .find(|button| {
                        button
                            .accessibilityLabel(mtm)
                            .is_some_and(|label| label.to_string().starts_with(prefix))
                    })
                    .expect("message action");
                assert!(button.isAccessibilityElement(mtm));
                button.sendActionsForControlEvents(UIControlEvents::TouchUpInside);
            };
            activate("Bruhs, The new guide");
            advance(Stage::Quoted);
            activate("Quote message");
        }
        _ => unreachable!(),
    }
    None
}
