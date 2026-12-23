use super::{check_state, row, visible_label};
use crate::ios::{control, press};
use bruhs_models::mobile::{MobileThread, MobileThreadState, MobileTurn};
use objc2::{rc::Retained, MainThreadOnly};
use objc2_foundation::NSIndexPath;
use objc2_ui_kit::*;
use std::{
    cell::Cell,
    time::{Duration, Instant},
};

pub(crate) fn enabled() -> bool {
    std::env::args().any(|v| v == "--paired-working")
}

pub(crate) fn append(entries: &mut Vec<MobileThread>) {
    for (id, title, minutes) in [
        ("run1", "Prepare release", 5),
        ("run2", "Build preview", 6),
        ("run3", "Verify exports", 7),
    ] {
        let mut run = entries[0].clone();
        run.id = id.into();
        run.title = title.into();
        run.state = MobileThreadState::Running;
        run.updated_at_ms = bruhs_models::EpochMs::now()
            .as_millis()
            .saturating_sub(minutes * 60_000);
        run.last_turn = Some(MobileTurn::Running {
            started_at_ms: run.updated_at_ms,
        });
        entries.push(run);
    }
}

fn table(root: &UIView, key: &str) -> Retained<UITableView> {
    control(root, key)
        .expect("visible list")
        .downcast::<UITableView>()
        .expect("table")
}

fn select(list: &UITableView, index: isize) {
    let path = NSIndexPath::indexPathForRow_inSection(index, 0);
    list.delegate()
        .expect("table delegate")
        .tableView_didSelectRowAtIndexPath(list, &path);
}

fn toggle(root: &UIView, combined: bool, expanded: bool) {
    if combined {
        let list = table(root, "results");
        let header = row(&list, 2);
        check_state(&header, Some(expanded));
        assert_eq!(
            header
                .accessibilityLabel(root.mtm())
                .expect("working count")
                .to_string(),
            "Working, 3"
        );
        visible_label(&header, "Working");
        visible_label(&header, "3");
        select(&list, 2);
    } else {
        let button = control(root, "working-toggle").expect("working toggle");
        assert_eq!(
            button
                .accessibilityLabel(root.mtm())
                .expect("working count")
                .to_string(),
            "Working, 3"
        );
        press(root, "working-toggle");
    }
}

fn check_last(root: &UIView, threads: &UITableView, last: isize) {
    let cell = row(threads, last);
    visible_label(&cell, "Verify exports");
    visible_label(&cell, "Working 7m");
    let point = threads.convertPoint_toView(cell.center(), Some(root));
    assert!(
        root.hitTest_withEvent(point, None)
            .is_some_and(|view| view.isDescendantOfView(&cell)),
        "last working row unreachable"
    );
}

fn bottom(list: &UITableView) {
    list.layoutIfNeeded();
    let mut offset = list.contentOffset();
    offset.y = (list.contentSize().height - list.bounds().size.height).max(0.);
    list.setContentOffset(offset);
    list.layoutIfNeeded();
}

pub(super) fn check(root: &UIView) -> Option<&'static str> {
    thread_local! {
        static STAGE: Cell<usize> = const { Cell::new(0) };
        static START: Cell<Option<Instant>> = const { Cell::new(None) };
    }
    let stage = STAGE.get();
    if stage == 3 {
        let title = control(root, "title")?
            .downcast::<UILabel>()
            .expect("thread heading");
        assert_eq!(
            title.text().expect("thread title").to_string(),
            "Verify exports"
        );
        press(root, "back");
        STAGE.set(4);
        return None;
    }
    control(root, "results")?;
    let results = table(root, "results");
    let combined = control(root, "working-toggle").is_none();
    if stage < 3 && std::env::args().any(|v| v == "--capture-working") {
        if let Some(time) = START.get() {
            if time.elapsed() < Duration::from_millis(1800) {
                return None;
            }
        } else {
            let name = ["working", "working-tail", "working-closed"][stage];
            println!(
                "WORKING_READY {name} combined={combined} recent_h={} count={} offset={}",
                results.bounds().size.height,
                results.numberOfRowsInSection(0),
                results.contentOffset().y
            );
            START.set(Some(Instant::now()));
            return None;
        }
    }
    let active = if combined { "results" } else { "working" };
    let last = if combined { 5 } else { 2 };
    match stage {
        0 => {
            let threads = table(root, active);
            assert_eq!(threads.numberOfRowsInSection(0), last + 1);
            bottom(&threads);
        }
        1 => {
            let threads = table(root, active);
            check_last(root, &threads, last);
            toggle(root, combined, true);
        }
        2 => {
            assert_eq!(
                combined,
                peel::ios_text_scale() >= 1.5,
                "large type splits recent and working into competing scroll views"
            );
            assert!(control(root, "working").is_none());
            assert_eq!(
                results.numberOfRowsInSection(0),
                if combined { 3 } else { 2 }
            );
            toggle(root, combined, false);
            let threads = table(root, active);
            bottom(&threads);
            select(&threads, last);
        }
        _ => {
            assert_eq!(
                table(root, active)
                    .indexPathForSelectedRow()
                    .expect("restored thread")
                    .row(),
                last
            );
            check_last(root, &table(root, active), last);
            press(root, "search-inbox");
            assert_eq!(table(root, "results").numberOfRowsInSection(0), 5);
            assert!(control(root, "working-toggle").is_none());
            assert!(control(root, "working").is_none());
            press(root, "cancel-search");
            return Some("paired-working");
        }
    }
    STAGE.set(stage + 1);
    START.set(None);
    None
}
