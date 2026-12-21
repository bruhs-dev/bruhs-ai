use super::ios::{control, press, read_only};
use bruhs_models::mobile::{MobileScope, MobileTextPage};
use bruhs_peel::companion::pages::{Connection, Data, Request, TextSource};
use objc2_foundation::MainThreadMarker;
use objc2_ui_kit::*;
use std::{
    cell::Cell,
    sync::Arc,
    time::{Duration, Instant},
};

thread_local! {
    static START:Cell<Option<Instant>>=const{Cell::new(None)};
    static COPIED:Cell<Option<Instant>>=const{Cell::new(None)};
}

const PATCH: &str = "diff --git a/trees.txt b/trees.txt\n--- a/trees.txt\n+++ b/trees.txt\n@@ -1 +1,2 @@\n-apple\n+cherry\n+plum\n";

pub(super) fn connection() -> Connection {
    let mut host = read_only();
    host.device.scopes.insert(MobileScope::Diff);
    host.read = Arc::new(|request| {
        assert!(matches!(
            request,
            Request::Text {
                source: TextSource::Diff,
                offset: 0,
                ..
            }
        ));
        Ok(Data::Text(MobileTextPage {
            revision: "orchard".into(),
            text: PATCH.into(),
            offset: 0,
            next_offset: None,
            source_truncated: false,
        }))
    });
    host
}

pub(super) fn check(root: &UIView) -> Option<&'static str> {
    let capture = std::env::args().any(|arg| arg == "--capture-diff");
    if control(root, "directory").is_some() {
        if capture {
            let table = control(root, "results")?
                .downcast::<UITableView>()
                .expect("threads");
            super::ios::select_first(&table);
        } else {
            super::ios::check_directory(root);
        }
        return None;
    }
    if control(root, "history").is_some() {
        press(root, "view-diff");
        return None;
    }
    let mtm = MainThreadMarker::new().expect("UIKit thread");
    let totals = control(root, "diff-totals")?
        .downcast::<UILabel>()
        .expect("diff totals label");
    if capture {
        if let Some(start) = START.get() {
            if start.elapsed() < Duration::from_secs(4) {
                return None;
            }
        } else {
            println!(
                "DIFF_READY title={:?} totals={:?} body={:?}",
                control(root, "changes-title")?.frame(),
                totals.frame(),
                control(root, "diff")?.frame()
            );
            START.set(Some(Instant::now()));
            return None;
        }
    }
    if COPIED
        .get()
        .is_some_and(|start| start.elapsed() < Duration::from_millis(1800))
    {
        return None;
    }
    for (key, visible, spoken) in [
        ("diff-totals", "On this page", "On this page"),
        ("diff-added", "+2", "2 added"),
        ("diff-removed", "−1", "1 removed"),
    ] {
        let value = control(root, key)?
            .downcast::<UILabel>()
            .expect("diff label");
        assert_eq!(
            value
                .text()
                .expect("visible diff totals")
                .to_string()
                .replace('\n', " "),
            visible
        );
        assert_eq!(
            value
                .accessibilityLabel(mtm)
                .expect("spoken diff totals")
                .to_string(),
            spoken
        );
        assert!(value.isAccessibilityElement(mtm));
        let needed = value.intrinsicContentSize();
        let size = value.bounds().size;
        assert!(
            size.width >= needed.width && size.height >= needed.height,
            "{key} {size:?} needs {needed:?}"
        );
    }
    let copy = control(root, "copy-diff")
        .expect("copy diff control")
        .downcast::<UIButton>()
        .expect("copy diff button");
    assert_eq!(
        copy.accessibilityLabel(mtm)
            .expect("copy diff label")
            .to_string(),
        "Copy diff page"
    );
    let image = copy.currentImage().expect("copy glyph");
    let title = control(root, "changes-title")?
        .downcast::<UILabel>()
        .expect("changes title");
    let face = title.font().expect("title font");
    // SAFETY: These read-only metrics belong to UIKit objects on the main thread.
    let (font, icon) = unsafe { (face.pointSize(), image.size().width) };
    println!(
        "DIFF_TYPE scale={} font={font} icon={icon} header_h={} note_h={}",
        peel::ios_text_scale(),
        title.bounds().size.height,
        totals.bounds().size.height
    );
    if peel::ios_text_scale() >= 2. {
        assert!(font >= 34., "diff title capped below the requested scale");
        assert!(icon >= 32., "diff copy glyph ignored Dynamic Type");
        assert!(title.bounds().size.height >= 60.);
    }
    assert!(copy.bounds().size.width >= 44. && copy.bounds().size.height >= 44.);
    assert_eq!(
        &*root
            .hitTest_withEvent(copy.center(), None)
            .expect("copy diff hit target"),
        copy.as_ref() as &UIView
    );
    let patch = control(root, "diff")
        .expect("diff control")
        .downcast::<UITextView>()
        .expect("diff text view");
    let body = patch.text().to_string();
    let icon = patch
        .subviews()
        .iter()
        .filter_map(|v| v.downcast::<UIImageView>().ok())
        .any(|v| v.image().is_some() && v.bounds().size.width == 16.);
    assert!(icon, "missing file icon");
    let frame = patch.bounds().size;
    let fitted = patch.sizeThatFits(frame).height.ceil();
    assert_eq!(frame.height, fitted, "diff did not fit its content");
    println!(
        "DIFF_BODY frame={:?} icon={icon}, text={body:?}",
        patch.frame()
    );
    assert_eq!(
        body,
        "trees.txt\n@@ -1 +1,2 @@\n1\t-apple\n1\t+cherry\n2\t+plum"
    );

    if COPIED.get().is_none() {
        let first = patch.beginningOfDocument();
        let end = patch
            .positionFromPosition_offset(&first, 9)
            .expect("end of filename");
        let name = patch
            .textRangeFromPosition_toPosition(&first, &end)
            .expect("filename range");
        patch.setSelectedTextRange(Some(&name));
        let selected = || {
            patch
                .selectedTextRange()
                .and_then(|r| patch.textInRange(&r))
                .expect("selected filename")
                .to_string()
        };
        assert_eq!(selected(), "trees.txt");
        let board = UIPasteboard::pasteboardWithUniqueName();
        peel::set_test_pasteboard(Some(board.clone()));
        copy.sendActionsForControlEvents(UIControlEvents::TouchUpInside);
        peel::set_test_pasteboard(None);
        // SAFETY: This is the private board created for this test on the UIKit main thread.
        let copied = unsafe {
            let text = board.string().expect("copied page").to_string();
            UIPasteboard::removePasteboardWithName(&board.name());
            text
        };
        assert_eq!(copied, PATCH);
        assert_eq!(selected(), "trees.txt");
        assert_eq!(
            copy.accessibilityLabel(mtm)
                .expect("copy feedback")
                .to_string(),
            "Copied diff page"
        );
        COPIED.set(Some(Instant::now()));
        return None;
    }
    println!("DIFF_COPY matched=true expired=true");
    Some("paired-diff")
}
