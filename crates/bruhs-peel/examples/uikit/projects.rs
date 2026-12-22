use super::ios::{control, press};
#[path = "answers.rs"]
mod answers;
#[path = "connections.rs"]
pub(crate) mod connections;
#[path = "keys.rs"]
pub(crate) mod keys;
#[path = "linked.rs"]
mod linked;
#[path = "models.rs"]
mod models;
#[path = "outbox.rs"]
mod outbox;
#[path = "preferences.rs"]
pub(crate) mod preferences;
#[path = "reconnect.rs"]
mod reconnect;
#[path = "search.rs"]
mod search;
#[path = "tasks.rs"]
mod tasks;
#[path = "terminal.rs"]
mod terminal;
#[path = "usage.rs"]
pub(crate) mod usage;
#[path = "working.rs"]
pub(crate) mod working;
use objc2::{rc::Retained, sel, MainThreadOnly};
use objc2_foundation::{NSIndexPath, NSObjectProtocol, NSString};
use objc2_ui_kit::*;

const DRAFT: &str = "Review Tuesday's café visit.";

fn editor(root: &UIView, key: &str) -> Retained<UITextView> {
    control(root, key)
        .expect("text control")
        .downcast::<UITextView>()
        .expect("text view")
}

fn write(root: &UIView, key: &str, label: &str) {
    let field = editor(root, key);
    assert_eq!(preferences::spoken(root, key), label);
    let pane = field
        .superview()
        .expect("editor content")
        .downcast::<UIScrollView>()
        .expect("editor scroll");
    pane.scrollRectToVisible_animated(field.frame(), false);
    assert!(field.becomeFirstResponder());
    field.insertText(&NSString::from_str(DRAFT));
}

fn keyboard(root: &UIView, key: &str) {
    let field = editor(root, key);
    assert!(field.isFirstResponder());
    assert_eq!(field.text().to_string(), DRAFT);
    let frame = field.convertRect_toView(field.bounds(), Some(root));
    let guide = root.keyboardLayoutGuide().layoutFrame();
    let marker = if key == "answer" {
        "ANSWER_EDIT"
    } else {
        "TASK_EDIT"
    };
    println!("{marker} {key} frame={frame:?} keyboard={guide:?}");
    assert!(frame.size.height >= 44.);
    if guide.size.height > 0. && guide.origin.y > 0. {
        assert!(
            frame.origin.y + frame.size.height <= guide.origin.y + 1.,
            "keyboard covered {key}"
        );
    }
    assert!(field.resignFirstResponder());
}

fn row(table: &UITableView, index: isize) -> Retained<UITableViewCell> {
    table.layoutIfNeeded();
    table
        .cellForRowAtIndexPath(&NSIndexPath::indexPathForRow_inSection(index, 0))
        .expect("visible project row")
}

fn visible_label(cell: &UITableViewCell, name: &str) {
    assert!(
        cell.contentView()
            .subviews()
            .to_vec()
            .iter()
            .filter_map(|view| view.downcast_ref::<UILabel>())
            .any(
                |label| label.text().is_some_and(|text| text.to_string() == name)
                    && label.bounds().size.width > 0.
            ),
        "missing visible label {name}"
    );
}

fn check_state(cell: &UITableViewCell, expanded: Option<bool>) {
    let mtm = cell.mtm();
    // SAFETY: UIKit owns this process-lifetime trait.
    let button = unsafe { UIAccessibilityTraitButton };
    assert!(cell.isAccessibilityElement(mtm));
    assert_eq!(
        cell.accessibilityTraits(mtm) & button != 0,
        expanded.is_some()
    );
    assert_eq!(
        cell.accessibilityValue(mtm)
            .map(|v| v.to_string())
            .filter(|value| !value.is_empty())
            .as_deref(),
        expanded.map(|open| if open { "Expanded" } else { "Collapsed" })
    );
    if cell.respondsToSelector(sel!(accessibilityExpandedStatus)) {
        assert_eq!(
            cell.accessibilityExpandedStatus(mtm),
            match expanded {
                Some(true) => UIAccessibilityExpandedStatus::Expanded,
                Some(false) => UIAccessibilityExpandedStatus::Collapsed,
                None => UIAccessibilityExpandedStatus::Unsupported,
            }
        );
    }
}

