use super::{control, press};
use bruhs_models::{
    agent::AgentProvider,
    mobile::{MobileAction, MobileCommand, MobileScope},
    runtime_models::ModelChoice,
    Uuid,
};
use bruhs_peel::companion::{
    outbox::{Attempt, Outbox, State},
    pages::{Connection, Data, Request},
    paired::{Catalog, Computer, Failure},
};
use objc2::{rc::Retained, MainThreadOnly};
use objc2_foundation::NSIndexPath;
use objc2_ui_kit::*;
use std::{
    cell::Cell,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

static READS: AtomicUsize = AtomicUsize::new(0);
static APPEARANCE: AtomicUsize = AtomicUsize::new(0);
static MODEL: AtomicUsize = AtomicUsize::new(0);
static OFFLINE: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn mode() -> Option<&'static str> {
    ["settings", "read-settings", "offline-settings"]
        .into_iter()
        .find(|m| std::env::args().any(|v| v.strip_prefix("--") == Some(*m)))
}

pub(crate) fn computer() -> Computer {
    Computer::new("Test laptop".into(), || Ok(crate::live::catalog())).with_removal(
        "https://test.invalid".into(),
        true,
        |_| panic!("unexpected removal"),
    )
}

pub(crate) fn catalog(mut conn: Connection, mode: &'static str) -> Catalog {
    conn.device.expires_at_ms = bruhs_models::EpochMs::now().as_millis() + 86_399_000;
    if mode != "read-settings" {
        conn.device
            .scopes
            .extend([MobileScope::Prompt, MobileScope::LinkedDrafts]);
        conn.submit = Some(Arc::new(|_| panic!("unexpected submission")));
    }
    conn.save_appearance = Some(|value| {
        APPEARANCE.fetch_add(1, Ordering::SeqCst);
        if value == Some(false) {
            Err(Failure::Storage)
        } else {
            Ok(())
        }
    });
    conn.save_model = Some(Arc::new(|choice| {
        assert_eq!(choice.expect("model").id, "codex-a");
        MODEL.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }));
    conn.read = Arc::new(move |request| {
        assert_eq!(mode, "settings");
        READS.fetch_add(1, Ordering::SeqCst);
        match request {
            Request::Projects => Ok(Data::Projects(vec![])),
            Request::Models(None) => Ok(Data::Models(vec![ModelChoice {
                id: "codex-a".into(),
                label: "Codex A".into(),
                provider: AgentProvider::Codex,
            }])),
            _ => panic!("unrequested page"),
        }
    });
    let mut catalog = Catalog::new(crate::catalog::threads(), Default::default(), |_, _| {
        panic!("unexpected transcript")
    })
    .with_connection(conn);
    if mode == "offline-settings" {
        let queue = Outbox::new(
            Arc::new(|_| {
                Ok(State {
                    items: vec![],
                    pending: Some(MobileCommand {
                        id: Uuid::from_u128(30),
                        sequence: 1,
                        action: MobileAction::Prompt {
                            thread_id: "fixture".into(),
                            text: "fixture".into(),
                        },
                    }),
                })
            }),
            Arc::new(|| Err(Failure::Unavailable)),
            Arc::new(|attempt, _| {
                assert!(matches!(attempt, Attempt::Check(_)));
                OFFLINE.fetch_add(1, Ordering::SeqCst);
                Err(Failure::Unavailable)
            }),
        )
        .expect("synthetic queue");
        catalog.set_outbox(queue);
    }
    catalog
}

pub(super) fn spoken(root: &UIView, key: &str) -> String {
    control(root, key)
        .unwrap_or_else(|| panic!("missing {key}"))
        .accessibilityLabel(root.mtm())
        .expect("accessibility label")
        .to_string()
}

pub(super) fn button(root: &UIView, key: &str) -> Retained<UIButton> {
    let view = control(root, key)
        .unwrap_or_else(|| panic!("missing {key}"))
        .downcast::<UIButton>()
        .expect("button");
    let mtm = root.mtm();
    let size = view.bounds().size;
    assert!(
        size.height >= 44. && size.width >= 44. && view.isAccessibilityElement(mtm),
        "small or inaccessible target {key} {size:?}"
    );
    view
}

