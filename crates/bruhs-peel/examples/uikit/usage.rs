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
    std::env::args().any(|arg| matches!(arg.as_str(), "--usage-limits" | "--usage-history"))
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
    if std::env::args().any(|arg| arg == "--usage-history") {
        return chart(root);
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

fn history(days: u16) -> bruhs_models::mobile::MobileUsageHistory {
    use bruhs_models::{
        agent::AgentProvider::{Claude, Codex},
        agent_extensions::{UsageEstimate, UsageTotal},
        mobile::{MobileUsageHistory, MobileUsageSeries},
    };
    let count = if days == 0 { 24 } else { days };
    let labels = (0..count)
        .map(|i| {
            if days == 0 {
                format!("Jun 30 {i:02}:00")
            } else {
                format!("Jun {}", i + 1)
            }
        })
        .collect();
    let series = |provider, scale: [u64; 6], price: f64, sessions| {
        let points: Vec<_> = (0..count)
            .map(|i| {
                let value = scale[usize::from(i) % 6];
                (
                    value * 1000,
                    Some(f64::from(u16::try_from(value).expect("small fixture point")) * price),
                )
            })
            .collect();
        let n = points.iter().map(|v| v.0).sum::<u64>() / 1000;
        let total = UsageTotal {
            turns: n,
            input: n * 400,
            cache_read: n * 300,
            cache_write: n * 100,
            output: n * 200,
            estimated_usd: Some(points.iter().filter_map(|v| v.1).sum()),
            ..Default::default()
        };
        MobileUsageSeries {
            provider,
            sessions,
            points,
            total,
        }
    };
    let a = series(Codex, [2, 5, 8, 1, 4, 6], 0.0625, 6);
    let b = series(Claude, [6, 0, 3, 7, 2, 4], 0.125, 3);
    let mut total = a.total.clone();
    total.input += b.total.input;
    total.output += b.total.output;
    total.cache_read += b.total.cache_read;
    total.cache_write += b.total.cache_write;
    total.turns += b.total.turns;
    total.estimated_usd = total
        .estimated_usd
        .zip(b.total.estimated_usd)
        .map(|(a, b)| a + b);
    let price = total.estimated_usd.expect("priced fixture");
    MobileUsageHistory {
        environments: vec!["Sandbox".into()],
        labels,
        models: vec![
            (Codex, "Codex A".into(), a.total.clone()),
            (Claude, "Claude B".into(), b.total.clone()),
        ],
        series: vec![a, b],
        total,
        cost: UsageEstimate {
            input: price * 0.25,
            cache_read: price * 0.125,
            cache_write: price * 0.125,
            output: price * 0.5,
        },
        savings: Some(4.25),
        by_speed: vec![("Standard".into(), price)],
        cli_costs: vec![("Claude".into(), 3, 1.5)],
        ..Default::default()
    }
}

pub(crate) fn load_history(days: u16) -> bruhs_models::mobile::MobileUsageHistory {
    assert!(std::env::args().any(|arg| arg == "--usage-history"));
    READS.fetch_add(1, Ordering::AcqRel);
    history(days)
}

fn chart(root: &UIView) -> Option<&'static str> {
    thread_local! {
        static STAGE: Cell<usize> = const { Cell::new(0) };
        static START: Cell<Option<Instant>> = const { Cell::new(None) };
    }
    let stage = STAGE.get();
    if stage == 0 {
        control(root, "usage")?;
        RELEASED.store(true, Ordering::Release);
        press(root, "usage");
        STAGE.set(1);
        return None;
    }
    if stage == 1 {
        control(root, "usage-data")?;
        press(root, "Cost");
        STAGE.set(2);
        return None;
    }
    let amount = control(root, "amount")?
        .downcast::<UILabel>()
        .expect("metric amount");
    let (name, total, reads) = match stage {
        2 => ("cost", "$21.88", 2),
        3 => ("tokens", "240k", 2),
        4 => ("hourly", "$17.50", 3),
        _ => ("weekly", "$5.25", 4),
    };
    assert_eq!(amount.text().expect("amount").to_string(), total);
    assert_eq!(READS.load(Ordering::Acquire), reads);
    if std::env::args().any(|arg| arg == "--capture-charts") {
        if let Some(start) = START.get() {
            if start.elapsed() < Duration::from_millis(2250) {
                return None;
            }
        } else {
            println!("CHART_READY {name} total={total} reads={reads}");
            START.set(Some(Instant::now()));
            return None;
        }
    }
    START.set(None);
    let plot = control(root, "usage-chart").expect("missing provider chart");
    let mtm = root.mtm();
    assert!(plot.isAccessibilityElement(mtm));
    // SAFETY: UIKit owns the process-lifetime traits.
    let (adjust, selected) =
        unsafe { (UIAccessibilityTraitAdjustable, UIAccessibilityTraitSelected) };
    assert_ne!(plot.accessibilityTraits(mtm) & adjust, 0);
    assert_ne!(
        button(root, if stage == 3 { "Tokens" } else { "Cost" }).accessibilityTraits(mtm)
            & selected,
        0
    );
    assert_ne!(
        button(
            root,
            match stage {
                4 => "Past 24h",
                5 => "7d",
                _ => "30d",
            }
        )
        .accessibilityTraits(mtm)
            & selected,
        0
    );
    let text = |key: &str| {
        control(root, key)
            .expect("history control")
            .accessibilityLabel(mtm)
            .expect("history label")
            .to_string()
    };
    let value = || {
        plot.accessibilityValue(mtm)
            .expect("chart value")
            .to_string()
    };
    let panel = plot
        .superview()
        .expect("scroll parent")
        .downcast::<UIScrollView>()
        .expect("history scroll view");
    assert!(panel.contentSize().height > panel.bounds().size.height);
    for view in panel.subviews().iter() {
        if let Some(label) = view.downcast_ref::<UILabel>() {
            let size = label.bounds().size;
            let mut proposal = size;
            proposal.height = f64::MAX;
            assert!(
                label.sizeThatFits(proposal).height <= size.height + 1.,
                "clipped history label {:?} {size:?}",
                label.text()
            );
        }
    }
    match stage {
        2 => {
            assert_eq!(text("usage-chart"), "Daily estimated cost by provider");
            assert_eq!(text("pricing"), "240 of 240 turns priced");
            assert_eq!(text("turns"), "240 measured turns in 9 sessions");
            assert_eq!(text("amount-0"), "$8.12");
            assert_eq!(text("amount-1"), "$13.75");
            assert_eq!(text("type-input-value"), "$5.47");
            assert_eq!(text("savings-value"), "$4.25");
            assert!(text("usage-entry-0").starts_with("Claude B"));
            assert!(text("usage-entry-1").contains("Codex A"));
            press(root, "Tokens");
        }
        3 => {
            assert_eq!(text("usage-chart"), "Daily processed tokens by provider");
            assert_eq!(text("amount"), "240,000 tokens");
            assert_eq!(text("amount-0"), "130k");
            assert_eq!(text("amount-1"), "110k");
            assert_eq!(text("type-input-value"), "96k");
            assert!(text("usage-entry-0").starts_with("Codex A"));
            assert!(control(root, "pricing").is_none() && control(root, "usage-cli").is_none());
            press(root, "Cost");
            press(root, "Past 24h");
        }
        4 => {
            assert_eq!(text("usage-chart"), "Hourly estimated cost by provider");
            assert_eq!(text("dates"), "Rolling 24 hours (UTC)");
            assert!(button(root, "Hour").isEnabled());
            press(root, "Hour");
            assert!(text("usage-entry-0").starts_with("Jun 30 23:00"));
            assert!(text("usage-entry-23").starts_with("Jun 30 00:00"));
            press(root, "7d");
        }
        _ => {
            assert_eq!(text("dates"), "Jun 1 to Jun 7 (UTC)");
            assert_ne!(button(root, "Day").accessibilityTraits(mtm) & selected, 0);
            assert_eq!(text("usage-entry-0"), "Jun 7  $0.88");
            assert_eq!(text("usage-entry-6"), "Jun 1  $0.88");
            assert!(control(root, "usage-entry-7").is_none());
            press(root, "Model");
            assert!(text("usage-entry-0").starts_with("Claude B"));
            panel.scrollRectToVisible_animated(plot.frame(), false);
            let center = plot.convertPoint_toView(plot.bounds().origin, Some(root));
            let mut hit = center;
            hit.x += plot.bounds().size.width / 2.;
            hit.y += plot.bounds().size.height / 2.;
            assert_eq!(root.hitTest_withEvent(hit, None).as_deref(), Some(&*plot));
            let tap = plot
                .gestureRecognizers()
                .expect("chart gestures")
                .iter()
                .find_map(|g| g.downcast::<UITapGestureRecognizer>().ok())
                .expect("tap recognizer");
            // SAFETY: The installed chart target accepts its own tap recognizer.
            unsafe {
                let _: () = objc2::msg_send![&plot,peelTap:&*tap];
            }
            assert!(
                value().starts_with("Jun 4 (UTC), Codex $0.06"),
                "tap value {}",
                value()
            );
            plot.accessibilityIncrement(mtm);
            assert_eq!(value(), "Jun 5 (UTC), Codex $0.25, Claude Code $0.25");
            plot.accessibilityDecrement(mtm);
            assert_eq!(value(), "Jun 4 (UTC), Codex $0.06, Claude Code $0.88");
            press(root, "Tokens");
            assert_eq!(
                value(),
                "Jun 4 (UTC), Codex 1,000 tokens, Claude Code 7,000 tokens"
            );
            assert_eq!(text("chart-detail"), value());
            assert_eq!(READS.load(Ordering::Acquire), 4);
            println!(
                "CHART_CHECK adjusted={} height={} content={}",
                value(),
                plot.bounds().size.height,
                panel.contentSize().height
            );
            return Some("usage-history");
        }
    }
    STAGE.set(stage + 1);
    None
}
