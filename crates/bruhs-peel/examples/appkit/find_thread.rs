use super::mac::{
    control, draft, enter, find_control, save_window, schedule_driver, send_key, shortcut,
    test_window,
};
use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{NSEventModifierFlags as Mod, NSTableView, NSTextField, NSTextView};
use std::{path::PathBuf, time::Duration};

fn check_outline(window: &objc2_app_kit::NSWindow, open: bool) {
    let view = control(window, "reply")
        .downcast::<NSTextView>()
        .expect("reply");
    let bounds = view.visibleRect();
    let image = view
        .bitmapImageRepForCachingDisplayInRect(bounds)
        .expect("transcript bitmap");
    view.cacheDisplayInRect_toBitmapImageRep(bounds, &image);
    let width = image.pixelsWide();
    let height = image.pixelsHigh();
    let pad = 6;
    for left in [0, width - pad] {
        let edge: Vec<_> = (0..height)
            .filter(|y| {
                (left..left + pad).any(|x| {
                    image.colorAtX_y(x, *y).is_some_and(|c| {
                        c.redComponent() > 0.66 && c.redComponent() - c.blueComponent() > 0.35
                    })
                })
            })
            .collect();
        if open {
            let pixels =
                edge.last().expect("last edge pixel") - edge.first().expect("first edge pixel") + 1;
            use bruhs_models::num::ToFloatLossy;
            let points = pixels.to_f64_lossy() * bounds.size.height / height.to_f64_lossy();
            println!("Matched message edge {left} measured {points:.1} pt");
            assert!(
                (99.0..=109.0).contains(&points),
                "Find outline does not cover the message footer"
            );
        } else {
            assert!(edge.is_empty(), "Find outline remained after dismissal");
        }
    }
}

fn drive(step: u8, folder: PathBuf) {
    let w = test_window();
    let field = |key| {
        control(&w, key)
            .downcast::<NSTextField>()
            .expect("Find field")
            .stringValue()
            .to_string()
    };
    let switch = |down| {
        let table = control(&w, "threads")
            .downcast::<NSTableView>()
            .expect("thread list");
        assert!(w.makeFirstResponder(Some(&table)));
        if down {
            send_key(&w, "\u{f701}", 125, Mod::empty());
        } else {
            send_key(&w, "\u{f700}", 126, Mod::empty());
        }
        enter(&w);
    };
    let message = || {
        control(&w, "reply")
            .downcast::<NSTextView>()
            .expect("conversation")
            .string()
            .to_string()
    };
    let keep = objc2_foundation::NSRange::new(0, 7);
    let selection = || {
        control(&w, "reply")
            .downcast::<NSTextView>()
            .expect("conversation")
            .selectedRange()
    };
    match step {
        0 => {
            assert!(message().contains("Orchard one"));
            assert!(w.makeFirstResponder(Some(&draft(&w))));
            send_key(&w, "Keep my draft", 40, Mod::empty());
            assert!(shortcut(&w, "f", 3, false));
        }
        1 => send_key(&w, "apple", 0, Mod::empty()),
        2 => {
            assert_eq!(field("thread-find-count"), "1 of 2");
            enter(&w);
        }
        3 => {
            assert_eq!(field("thread-find-count"), "2 of 2");
            save_window(&w, &folder.join("first.png"));
            assert_eq!(
                selection().length,
                0,
                "Find took over the transcript selection"
            );
            switch(true);
        }
        4 => {
            save_window(&w, &folder.join("second.png"));
            assert!(message().contains("Orchard two"), "{}", message());
            assert!(
                find_control(&w, "thread-find").is_none(),
                "Find followed a different conversation"
            );
            assert!(shortcut(&w, "f", 3, false));
        }
        5 => {
            assert_eq!(field("thread-find"), "");
            send_key(&w, "orange", 31, Mod::empty());
        }
        6 => {
            assert_eq!(field("thread-find-count"), "1 of 1");
            save_window(&w, &folder.join("second-search.png"));
            switch(false);
        }
        7 => {
            assert!(message().contains("Orchard one"));
            assert_eq!(field("thread-find"), "apple");
            assert_eq!(field("thread-find-count"), "2 of 2");
            save_window(&w, &folder.join("restored.png"));
            check_outline(&w, true);
            assert_eq!(selection().length, 0);
            assert!(shortcut(&w, "f", 3, false));
        }
        8 => {
            control(&w, "reply")
                .downcast::<NSTextView>()
                .expect("transcript")
                .setSelectedRange(keep);
            assert_eq!(selection(), keep);
            send_key(&w, "\r", 36, Mod::Shift);
        }
        9 => {
            assert_eq!(selection(), keep, "Find replaced a manual selection");
            assert_eq!(field("thread-find-count"), "1 of 2");
            send_key(&w, "\u{1b}", 53, Mod::empty());
        }
        _ => {
            assert!(find_control(&w, "thread-find").is_none());
            assert_eq!(selection(), keep, "Closing Find cleared the selection");
            let composer = draft(&w);
            assert!(w.firstResponder().as_deref() == Some(&*composer));
            assert_eq!(composer.string().to_string(), "Keep my draft");
            save_window(&w, &folder.join("closed.png"));
            check_outline(&w, false);
            println!("AppKit per-thread Find and focus passed");
            std::process::exit(0);
        }
    }
    let next = DispatchTime::try_from(Duration::from_millis(160)).expect("next action");
    DispatchQueue::main()
        .after(next, move || drive(step + 1, folder))
        .expect("Find action");
}

pub fn run(folder: PathBuf) -> std::io::Result<()> {
    std::fs::create_dir_all(&folder)?;
    let tmp = bruhs_os::temp::tempdir()?;
    let store = tmp.path().join("desktop-state.json");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock")
        .as_millis();
    let mut rows = vec![];
    for (id, title, day, stamp) in [
        ("one", "Orchard one", "Friday", now),
        ("two", "Orchard two", "Saturday", now - 1000),
    ] {
        rows.push(serde_json::json!({"id":id,"project_name":"","title":title,"model_id":"claude-sonnet-4-6","updated_at_ms":stamp,
        "messages":[{"role":"user","content":format!("{title} · {day}")},{"role":"assistant","content":"🍊 Apple harvest\n\nCheck the apple trees by the orange grove."}]}));
    }
    std::fs::write(
        &store,
        serde_json::to_vec(&serde_json::json!({"active_thread_id":"one","threads":rows}))?,
    )?;
    let services = DesktopServices::from(FileStore::new(|_, _| Err("no uploads"), |_| false))
        .with_live_store(store);
    let model = desktop_with_files(
        Some(tmp.path()),
        None,
        "claude-sonnet-4-6".into(),
        |_| panic!("unexpected catalog request"),
        None,
        services,
        |_| panic!("unexpected submission"),
    )?;
    schedule_driver(true, move || drive(0, folder));
    peel::run("Peel checks", 1180, 780, model)
}
