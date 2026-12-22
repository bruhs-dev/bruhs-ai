use super::*;

static RELEASED: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static SMALL: Cell<bool> = const { Cell::new(false) };
    static SMALL_ICON: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn polling() -> bool {
    std::env::args().any(|v| v == "--poll")
}

pub(super) fn release(frame: usize) {
    RELEASED.store(frame + 1, Ordering::SeqCst);
}

pub(super) fn poll(page: &mut MobileThreadSnapshot, read: usize) {
    assert!(read <= FRAMES.len(), "read past final reply");
    let start = Instant::now();
    while RELEASED.load(Ordering::SeqCst) < read {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "poll probe blocked"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    for frame in 0..read {
        append(page, frame);
    }
}

pub(super) fn complete() -> &'static str {
    assert!(!SMALL.get(), "snippet caption ignored Dynamic Type");
    assert!(!SMALL_ICON.get(), "transcript icons ignored Dynamic Type");
    if polling() {
        assert_eq!(READS.load(Ordering::SeqCst), FRAMES.len() + 1);
        assert!(!CLOSED.get());
        "paired-poll"
    } else {
        assert_eq!(READS.load(Ordering::SeqCst), 1);
        "paired-live"
    }
}

fn font(label: &UILabel) -> f64 {
    let face = label.font().expect("caption font");
    // SAFETY: The label retains the UIKit font on the main thread.
    unsafe { face.pointSize() }
}

pub(super) fn glyph(button: &UIButton, key: &str) {
    let image = button.currentImage().expect("action image");
    // SAFETY: UIKit retains this button image on its main thread.
    let icon = unsafe { image.size() };
    let frame = button.bounds().size;
    println!(
        "AX_ICON {key} w={} h={} button={}x{}",
        icon.width, icon.height, frame.width, frame.height
    );
    assert!(frame.width >= 44. && frame.height >= 44.);
    assert!(icon.width <= frame.width && icon.height <= frame.height);
    if peel::ios_text_scale() >= 2. && icon.width < 28. {
        SMALL_ICON.set(true);
    }
}

pub(super) fn caption(history: &UITextView, key: &str) {
    let button = control(history, key)
        .expect("code control")
        .downcast::<UIButton>()
        .expect("button");
    button.layoutIfNeeded();
    let label = button.titleLabel().expect("caption");
    let size = font(&label);
    let language = history
        .subviews()
        .to_vec()
        .into_iter()
        .filter_map(|v| v.downcast::<UILabel>().ok())
        .find(|l| {
            (l.frame().origin.y - button.frame().origin.y).abs() < 1.
                && l.text().is_some_and(|t| t.to_string() == "Rust")
        })
        .expect("language");
    let width = label.intrinsicContentSize().width;
    let available = button.bounds().size.width;
    println!(
        "AX_SNIPPET {key} title={} pt={size} language={} needed={width} width={available} h={}",
        button.currentTitle().expect("copy"),
        font(&language),
        button.bounds().size.height
    );
    assert!(button.isAccessibilityElement(history.mtm()));
    assert!(available >= 44. && button.bounds().size.height >= 44.);
    assert!(label.intrinsicContentSize().height <= button.bounds().size.height + 1.);
    assert!(language.frame().origin.x + language.bounds().size.width <= button.frame().origin.x);
    assert!(button.frame().origin.x + available <= history.bounds().size.width);
    if button.currentTitle().expect("Copy title").to_string() == "Copy" {
        assert_eq!(
            history.hitTest_withEvent(button.center(), None).as_deref(),
            Some(button.as_ref() as &UIView)
        );
    }
    let min = if peel::ios_text_scale() >= 2. {
        24.
    } else {
        14.
    };
    if size < min
        || font(&language) < min
        || width > available + 1.
        || language.intrinsicContentSize().width > language.bounds().size.width + 1.
    {
        SMALL.set(true);
    }
}

