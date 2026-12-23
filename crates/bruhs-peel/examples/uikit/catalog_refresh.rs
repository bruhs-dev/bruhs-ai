use super::*;
use bruhs_models::mobile::MobileScope;
use bruhs_peel::companion::{pages::Drafts, paired::Catalog};
use std::{
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};

const DRAFT: &str = "Keep my café directions 🍊";
static UPDATED: AtomicBool = AtomicBool::new(false);
static READS: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn enabled() -> bool {
    std::env::args().any(|arg| arg == "--catalog-refresh")
}

pub(crate) fn catalog() -> Catalog {
    let mut first = crate::catalog::threads().remove(3);
    first.needs_answer = false;
    first.updated_at_ms = bruhs_models::EpochMs::now()
        .as_millis()
        .saturating_sub(180_000);
    let mut next = first.clone();
    next.id = "next".into();
    next.title = "Check the map".into();
    next.updated_at_ms -= 60_000;
    let mut conn = crate::ios::read_only();
    conn.device.scopes.insert(MobileScope::Prompt);
    conn.submit = Some(Arc::new(|_| panic!("refresh cannot submit a prompt")));
    conn.drafts = Some(Drafts {
        values: [("next".to_owned(), DRAFT.to_owned())].into(),
        save: Arc::new(|_, _| panic!("refresh cannot overwrite the draft")),
    });
    let mut newest = first.clone();
    newest.id = "newest".into();
    newest.title = "New path".into();
    newest.updated_at_ms += 120_000;
    let mut photos = first.clone();
    photos.id = "photos".into();
    photos.title = "Trail photos".into();
    photos.updated_at_ms += 60_000;
    let fresh = vec![next.clone(), newest, photos];
    let initial = vec![first, next.clone()];
    let mut catalog = Catalog::new(initial.clone(), Default::default(), move |id, _| {
        assert_eq!(id, "next", "refresh opened a different conversation");
        Ok(crate::catalog::history(next.clone()))
    })
    .with_connection(conn);
    catalog.set_directory_reader(move |_| {
        if UPDATED.load(Ordering::Acquire) {
            READS.fetch_add(1, Ordering::AcqRel);
            Ok(fresh.clone())
        } else {
            Ok(initial.clone())
        }
    });
    catalog
}

fn field(root: &UIView) -> Retained<UITextField> {
    control(root, "search")
        .expect("query")
        .downcast::<UITextField>()
        .expect("field")
}

fn selection_color(list: &UITableView, index: isize) -> Retained<UIColor> {
    let cell = super::super::row(list, index);
    let selection = cell
        .selectedBackgroundView()
        .expect("selected search result background");
    let color = selection
        .backgroundColor()
        .expect("selected background color");
    println!(
        "SEARCH_SELECTION row={index} tag={} attached={} visible={} fill={color:?}",
        selection.tag(),
        selection.superview().is_some(),
        !selection.isHidden()
    );
    color
}

pub(crate) fn check(root: &UIView) -> Option<&'static str> {
    thread_local! {
        static FILL: std::cell::RefCell<Option<Retained<UIColor>>> = const {std::cell::RefCell::new(None)};
        static STEP: Cell<u8> = const {Cell::new(0)};
        static TIME: Cell<Option<Instant>> = const {Cell::new(None)};
    }
    let stage = STEP.get();
    match stage {
        0 => {
            control(root, "filter")?;
            press(root, "filter");
            press(root, "projects");
            let list = table(root);
            crate::ios::select_first(&list);
            super::super::check_state(&super::super::row(&list, 0), Some(false));
            press(root, "search-inbox");
        }
        1 => {
            let query = field(root);
            query.setText(Some(&NSString::from_str("Garden")));
            query.sendActionsForControlEvents(UIControlEvents::EditingChanged);
            // SAFETY: UIKit owns this process-lifetime key input.
            route(
                &query,
                &command(&query, unsafe { UIKeyInputDownArrow }),
                false,
            );
        }
        2 => {
            if UIApplication::sharedApplication(root.mtm()).applicationState()
                != UIApplicationState::Active
            {
                return None;
            }
            let list = table(root);
            if hold_at("initial") {
                return None;
            }
            expect_visible(&list, 2);
            FILL.replace(Some(selection_color(&list, 2)));
            let scene = root.window()?.windowScene()?;
            scene
                .delegate()
                .expect("scene delegate")
                .sceneWillResignActive(&scene);
            UPDATED.store(true, Ordering::Release);
            TIME.set(Some(Instant::now()));
        }
        3 => {
            if TIME.get()?.elapsed() < Duration::from_millis(240) {
                return None;
            }
            assert_eq!(READS.load(Ordering::Acquire), 0);
            let scene = root.window()?.windowScene()?;
            TIME.set(Some(Instant::now()));
            scene
                .delegate()
                .expect("scene delegate")
                .sceneDidBecomeActive(&scene);
        }
        4 => {
            let query = field(root);
            let list = table(root);
            if list.numberOfRowsInSection(0) != 4 && TIME.get()?.elapsed() < Duration::from_secs(4)
            {
                return None;
            }
            if hold_at("updated") {
                return None;
            }
            assert_eq!(
                list.numberOfRowsInSection(0),
                4,
                "stale catalog after foreground"
            );
            assert_eq!(READS.load(Ordering::Acquire), 1);
            assert_eq!(query.text().expect("query").to_string(), "Garden");
            expect_visible(&list, 3);
            let fill = selection_color(&list, 3);
            FILL.with_borrow(|original| {
                assert_eq!(
                    Some(&fill),
                    original.as_ref(),
                    "selection changed color after reveal"
                )
            });
            let row = super::super::row(&list, 3);
            let name = row
                .accessibilityLabel(root.mtm())
                .expect("selected thread")
                .to_string();
            assert!(
                name.contains("Check the map") && name.contains("draft") && !name.contains(DRAFT)
            );
            assert!(!query
                .delegate()
                .expect("search delegate")
                .textFieldShouldReturn(&query));
        }
        5 => {
            let editor = control(root, "message")?
                .downcast::<UITextView>()
                .expect("editor");
            assert_eq!(editor.text().to_string(), DRAFT);
            press(root, "back");
        }
        6 => {
            let query = field(root);
            assert!(query.becomeFirstResponder());
            // SAFETY: UIKit owns this process-lifetime key input.
            route(&query, &command(&query, unsafe { UIKeyInputEscape }), false);
        }
        _ => {
            let list = table(root);
            assert_eq!(list.numberOfRowsInSection(0), 1);
            let group = super::super::row(&list, 0);
            super::super::check_state(&group, Some(false));
            assert_eq!(
                group
                    .accessibilityLabel(root.mtm())
                    .expect("updated group count")
                    .to_string(),
                "Garden, 3 threads"
            );
            if hold_at("collapsed") {
                return None;
            }
            println!("CATALOG_UPDATE reads=1 selected=next draft=true collapsed=true");
            return Some("catalog-refresh");
        }
    }
    STEP.set(stage + 1);
    None
}