pub(super) fn activate(root: &UIView, key: &str) {
    let button = button(root, key);
    assert!(button.isEnabled(), "unexpected disabled control {key}");
    if let Some(view) = button.superview() {
        if let Some(scroll) = view.downcast_ref::<UIScrollView>() {
            scroll.scrollRectToVisible_animated(button.frame(), false);
        }
    }
    let mut point = button.bounds().origin;
    point.x += button.bounds().size.width / 2.;
    point.y += button.bounds().size.height / 2.;
    let hit = button.convertPoint_toView(point, Some(root));
    assert_eq!(
        root.hitTest_withEvent(hit, None).as_deref(),
        Some(button.as_ref()),
        "unreachable {key}"
    );
    press(root, key);
}

fn appearance(root: &UIView, active: &str) {
    // SAFETY: UIKit's trait constants live for the process.
    let selected = unsafe { UIAccessibilityTraitSelected };
    for key in ["system", "light", "dark"] {
        let view = button(root, key);
        assert_eq!(
            view.accessibilityTraits(root.mtm()) & selected != 0,
            key == active
        );
        assert_eq!(view.isEnabled(), key != active);
    }
}

pub(super) fn check(root: &UIView, mode: &'static str) -> Option<&'static str> {
    thread_local! {
        static STAGE:Cell<u8>=const{Cell::new(0)};
        static START:Cell<Option<Instant>>=const{Cell::new(None)};
    }
    let stage = STAGE.get();
    if stage == 4 {
        control(root, "directory")?;
        assert!(control(root, "settings-title").is_none());
        println!(
            "SETTINGS_CHECK {mode} reads={} writes={} appearance={}",
            READS.load(Ordering::SeqCst),
            MODEL.load(Ordering::SeqCst),
            APPEARANCE.load(Ordering::SeqCst)
        );
        return Some(mode);
    }
    if stage == 3 {
        let table = control(root, "models")?
            .downcast::<UITableView>()
            .expect("model choices");
        assert_eq!(table.numberOfRowsInSection(0), 2);
        assert!(super::row(&table, 0)
            .accessibilityLabel(root.mtm())
            .expect("selection")
            .to_string()
            .contains("Selected"));
        for index in 0..2 {
            let cell = super::row(&table, index);
            let label = cell
                .contentView()
                .subviews()
                .to_vec()
                .into_iter()
                .find_map(|v| v.downcast::<UILabel>().ok())
                .expect("model name");
            let size = label.bounds().size;
            let mut proposal = size;
            proposal.height = f64::MAX;
            assert!(
                label.sizeThatFits(proposal).height <= size.height + 1.,
                "clipped model {index}"
            );
        }
        table
            .delegate()
            .expect("selection handler")
            .tableView_didSelectRowAtIndexPath(
                &table,
                &NSIndexPath::indexPathForRow_inSection(1, 0),
            );
        assert_eq!(spoken(root, "default-model"), "Default model, Codex A");
        assert_eq!(MODEL.load(Ordering::SeqCst), 1);
        assert_eq!(READS.load(Ordering::SeqCst), 2);
        activate(root, "settings-host");
        STAGE.set(4);
        return None;
    }
    if stage == 0 {
        control(root, "settings")?;
        if mode == "offline-settings" && OFFLINE.load(Ordering::SeqCst) == 0 {
            return None;
        }
        press(root, "settings");
        STAGE.set(1);
        return None;
    }
    let name = if stage == 1 {
        control(root, "settings-title")?;
        if mode == "offline-settings" && button(root, "default-model").isEnabled() {
            return None;
        }
        mode
    } else {
        control(root, "read")?;
        if mode == "settings" {
            "permissions"
        } else {
            "read-permissions"
        }
    };
    if std::env::args().any(|arg| arg == "--capture-settings") {
        if let Some(t) = START.get() {
            if t.elapsed() < Duration::from_millis(2300) {
                return None;
            }
        } else {
            println!("SETTINGS_READY {name}");
            START.set(Some(Instant::now()));
            return None;
        }
    }
    START.set(None);
    let read_only = mode == "read-settings";
    let offline = mode == "offline-settings";
    let status = if offline {
        "Offline"
    } else if read_only && stage == 1 {
        "Read only"
    } else {
        "Connected"
    };
    assert_eq!(
        spoken(root, "settings-host"),
        format!("Switch computer, Test laptop, {status}")
    );
    for key in ["settings-host", "sharing", "default-model"] {
        let Some(row) = control(root, key) else {
            continue;
        };
        let arrow = row.viewWithTag(104).expect("disclosure indicator");
        assert!(!arrow.isHidden(), "missing {key} disclosure");
        let caption = row
            .viewWithTag(103)
            .expect("caption below the title")
            .downcast::<UILabel>()
            .expect("button label");
        let frame = caption.frame();
        let mut proposal = frame.size;
        proposal.height = f64::MAX;
        assert!(
            caption.sizeThatFits(proposal).height <= frame.size.height + 1.,
            "clipped {key}"
        );
        assert!(
            frame.origin.x + frame.size.width <= arrow.frame().origin.x,
            "overlap on {key}"
        );
        assert!(!caption.isAccessibilityElement(root.mtm()));
    }
    if stage == 1 {
        appearance(root, "system");
        assert_eq!(control(root, "default-model").is_none(), read_only);
        if !read_only {
            assert_eq!(button(root, "default-model").isEnabled(), !offline);
        }
    }
    if stage == 1 && !offline {
        activate(root, "sharing");
        STAGE.set(2);
        return None;
    }
    if stage == 2 {
        let permission = control(root, "terminal-input").expect("terminal access");
        assert_eq!(
            permission
                .accessibilityLabel(root.mtm())
                .expect("permission")
                .to_string(),
            "Control the active terminal and run shell commands, not allowed",
            "missing terminal impact"
        );
        assert_eq!(spoken(root, "host-origin"), "https://test.invalid");
        assert_eq!(
            spoken(root, "grant-count"),
            if read_only { "1 of 8" } else { "3 of 8" }
        );
        assert!(spoken(root, "expires").starts_with("Expires in "));
        assert_eq!(spoken(root, "device"), "Test");
        for key in [
            "read",
            "prompt",
            "approve",
            "diff",
            "create",
            "limits",
            "terminal",
            "terminal-input",
        ] {
            let allowed = key == "read" || (!read_only && matches!(key, "prompt" | "create"));
            assert!(spoken(root, key).ends_with(if allowed {
                ", allowed"
            } else {
                ", not allowed"
            }));
            let label = control(root, key)
                .expect("permission")
                .downcast::<UILabel>()
                .expect("label");
            let size = label.bounds().size;
            let mut proposal = size;
            proposal.height = f64::MAX;
            assert!(
                label.sizeThatFits(proposal).height <= size.height + 1.,
                "clipped {key}"
            );
        }
        activate(root, "back");
        assert!(control(root, "terminal-input").is_none());
    }
    activate(root, "dark");
    appearance(root, "dark");
    activate(root, "light");
    assert!(control(root, "page-error").is_some());
    appearance(root, "dark");
    activate(root, "system");
    appearance(root, "system");
    assert!(control(root, "page-error").is_none());
    assert_eq!(APPEARANCE.load(Ordering::SeqCst), 3);
    assert_eq!(READS.load(Ordering::SeqCst), 0);
    if read_only || offline {
        assert_eq!(MODEL.load(Ordering::SeqCst), 0);
        if read_only {
            activate(root, "sharing");
            activate(root, "disconnect");
            assert!(control(root, "computers").is_some());
        } else {
            activate(root, "sharing");
            assert!(!button(root, "revoke-pairing").isEnabled());
            activate(root, "forget-connection");
            assert!(button(root, "confirm-remove").isEnabled());
            activate(root, "cancel-remove");
            activate(root, "settings-host");
        }
        STAGE.set(4);
    } else {
        activate(root, "default-model");
        STAGE.set(3);
    }
    None
}