fn garden(table: &UITableView, expanded: Option<bool>) {
    let cell = row(table, 2);
    assert_eq!(cell.bounds().size.height, 44.);
    assert_eq!(
        cell.accessibilityLabel(cell.mtm())
            .expect("group label")
            .to_string(),
        "Garden, 2 threads"
    );
    check_state(&cell, expanded);
    // SAFETY: UIKit owns this process-lifetime trait.
    let heading = unsafe { UIAccessibilityTraitHeader };
    assert_eq!(
        cell.accessibilityTraits(cell.mtm()) & heading != 0,
        expanded.is_none()
    );
    visible_label(&cell, "Garden");
    visible_label(&cell, "2");
    let children = cell.contentView().subviews().to_vec();
    let image = |width| {
        children
            .iter()
            .filter_map(|view| view.downcast_ref::<UIImageView>())
            .any(|icon| icon.bounds().size.width == width && icon.image().is_some())
    };
    assert!(image(16.), "folder");
    assert_eq!(image(15.), expanded.is_some(), "disclosure chevron");
    let path = NSIndexPath::indexPathForRow_inSection(2, 0);
    let delegate = table.delegate().expect("thread delegate");
    assert_eq!(
        delegate
            .tableView_willSelectRowAtIndexPath(table, &path)
            .is_some(),
        expanded.is_some()
    );
    delegate.tableView_didSelectRowAtIndexPath(table, &path);
}

pub(super) fn check(root: &UIView) {
    press(root, "filter");
    press(root, "projects");
    let table = control(root, "results")
        .expect("results")
        .downcast::<UITableView>()
        .expect("thread list");
    assert_eq!(table.numberOfRowsInSection(0), 9);
    let branch = row(&table, 3);
    visible_label(&branch, "main");
    visible_label(&branch, "Working");
    assert!(branch
        .accessibilityLabel(branch.mtm())
        .expect("thread details")
        .to_string()
        .contains("Garden, main"));
    garden(&table, Some(true));
    assert_eq!(table.numberOfRowsInSection(0), 7);
    garden(&table, Some(false));
    assert_eq!(table.numberOfRowsInSection(0), 9);
    garden(&table, Some(true));
    assert_eq!(table.numberOfRowsInSection(0), 7);

    press(root, "search-inbox");
    table.layoutIfNeeded();
    // SAFETY: UIKit owns this process-lifetime trait.
    let button = unsafe { UIAccessibilityTraitButton };
    let headers: Vec<_> = table
        .visibleCells()
        .to_vec()
        .into_iter()
        .filter(|cell| cell.accessibilityTraits(cell.mtm()) & button != 0)
        .collect();
    let search = control(root, "search")
        .expect("search")
        .downcast::<UITextField>()
        .expect("search field");
    let query = |text: &str| {
        search.setText(Some(&NSString::from_str(text)));
        search.sendActionsForControlEvents(UIControlEvents::EditingChanged);
        table.layoutIfNeeded();
    };
    query("main");
    let visible = table.visibleCells().to_vec();
    assert!(
        headers
            .iter()
            .any(|old| visible.iter().any(|cell| std::ptr::eq(&**old, &**cell))),
        "expected a reused disclosure cell"
    );
    for cell in visible {
        check_state(&cell, None);
    }
    garden(&table, None);
    assert_eq!(table.numberOfRowsInSection(0), 9);
    assert!(control(root, "status").is_none());
    press(root, "clear-search");
    assert_eq!(table.numberOfRowsInSection(0), 7);
    garden(&table, Some(false));
    assert_eq!(table.numberOfRowsInSection(0), 9);

    query("approval CAFÉ");
    assert_eq!(table.numberOfRowsInSection(0), 2);
    assert_eq!(
        row(&table, 0)
            .accessibilityLabel(table.mtm())
            .expect("result group")
            .to_string(),
        "Atlas, 1 thread"
    );
    assert!(!search
        .delegate()
        .expect("search delegate")
        .textFieldShouldReturn(&search));
    assert_eq!(
        control(root, "status")
            .expect("thread status")
            .downcast::<UILabel>()
            .expect("label")
            .text()
            .expect("approval status")
            .to_string(),
        "Needs approval"
    );
    press(root, "back");
    press(root, "cancel-search");
    keys::check(root);
}

