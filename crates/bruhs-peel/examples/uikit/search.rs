use crate::ios::{control, press};
use objc2::MainThreadOnly;
use objc2_foundation::NSString;
use objc2_ui_kit::*;
use std::{
    cell::Cell,
    time::{Duration, Instant},
};

pub(super) fn check(root: &UIView) -> Option<&'static str> {
    thread_local! {
        static STAGE: Cell<usize> = const {Cell::new(0)};
        static START: Cell<Option<Instant>> = const {Cell::new(None)};
    }
    let stage = STAGE.get();
    if stage == 0 {
        control(root, "search-inbox")?;
        press(root, "search-inbox");
        STAGE.set(1);
        return None;
    }
    let field = control(root, "search")
        .expect("search")
        .downcast::<UITextField>()
        .expect("search field");
    if std::env::args().any(|v| v == "--capture-search") {
        if let Some(time) = START.get() {
            if time.elapsed() < Duration::from_millis(1900) {
                return None;
            }
        } else {
            let name = ["search", "match", "miss", "search-projects"][stage - 1];
            println!(
                "SEARCH_READY {name} field={:?} focused={}",
                field.frame(),
                field.isFirstResponder()
            );
            START.set(Some(Instant::now()));
            return None;
        }
    }
    let update = |query| {
        field.setText(Some(&NSString::from_str(query)));
        field.sendActionsForControlEvents(UIControlEvents::EditingChanged);
    };
    let count = || {
        control(root, "results")
            .expect("search results")
            .downcast::<UITableView>()
            .expect("results list")
            .numberOfRowsInSection(0)
    };
    match stage {
        1 => {
            assert!(field.isFirstResponder());
            assert_eq!(count(), 2);
            update("Check");
        }
        2 => {
            assert_eq!(count(), 1);
            let face = field.font().expect("search font");
            // SAFETY: The main-thread field owns the live font during this read.
            let point_size = unsafe { face.pointSize() };
            println!(
                "SEARCH_TYPE scale={} font={point_size}",
                peel::ios_text_scale()
            );
            if peel::ios_text_scale() >= 2. {
                assert_eq!(point_size, 24.);
            } else if peel::ios_text_scale() == 1. {
                assert_eq!(point_size, 16.);
            }
            assert!(field.bounds().size.width >= 80. && field.bounds().size.height >= 44.);
            assert_eq!(
                field
                    .accessibilityLabel(root.mtm())
                    .expect("search label")
                    .to_string(),
                "Search threads or projects"
            );
            assert!(control(root, "search-icon")
                .expect("search icon")
                .downcast::<UIImageView>()
                .expect("image")
                .image()
                .is_some());
            for (id, label) in [
                ("cancel-search", "Cancel search"),
                ("clear-search", "Clear search"),
            ] {
                let button = control(root, id).expect("search action");
                assert_eq!(
                    button
                        .accessibilityLabel(root.mtm())
                        .expect("search label")
                        .to_string(),
                    label
                );
                assert!(button.bounds().size.width >= 44. && button.bounds().size.height >= 44.);
                assert!(
                    root.hitTest_withEvent(button.center(), None)
                        .is_some_and(|view| view.isDescendantOfView(&button)),
                    "{id} is unreachable"
                );
            }
            update("orchard");
        }
        3 => {
            let empty = control(root, "empty")
                .expect("empty search message")
                .downcast::<UILabel>()
                .expect("empty result");
            assert_eq!(
                empty.text().expect("empty search message").to_string(),
                "No matching threads."
            );
            assert_eq!(empty.textAlignment(), NSTextAlignment::Center);
            let size = empty.bounds().size;
            let mut proposal = size;
            proposal.height = f64::MAX;
            let needed = empty.sizeThatFits(proposal);
            assert!(size.height >= needed.height, "empty result message clipped");
            update("Check");
            press(root, "filter");
        }
        _ => {
            assert!(control(root, "project-list").is_some());
            assert!(
                !field.isFirstResponder(),
                "opening projects kept the search keyboard open"
            );
            assert_eq!(field.text().expect("search query").to_string(), "Check");
            press(root, "filter");
            assert_eq!(count(), 1);
            press(root, "clear-search");
            assert!(field.isFirstResponder());
            assert_eq!(count(), 2);
            press(root, "cancel-search");
            assert!(control(root, "search").is_none());
            return Some("paired-search");
        }
    }
    STAGE.set(stage + 1);
    START.set(None);
    None
}
