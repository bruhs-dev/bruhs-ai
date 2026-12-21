use super::*;
use bruhs_models::{mobile::MobileScope, EpochMs};
use bruhs_peel::companion::pages::Drafts;
use objc2_foundation::{NSIndexPath, NSString};

const FIRST: &str = "Garden notes";
const FAILED: &str = "Garden notes 🍊";
const SECOND: &str = "Release plan";
const EDITED: &str = "Release plan 東京";
const SAVED: &str = "Garden notes 🍊!";
static WRITES: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static STEP: Cell<u8> = const { Cell::new(0) };
    static OLD: RefCell<Option<Retained<UITextView>>> = const { RefCell::new(None) };
    static START: Cell<Option<Instant>> = const { Cell::new(None) };
}

pub(super) fn enabled() -> bool {
    std::env::args().any(|a| a == "--switch-drafts")
}

pub(super) fn catalog() -> Catalog {
    let mut threads = crate::catalog::threads().split_off(3);
    threads[0].updated_at_ms = EpochMs::now().as_millis().saturating_sub(180_000);
    threads[1].updated_at_ms = threads[0].updated_at_ms.saturating_sub(60_000);
    threads[1].state = MobileThreadState::Idle;
    let mut conn = read_only();
    conn.device.scopes.insert(MobileScope::Prompt);
    conn.save_pin = Some(Arc::new(|_, _| panic!("unexpected pin")));
    conn.device_inputs = Some(bruhs_peel::companion::media::Device {
        document: || panic!("unexpected file request"),
        permission: || panic!("unexpected permission request"),
        record: || panic!("unexpected recording"),
    });
    conn.submit = Some(Arc::new(|_| panic!("draft probe must never send")));
    conn.drafts = Some(Drafts {
        values: [
            ("phone-3".into(), FIRST.into()),
            ("phone-4".into(), SECOND.into()),
        ]
        .into(),
        save: Arc::new(|id, value| {
            WRITES.fetch_add(1, Ordering::SeqCst);
            match (id, value) {
                ("phone-3", FAILED) => Err(Failure::Storage),
                ("phone-4", EDITED) | ("phone-3", SAVED) => Ok(()),
                _ => panic!("a detached editor reached the draft writer"),
            }
        }),
    });
    Catalog::new(threads.clone(), Default::default(), move |id, before| {
        assert!(before.is_none());
        let thread = threads.iter().find(|t| t.id == id).expect("fixture thread");
        Ok(crate::catalog::history(thread.clone()))
    })
    .with_connection(conn)
}

fn table(root: &UIView, key: &str) -> Option<Retained<UITableView>> {
    let list = control(root, key)?
        .downcast::<UITableView>()
        .expect("thread list");
    list.layoutIfNeeded();
    assert_eq!(list.numberOfRowsInSection(0), 2);
    for (i, title, status) in [
        (0, "Update the guide", "Needs an answer"),
        (1, "Prepare release", "Done"),
    ] {
        let row = list.cellForRowAtIndexPath(&NSIndexPath::indexPathForRow_inSection(i, 0))?;
        let name = row
            .accessibilityLabel(root.mtm())
            .expect("thread name")
            .to_string();
        assert!(
            name.contains(title) && name.contains(status) && name.contains("draft"),
            "{name}"
        );
        assert!(!name.contains(FIRST) && !name.contains(SECOND));
    }
    Some(list)
}

fn switch(root: &UIView, index: isize) {
    START.set(Some(Instant::now()));
    let list = if let Some(sidebar) = table(root, "thread-sidebar") {
        let selected = sidebar.indexPathForSelectedRow().expect("selected thread");
        assert_eq!(selected.row(), 1 - index);
        sidebar
    } else {
        if control(root, "message").is_some() {
            press(root, "back");
        }
        table(root, "results").expect("directory rows")
    };
    let path = NSIndexPath::indexPathForRow_inSection(index, 0);
    list.delegate()
        .expect("delegate")
        .tableView_didSelectRowAtIndexPath(&list, &path);
}

fn append(editor: &UITextView, text: &str) {
    assert!(editor.becomeFirstResponder());
    let end = editor.endOfDocument();
    let caret = editor
        .textRangeFromPosition_toPosition(&end, &end)
        .expect("insertion point");
    editor.setSelectedTextRange(Some(&caret));
    editor.insertText(&NSString::from_str(text));
    assert!(editor.resignFirstResponder());
}

fn late_edit() {
    OLD.with_borrow(|old| {
        let editor = old.as_ref().expect("retained first editor");
        assert!(editor.window().is_none());
        editor.setText(Some(&NSString::from_str("stale")));
        editor
            .delegate()
            .expect("retained delegate")
            .textViewDidChange(editor);
    });
}

pub(super) fn check(root: &UIView) -> Option<&'static str> {
    let stage = STEP.get();
    if stage == 0 || stage == 7 {
        table(root, "results")?;
        if stage == 7 {
            if review::hold_at("directory") {
                return None;
            }
            assert_eq!(WRITES.load(Ordering::SeqCst), 3);
            println!("DRAFT_RESULT writes=3 interrupted=true failed=true recovered=true late_rejected=true");
            return Some("paired-switch-drafts");
        }
        STEP.set(1);
        switch(root, 0);
        return None;
    }
    let editor = control(root, "message")?
        .downcast::<UITextView>()
        .expect("composer");
    let send = control(root, "send")?.downcast::<UIButton>().expect("send");
    if let Some(start) = START.take() {
        println!(
            "DRAFT_MARKER {stage} elapsed_us={} sidebar={}",
            start.elapsed().as_micros(),
            control(root, "thread-sidebar").is_some()
        );
    }
    match stage {
        1 => {
            assert_eq!(editor.text().to_string(), FIRST);
            OLD.replace(Some(editor.clone()));
            STEP.set(2);
            append(&editor, " 🍊");
        }
        2 | 5 => {
            assert_eq!(editor.text().to_string(), FAILED);
            assert!(!send.isEnabled());
            let font = review::verify_notice(root, "draft-mode", "Couldn’t save this draft.");
            if stage == 2 {
                if review::hold_at("failed") {
                    return None;
                }
                println!("DRAFT_NOTICE font={font}");
                STEP.set(3);
                switch(root, 1);
            } else {
                STEP.set(6);
                late_edit();
                append(&editor, "!");
            }
        }
        3 => {
            assert_eq!(editor.text().to_string(), SECOND);
            assert!(control(root, "draft-mode").is_none());
            if review::hold_at("other") {
                return None;
            }
            STEP.set(4);
            late_edit();
            assert_eq!(WRITES.load(Ordering::SeqCst), 1);
            append(&editor, " 東京");
            let scene = root.window()?.windowScene()?;
            let delegate = scene.delegate()?;
            delegate.sceneWillResignActive(&scene);
            delegate.sceneDidBecomeActive(&scene);
        }
        4 => {
            assert_eq!(editor.text().to_string(), EDITED);
            assert_eq!(WRITES.load(Ordering::SeqCst), 2);
            STEP.set(5);
            switch(root, 0);
        }
        6 => {
            assert_eq!(editor.text().to_string(), SAVED);
            assert!(control(root, "draft-mode").is_none());
            if !send.isEnabled() || review::hold_at("recovered") {
                return None;
            }
            STEP.set(7);
            press(root, "back");
        }
        _ => unreachable!(),
    }
    None
}