pub(super) fn paired() -> bool {
    std::env::args().any(|arg| arg == "--grouped-directory")
}

fn project_choices(root: &UIView) -> Retained<UITableView> {
    let projects = control(root, "project-list")
        .expect("project choices")
        .downcast::<UITableView>()
        .expect("project choices list");
    let viewport = projects
        .superview()
        .expect("picker container")
        .downcast::<UIScrollView>()
        .expect("scrollable project choices");
    viewport.scrollRectToVisible_animated(projects.frame(), false);
    let hit = viewport.convertPoint_toView(projects.center(), Some(root));
    assert!(
        root.hitTest_withEvent(hit, None)
            .is_some_and(|v| v.isDescendantOfView(&projects)),
        "project is not reachable by scrolling"
    );
    projects.layoutIfNeeded();
    projects
}

fn check_choice_style(root: &UIView, cell: &UITableViewCell, chosen: bool) {
    use bruhs_ui::tokens::{ThemeFamily, ThemeMode};

    let frame = cell.convertRect_toView(cell.bounds(), Some(root));
    assert!(frame.size.height >= 44.);
    for inset in [2., frame.size.height - 2.] {
        let mut point = frame.origin;
        point.x += frame.size.width / 2.;
        point.y += inset;
        assert!(
            root.hitTest_withEvent(point, None)
                .is_some_and(|v| v.isDescendantOfView(cell)),
            "project choice clipped at {frame:?}"
        );
    }
    let icons = cell.contentView().subviews().to_vec();
    let mut images = icons.iter().filter_map(|v| v.downcast_ref::<UIImageView>());
    let folder = images.next().expect("project folder");
    assert!(folder.image().is_some());
    if !chosen {
        assert!(images.next().is_none(), "stale project checkmark");
        return;
    }
    let mark = images.next().expect("project checkmark");
    assert!(mark.image().is_some() && images.next().is_none());
    let selection = cell.selectedBackgroundView().expect("selection fill");
    let radius = selection.layer().cornerRadius();
    println!(
        "PROJECT_STYLE height={} radius={radius} tint={:?}",
        frame.size.height,
        mark.tintColor()
    );
    let expected = (8. * peel::ios_text_scale().clamp(1., 2.2)).round();
    assert_eq!(radius, expected, "project selection corners");
    // SAFETY: UIKit supplies the root view’s current trait collection.
    let mode =
        if unsafe { root.traitCollection().userInterfaceStyle() } == UIUserInterfaceStyle::Dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
    let peel::Rgb(r, g, b) = peel::Rgb::from_hex(ThemeFamily::Bruhs.palette(mode).accent[1]);
    let accent = UIColor::colorWithRed_green_blue_alpha(
        f64::from(r) / 255.,
        f64::from(g) / 255.,
        f64::from(b) / 255.,
        1.,
    );
    assert_eq!(mark.tintColor().as_ref(), Some(&accent));
    let recent = control(root, "recent").expect("current view");
    let tick = recent.viewWithTag(104).expect("view checkmark");
    assert_eq!(tick.tintColor().as_ref(), Some(&accent));
}