pub(super) fn preloaded(root: &UIView, history: &UITextView) -> bool {
    history.setContentOffset(Default::default());
    if review::hold_at("preloaded") {
        return true;
    }
    assert!(control(root, "message").is_none());
    for key in ["title", "status"] {
        let label = control(root, key)
            .expect("header")
            .downcast::<UILabel>()
            .expect("label");
        assert!(label.intrinsicContentSize().width <= label.bounds().size.width + 1.);
        println!(
            "AX_LABEL {key} name={} pt={} need={} width={}",
            label.text().expect("title"),
            font(&label),
            label.intrinsicContentSize().width,
            label.bounds().size.width
        );
    }
    for (key, name) in [
        ("back", "Back"),
        ("pin", "Pin"),
        ("refresh", "Refresh"),
        ("reply-access", "Read only. View connection details"),
    ] {
        let button = control(root, key)
            .expect("read-only control")
            .downcast::<UIButton>()
            .expect("button");
        assert_eq!(
            button
                .accessibilityLabel(root.mtm())
                .expect("label")
                .to_string(),
            name
        );
        assert!(button.isEnabled() && button.isAccessibilityElement(root.mtm()));
        if key != "reply-access" {
            glyph(&button, key);
        }
        let size = button.bounds().size;
        assert!(size.width >= 44. && size.height >= 44.);
        assert_eq!(
            root.hitTest_withEvent(button.center(), None).as_deref(),
            Some(button.as_ref() as &UIView)
        );
    }
    caption(history, "copy-snippet-0");
    false
}

pub(crate) fn check_list(history: &UITextView, text: &str) {
    let frame = history.frame();
    let mut phone = frame;
    phone.size.width = 380.;
    history.setFrame(phone);
    history.layoutIfNeeded();
    let point = |start: usize| {
        let units = isize::try_from(text[..start].encode_utf16().count()).expect("offset");
        let pos = history
            .positionFromPosition_offset(&history.beginningOfDocument(), units)
            .expect("word position");
        history.caretRectForPosition(&pos).origin
    };
    let caret = |word: &str| point(text.find(word).expect("word in list"));
    let first = caret("Open Settings");
    let second = caret("Select Sharing");
    let pair = caret("pair again");
    let again = caret("again.");
    let start = text.find("Keep both").expect("bullet");
    let bullet = point(start);
    let rest = text[start..]
        .match_indices(' ')
        .map(|(offset, _)| point(start + offset + 1))
        .find(|p| p.y > bullet.y + 1.)
        .expect("wrapped bullet");
    let scale = peel::ios_text_scale();
    if scale >= 1.5 {
        let numbered = text.find("Select Sharing").expect("list");
        let continuation = text[numbered..]
            .match_indices(' ')
            .map(|(i, _)| point(numbered + i + 1))
            .find(|p| p.y > second.y + 1.)
            .expect("wrapped numbered line");
        println!(
            "AX_LIST dx={} dy={} gap={}",
            continuation.x - second.x,
            continuation.y - second.y,
            second.y - first.y
        );
        assert!((continuation.x - second.x).abs() < 1.);
        assert!((continuation.y - second.y - 24. * scale).abs() < 1.);
        assert!(again.y > second.y && pair.y >= second.y);
        assert!(second.y - first.y >= 24. * scale + 3.);
    } else {
        assert!(
            (pair.y - second.y).abs() < 1.,
            "GPUI fits pair on the first line"
        );
        assert!((again.y - second.y - 24.).abs() < 1.);
        assert!((again.x - second.x).abs() < 1., "numbered continuation");
        assert!((second.y - first.y - 28.).abs() < 1., "four point list gap");
    }
    assert!((rest.x - bullet.x).abs() < 1., "bullet continuation");
    history.setFrame(frame);
    history.layoutIfNeeded();
}

pub(crate) fn retry(button: &UIButton) {
    let title = button.titleLabel().expect("retry title");
    let size = font(&title);
    let width = title.intrinsicContentSize().width;
    let available = button.bounds().size.width;
    println!("AX_RETRY pt={size} needed={width} width={available}");
    assert!(button.isAccessibilityElement(button.mtm()));
    assert!(button.bounds().size.height >= 44.);
    assert!(width <= available + 1., "retry title clipped");
    assert!(
        size >= if peel::ios_text_scale() >= 2. {
            22.
        } else {
            14.
        },
        "retry caption ignored Dynamic Type"
    );
}

pub(crate) fn code_line(history: &UITextView, copy: &UIButton, text: &str) {
    let mut point = copy.frame().origin;
    point.x = 28.;
    point.y += copy.bounds().size.height + 10. * peel::ios_text_scale();
    let pos = history.closestPositionToPoint(point).expect("code line");
    let unit = usize::try_from(
        history.offsetFromPosition_toPosition(&history.beginningOfDocument(), &pos),
    )
    .expect("visible source position");
    let index = text.find("let fruit").expect("code");
    let start = text[..index].encode_utf16().count();
    println!(
        "AX_CODE at={unit} expected={start} y={} top={}",
        point.y,
        history.contentOffset().y
    );
    assert!(
        (start..start + 18).contains(&unit),
        "copy header targets unrelated prose"
    );
}
