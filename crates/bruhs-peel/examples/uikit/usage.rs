use crate::ios::{control, press};
use objc2::{rc::Retained, MainThreadOnly};
use objc2_foundation::NSIndexPath;
use objc2_ui_kit::*;
use std::{
    cell::Cell,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    time::{Duration, Instant},
};
static RELEASED: AtomicBool = AtomicBool::new(false);
static READS: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn enabled() -> bool {
    allowed() || std::env::args().any(|arg| arg == "--usage-off")
}
pub(crate) fn allowed() -> bool {
    std::env::args().any(|arg| arg == "--usage-limits")
}
pub(crate) fn limits() -> bruhs_models::mobile::MobileLimits {
    READS.fetch_add(1, Ordering::AcqRel);
    assert!(allowed());
    let start = Instant::now();
    while !RELEASED.load(Ordering::Acquire) && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(10));
    }
    use bruhs_models::mobile::{MobileLimit, MobileLimits};
    let now = bruhs_models::EpochMs::now().as_millis() / 1000;
    let entry = |provider: &str,
                 name: &str,
                 account_number,
                 used_percent,
                 pool_left,
                 pool_refill,
                 reset: i64| MobileLimit {
        provider: provider.into(),
        name: name.into(),
        account_number,
        used_percent,
        pool_left,
        pool_refill,
        pace: None,
        resets_at: (reset != 0).then_some(now + reset),
        observed_at: now - 180,
    };
    MobileLimits {
        environments: vec!["Sandbox".into()],
        partial: false,
        rows: vec![
            entry("Claude", "Weekly", 1, 57, 43, 0, 0),
            entry("Codex", "Session", 1, 93, 39, 45, 7250),
            entry("Codex", "Session", 2, 29, 39, 15, 14_450),
            entry("Codex", "Weekly", 1, 27, 73, 0, 172_900),
            entry("Codex", "Expired", 1, 100, 0, 0, -1),
        ],
    }
}

fn list(root: &UIView, key: &str) -> Retained<UITableView> {
    control(root, key)
        .expect("usage list")
        .downcast::<UITableView>()
        .expect("table")
}

fn select(root: &UIView, key: &str, index: isize) {
    let list = list(root, key);
    let path = NSIndexPath::indexPathForRow_inSection(index, 0);
    list.delegate()
        .expect("table delegate")
        .tableView_didSelectRowAtIndexPath(&list, &path);
}

fn button(root: &UIView, key: &str) -> Retained<UIButton> {
    let view = control(root, key)
        .expect("usage action")
        .downcast::<UIButton>()
        .expect("button");
    let size = view.bounds().size;
    assert!(
        size.width >= 44. && size.height >= 44.,
        "small {key} target {size:?}"
    );
    view
}

pub(super) fn check(root: &UIView) -> Option<&'static str> {
    thread_local! {
        static STAGE: Cell<usize> = const { Cell::new(0) };
        static START: Cell<Option<Instant>> = const { Cell::new(None) };
        static PENDING_ENABLED: Cell<bool> = const { Cell::new(false) };
    }
    let stage = STAGE.get();
    if stage == 0 {
        control(root, "usage")?;
        press(root, "usage");
        STAGE.set(1);
        return None;
    }
    let name = if !allowed() {
        control(root, "usage-access")?;
        "usage-off"
    } else if stage == 1 {
        let refresh = control(root, "refresh-usage")?
            .downcast::<UIButton>()
            .expect("refresh control");
        PENDING_ENABLED.set(refresh.isEnabled());
        RELEASED.store(true, Ordering::Release);
        STAGE.set(2);
        return None;
    } else if stage == 2 {
        control(root, "usage-data")?;
        "usage-limits"
    } else {
        control(root, "filter-options")?;
        "usage-filters"
    };
    if std::env::args().any(|arg| arg == "--capture-usage") {
        if let Some(time) = START.get() {
            if time.elapsed() < Duration::from_millis(1800) {
                return None;
            }
        } else {
            println!("USAGE_READY {name} reads={}", READS.load(Ordering::Acquire));
            START.set(Some(Instant::now()));
            return None;
        }
    }
    START.set(None);
    if !allowed() {
        assert_eq!(READS.load(Ordering::Acquire), 0);
        assert!(control(root, "refresh-usage").is_none());
        assert!(control(root, "usage-data").is_none());
        assert!(
            control(root, "usage-title").is_some(),
            "denied Usage is missing its title"
        );
        let guidance = control(root, "usage-guidance").expect("grant instructions");
        assert!(guidance
            .accessibilityLabel(root.mtm())
            .expect("guidance")
            .to_string()
            .contains("View cost, tokens and limits"));
        return Some("usage-off");
    }
    if stage == 2 {
        assert!(button(root, "refresh-usage").isEnabled());
        assert!(!button(root, "Limits").isEnabled());
        assert!(button(root, "Tokens").isEnabled());
        button(root, "edit-filters");
        press(root, "edit-filters");
        STAGE.set(3);
        return None;
    }
    press(root, "cancel-filters");
    assert!(
        !PENDING_ENABLED.get(),
        "refresh enabled during pending usage request"
    );
    let report = control(root, "usage-data")
        .expect("limits")
        .downcast::<UITableView>()
        .expect("windows");
    assert_eq!(report.numberOfRowsInSection(0), 3);
    let session = super::row(&report, 0);
    let spoken = session
        .accessibilityLabel(root.mtm())
        .expect("limit details")
        .to_string();
    assert!(spoken.contains("Codex, Session, 39% left"));
    assert!(spoken.contains("Account 1") && spoken.contains("Account 2"));
    super::visible_label(&session, "39% left");
    for label in session
        .contentView()
        .subviews()
        .to_vec()
        .iter()
        .filter_map(|v| v.downcast_ref::<UILabel>())
    {
        let size = label.bounds().size;
        let mut proposal = size;
        proposal.height = f64::MAX;
        assert!(
            label.sizeThatFits(proposal).height <= size.height + 1.,
            "limit details clipped {:?}",
            label.text()
        );
    }
    select(root, "usage-data", 0);
    assert!(control(root, "reset").is_some());
    select(root, "usage-data", 0);
    assert!(control(root, "reset").is_none());
    press(root, "edit-filters");
    let choices = list(root, "filter-options");
    let selected = || {
        super::row(&choices, 3)
            .accessibilityLabel(root.mtm())
            .expect("provider")
            .to_string()
    };
    assert_eq!(selected(), "Codex");
    select(root, "filter-options", 3);
    assert_eq!(selected(), "Codex, Selected");
    press(root, "reset-filters");
    assert_eq!(selected(), "Codex");
    select(root, "filter-options", 3);
    press(root, "apply-filters");
    assert_eq!(list(root, "usage-data").numberOfRowsInSection(0), 2);
    press(root, "clear-filters");
    assert_eq!(list(root, "usage-data").numberOfRowsInSection(0), 3);
    assert_eq!(READS.load(Ordering::Acquire), 1);
    Some("usage-limits")
}