fn check_choices(root: &UIView, projects: &UITableView, chosen: Option<isize>) {
    let mtm = root.mtm();
    // SAFETY: UIKit owns the process-lifetime selected trait.
    let selected = unsafe { UIAccessibilityTraitSelected };
    let all = control(root, "all").expect("All projects");
    assert_eq!(
        all.accessibilityTraits(mtm) & selected != 0,
        chosen.is_none()
    );
    let current = projects.indexPathForSelectedRow().map(|path| path.row());
    println!("PROJECT_SELECTED actual={current:?} expected={chosen:?}");
    assert_eq!(projects.numberOfRowsInSection(0), 2);
    for (index, name) in [(0, "Q"), (1, "Trail")] {
        let choice = row(projects, index);
        let on = choice.accessibilityTraits(mtm) & selected != 0;
        let label = choice
            .accessibilityLabel(mtm)
            .expect("project name")
            .to_string();
        println!("PROJECT_CHOICE {name} selected={on} label={label}");
        assert!(choice.isAccessibilityElement(mtm));
        assert_eq!(on, Some(index) == chosen, "project selection trait");
        assert_eq!(choice.isSelected(), on);
        assert_eq!(label, format!("Show {name}, 1 thread"));
        visible_label(&choice, name);
        visible_label(&choice, "1 thread");
        check_choice_style(root, &choice, on);
    }
    assert_eq!(current, chosen);
}

