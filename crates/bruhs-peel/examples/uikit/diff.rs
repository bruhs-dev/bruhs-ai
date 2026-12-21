use super::ios::{control, press, read_only};
use bruhs_models::mobile::{MobileScope, MobileTextPage};
use bruhs_peel::companion::pages::{Connection, Data, Request, TextSource};
use objc2_foundation::MainThreadMarker;
use objc2_ui_kit::*;
use std::sync::Arc;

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
    if control(root, "history").is_some() {
        press(root, "view-diff");
        return None;
    }
    let mtm = MainThreadMarker::new().unwrap();
    let totals = control(root, "diff-totals")?.downcast::<UILabel>().unwrap();
    assert_eq!(totals.text().unwrap().to_string(), "On this page  +2  −1");
    assert_eq!(
        totals.accessibilityLabel(mtm).unwrap().to_string(),
        "On this page, 2 added, 1 removed"
    );
    assert!(totals.bounds().size.width >= totals.intrinsicContentSize().width);
    let copy = control(root, "copy-diff")
        .unwrap()
        .downcast::<UIButton>()
        .unwrap();
    assert_eq!(
        copy.accessibilityLabel(mtm).unwrap().to_string(),
        "Copy diff page"
    );
    assert!(copy.currentImage().is_some());
    assert!(copy.bounds().size.width >= 44. && copy.bounds().size.height >= 44.);
    assert_eq!(
        &*root.hitTest_withEvent(copy.center(), None).unwrap(),
        copy.as_ref() as &UIView
    );
    let patch = control(root, "diff")
        .unwrap()
        .downcast::<UITextView>()
        .unwrap();
    let body = patch.text().to_string();
    assert!(
        body.contains("trees.txt") && body.contains("+cherry") && !body.contains("On this page")
    );
    Some("paired-diff")
}