pub(super) fn check_paired(root: &UIView) -> Option<&'static str> {
    use std::{
        cell::Cell,
        time::{Duration, Instant},
    };
    thread_local! {
        static STAGE: Cell<usize> = const {Cell::new(0)};
        static START: Cell<Option<Instant>>=const {Cell::new(None)};
    }
    if let Some(mode) = preferences::mode() {
        return preferences::check(root, mode);
    }
    if usage::enabled() {
        return usage::check(root);
    }
    if keys::catalog_refresh::enabled() {
        return keys::catalog_refresh::check(root);
    }
    if keys::directory() {
        return keys::navigate(root);
    }
    if keys::pin() {
        return keys::check_pin(root);
    }
    if working::enabled() {
        return working::check(root);
    }
    if std::env::args().any(|arg| arg == "--paired-search") {
        return search::check(root);
    }
    let stage = STAGE.get();
    let filter = control(root, "filter")?;
    if std::env::args().any(|arg| arg == "--short-project") {
        if stage == 0 {
            for name in ["All projects", "Q"] {
                let chosen = control(root, "filter").expect("project filter");
                let size = chosen.bounds().size;
                assert_eq!(
                    preferences::spoken(root, "filter"),
                    format!("Filter projects, {name}")
                );
                assert!(
                    size.width >= 44. && size.height >= 44.,
                    "project filter {name} has a small target {size:?}"
                );
                let point = chosen
                    .superview()
                    .expect("filter container")
                    .convertPoint_toView(chosen.center(), Some(root));
                assert!(
                    root.hitTest_withEvent(point, None)
                        .is_some_and(|view| view.isDescendantOfView(&chosen)),
                    "project filter is unreachable"
                );
                press(root, "filter");
                let projects = project_choices(root);
                if name == "All projects" {
                    check_choices(root, &projects, None);
                    super::ios::select_first(&projects);
                } else {
                    connections::select(&projects, 1);
                }
            }
            assert_eq!(
                preferences::spoken(root, "filter"),
                "Filter projects, Trail"
            );
            press(root, "filter");
            STAGE.set(1);
            return None;
        }
        let projects = project_choices(root);
        if crate::live::review::hold_at("chosen") {
            return None;
        }
        check_choices(root, &projects, Some(1));
        press(root, "filter");
        assert!(control(root, "project-list").is_none());
        assert_eq!(
            preferences::spoken(root, "filter"),
            "Filter projects, Trail"
        );
        press(root, "filter");
        check_choices(root, &project_choices(root), Some(1));
        press(root, "all");
        assert_eq!(
            preferences::spoken(root, "filter"),
            "Filter projects, All projects"
        );
        press(root, "filter");
        check_choices(root, &project_choices(root), None);
        return Some("paired-short-project");
    }
    let name = ["paired-directory", "project-filter", "grouped", "collapsed"][stage];
    if std::env::args().any(|v| v == "--capture-groups") {
        if let Some(time) = START.get() {
            if time.elapsed() < Duration::from_millis(2500) {
                return None;
            }
        } else {
            let host = control(root, "disconnect")?;
            println!(
                "GROUPS_READY {name} host={:?} filter={:?}",
                host.frame(),
                filter.frame()
            );
            START.set(Some(Instant::now()));
            return None;
        }
    }
    let table = || {
        control(root, "results")
            .expect("thread list")
            .downcast::<UITableView>()
            .expect("thread table")
    };
    let toggle = |expanded| {
        let table = table();
        assert_eq!(table.numberOfRowsInSection(0), if expanded { 3 } else { 1 });
        let group = row(&table, 0);
        check_state(&group, Some(expanded));
        assert_eq!(
            group
                .accessibilityLabel(root.mtm())
                .expect("group name")
                .to_string(),
            "Garden, 2 threads"
        );
        visible_label(&group, "Garden");
        visible_label(&group, "2");
        super::ios::select_first(&table);
    };
    match stage {
        0 => {
            let table = table();
            assert_eq!(table.numberOfRowsInSection(0), 2);
            let first = row(&table, 0);
            let height = first.bounds().size.height;
            println!("DIRECTORY_TYPE scale={} h={height}", peel::ios_text_scale());
            if peel::ios_text_scale() >= 2. {
                assert!(
                    height >= 146.,
                    "directory rows were capped below the requested text scale"
                );
                let host = control(root, "disconnect")?;
                assert!(
                    filter.frame().origin.y >= host.frame().origin.y + host.frame().size.height
                );
            } else if peel::ios_text_scale() == 1. {
                assert_eq!(height, 73.);
            }
            press(root, "filter");
        }
        1 => press(root, "projects"),
        2 => toggle(true),
        _ => {
            toggle(false);
            assert_eq!(table().numberOfRowsInSection(0), 3);
            let mtm = root.mtm();
            let expansion = |status| {
                let filter = control(root, "filter").expect("project picker");
                assert_eq!(
                    filter
                        .accessibilityLabel(mtm)
                        .expect("project picker name")
                        .to_string(),
                    "Filter projects, All projects"
                );
                if filter.respondsToSelector(sel!(accessibilityExpandedStatus)) {
                    assert_eq!(
                        filter.accessibilityExpandedStatus(mtm),
                        status,
                        "project filter has no disclosure state"
                    );
                }
            };
            expansion(UIAccessibilityExpandedStatus::Collapsed);
            press(root, "filter");
            expansion(UIAccessibilityExpandedStatus::Expanded);
            // SAFETY: UIKit owns this process-lifetime trait.
            let selected = unsafe { UIAccessibilityTraitSelected };
            for (key, active) in [("recent", false), ("projects", true), ("all", true)] {
                let item = control(root, key).expect("project choice");
                assert_eq!(item.accessibilityTraits(mtm) & selected != 0, active);
                assert!(item.bounds().size.height >= 44.);
            }
            let projects = project_choices(root);
            let first = row(&projects, 0);
            visible_label(&first, "2 threads");
            super::ios::select_first(&projects);
            let chosen = control(root, "filter").expect("selected project");
            assert_eq!(
                chosen
                    .accessibilityLabel(mtm)
                    .expect("filter project")
                    .to_string(),
                "Filter projects, Garden"
            );
            press(root, "filter");
            press(root, "all");
            expansion(UIAccessibilityExpandedStatus::Collapsed);
            return Some("paired-projects");
        }
    }
    STAGE.set(stage + 1);
    START.set(None);
    None
}
