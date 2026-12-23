use super::*;
use bruhs_models::{
    mobile::{MobileAction, MobileLinkChoice, MobileLinkStatus, MobileLinkedDraft},
    Uuid,
};
use bruhs_peel::companion::{
    commands::Outcome,
    pages::{Data, Request},
    paired::{Offer, Route, Source},
};
use objc2::MainThreadOnly;
use objc2_ui_kit::{NSObjectUIAccessibility, UITableView};

const REPO:&str="https://bruhs.ai/prompt#/new?prompt=Review+the+garden+guide&repo=demo%2Fgarden&provider=codex&model=gpt-5";
const PULL: &str = "bruhs://new?prompt=Review+the+garden+guide&pr=demo%2Fgarden%2342";
const TEXT: &str = "Review the garden guide";
const CREATED: &str = "created";
const ID: Uuid = Uuid::from_u128(225);
static PAIRS: AtomicUsize = AtomicUsize::new(0);
static SELECTED: AtomicUsize = AtomicUsize::new(0);
static COMMANDS: AtomicUsize = AtomicUsize::new(0);
static CHECKS: AtomicUsize = AtomicUsize::new(0);

fn value(repo: bool) -> String {
    if repo {
        format!("{DRAFT}\n{TEXT}")
    } else {
        TEXT.to_owned()
    }
}

pub(super) fn app(mode: &'static str) -> Paired {
    let repo = mode == "repo-link";
    let pair = matches!(mode, "pr-pair" | "pr-initial");
    let choose = matches!(mode, "pr-choose" | "pr-pair");
    let cold = pair || choose || mode == "pr-restore";
    let no_text = cold || mode == "pr-only";
    let origin = if pair {
        "https://new.invalid"
    } else if choose {
        "https://desktop.invalid"
    } else {
        "https://test.invalid"
    };
    let connected = Arc::new(std::sync::OnceLock::new());
    let paired = connected.clone();
    let app = Paired::new(|| panic!("unexpected switch")).with_restore(move || {
        if cold {
            let start = Instant::now();
            while !RESTORE.load(Ordering::SeqCst) {
                assert!(start.elapsed() < Duration::from_secs(15));
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        let name = if pair {
            "New computer"
        } else if choose {
            "Test desktop"
        } else {
            "Test laptop"
        };
        let host = Computer::new(name.into(), move || {
            assert_eq!(SELECTED.load(Ordering::SeqCst), usize::from(choose || pair));
            let mut connection = crate::ios::read_only();
            connection
                .device
                .scopes
                .extend([MobileScope::Prompt, MobileScope::LinkedDrafts]);
            connection.submit = Some(Arc::new(move |action| match action {
                MobileAction::OpenLinkedDraft { target } => {
                    assert_eq!(COMMANDS.fetch_add(1, Ordering::SeqCst), 0);
                    assert!(target.project_id.is_none());
                    if repo {
                        assert_eq!(target.repository.as_deref(), Some("demo/garden"));
                        assert_eq!(target.provider.as_deref(), Some("codex"));
                        assert_eq!(target.model.as_deref(), Some("gpt-5"));
                    } else {
                        assert_eq!(target.pull_request.as_deref(), Some("demo/garden#42"));
                    }
                    Ok(Outcome::Opened(ID))
                }
                MobileAction::ContinueLinkedDraft { link_id, choice } => {
                    assert_eq!(COMMANDS.fetch_add(1, Ordering::SeqCst), 1);
                    assert_eq!(CHECKS.load(Ordering::SeqCst), 2);
                    assert_eq!(link_id, ID);
                    assert_eq!(
                        choice,
                        if repo {
                            MobileLinkChoice::Clone
                        } else {
                            MobileLinkChoice::Checkout
                        }
                    );
                    Ok(Outcome::Accepted)
                }
                _ => panic!("a linked draft must never send a prompt"),
            }));
            connection.read = Arc::new(move |request| {
                assert!(matches!(request, Request::Link(ID)));
                let check = CHECKS.fetch_add(1, Ordering::SeqCst);
                let state = if check < 2 {
                    if repo {
                        MobileLinkStatus::MissingRepository {
                            repository: "demo/garden".into(),
                            clone_parent: Some("Projects".into()),
                            error: None,
                        }
                    } else {
                        MobileLinkStatus::Checkout {
                            project: "Garden".into(),
                            error: None,
                        }
                    }
                } else {
                    assert!(check < 4);
                    MobileLinkStatus::Ready {
                        thread_id: CREATED.into(),
                        model: "gpt-5-mini".into(),
                        model_fallback: repo,
                        without_project: false,
                    }
                };
                Ok(Data::Linked(MobileLinkedDraft { link_id: ID, state }))
            });
            let old = if repo || no_text { DRAFT } else { "" };
            connection.drafts = Some(Drafts {
                values: [(CREATED.into(), old.into())].into(),
                save: Arc::new(|_, _| panic!("unchecked write")),
            });
            let mut page = history(threads().remove(1));
            page.thread.id = CREATED.into();
            page.thread.project = "Garden".into();
            page.thread.title = "Review the garden guide".into();
            page.thread.state = MobileThreadState::Idle;
            page.model = "gpt-5-mini".into();
            page.messages.clear();
            let mut catalog = Catalog::new(threads(), Default::default(), move |id, before| {
                assert_eq!(id, CREATED);
                assert!(before.is_none());
                assert_eq!(CHECKS.load(Ordering::SeqCst), 4);
                assert_eq!(READS.fetch_add(1, Ordering::SeqCst), 0);
                Ok(page.clone())
            })
            .with_connection(connection);
            catalog.set_link_writer(Arc::new(move |id, previous, new| {
                assert!(!no_text, "no draft writes for a bare pull request");
                assert_eq!(id, CREATED);
                assert_eq!(previous, old);
                assert_eq!(new, value(repo));
                assert_eq!(WRITES.fetch_add(1, Ordering::SeqCst), 0);
                Ok(())
            }));
            Ok(catalog)
        })
        .with_origin(origin)
        .on_select(|| {
            assert_eq!(SELECTED.fetch_add(1, Ordering::SeqCst), 0);
            Ok(())
        });
        let host = if pair {
            assert!(paired.set(host).is_ok());
            if mode == "pr-initial" {
                return Ok(Launch::Setup);
            }
            Computer::new("Test desktop".into(), || {
                panic!("saved desktop opened instead of new pairing")
            })
            .with_origin("https://desktop.invalid")
        } else {
            host
        };
        if choose {
            let other = Computer::new("Test laptop".into(), || panic!("wrong laptop"))
                .with_origin("https://test.invalid");
            let task =
                Computer::task_host("Test tasks".into(), || panic!("task host opened from link"))
                    .with_origin("https://tasks.invalid");
            Ok(Launch::Choose(vec![other, task, host]))
        } else {
            Ok(Launch::Resume(host))
        }
    });
    if !pair {
        return app;
    }
    app.with_pairing(move |source| {
        assert!(matches!(source, Source::Paste));
        let host = connected.get().expect("new computer").clone();
        Ok(Box::new(move || {
            Ok(Some(Offer::new(
                origin.into(),
                true,
                Route::Direct,
                move || {
                    assert_eq!(PAIRS.fetch_add(1, Ordering::SeqCst), 0);
                    Ok(host)
                },
            )))
        }))
    })
}

pub(super) fn check(root: &UIView, mode: &'static str) -> Option<&'static str> {
    thread_local! {static STAGE:Cell<u8>=const{Cell::new(0)};}
    let repo = mode == "repo-link";
    if mode == "invalid-link" {
        return invalid(root);
    }
    let pair = matches!(mode, "pr-pair" | "pr-initial");
    let choose = matches!(mode, "pr-choose" | "pr-pair");
    let cold = pair || choose || mode == "pr-restore";
    let no_text = cold || mode == "pr-only";
    let origin = if pair {
        "https://new.invalid"
    } else if choose {
        "https://desktop.invalid"
    } else {
        "https://test.invalid"
    };
    let url = if no_text {
        "bruhs://new?pr=demo%2Fgarden%2342"
    } else if repo {
        REPO
    } else {
        PULL
    };
    let step = STAGE.get();
    let show = |key| {
        super::super::connections::reveal(root, key);
        let button = button(root, key);
        let label = button.titleLabel().expect("action title");
        let mut size = button.bounds().size;
        size.height = f64::MAX;
        assert!(
            label.sizeThatFits(size).height <= button.bounds().size.height + 1.,
            "clipped {key}"
        );
        for key in [
            "linked-text",
            "linked-host",
            "linked-target",
            "linked-provider",
            "linked-model",
            "linked-fallback",
            "progress",
            "destination",
            "checkout-notice",
        ] {
            if let Some(label) = control(root, key) {
                let label = label.downcast::<UILabel>().expect("caption");
                size = label.bounds().size;
                size.height = f64::MAX;
                assert!(
                    label.sizeThatFits(size).height <= label.bounds().size.height + 1.,
                    "clipped {key}"
                );
            }
        }
    };
    let capture = |suffix| {
        !(pair && matches!(suffix, "ready" | "confirm"))
            && hold("PREPARE_READY", "--capture-prepare", suffix)
    };
    let choice = if repo {
        "confirm-clone"
    } else {
        "confirm-checkout"
    };
    match step {
        0 if cold => {
            control(root, "loading")?;
            assert!(peel::open_test_url(url));
            RESTORE.store(true, Ordering::SeqCst);
            STAGE.set(if choose {
                5
            } else if pair {
                8
            } else {
                1
            });
            return None;
        }
        5 | 6 => {
            let list = control(root, "hosts")?
                .downcast::<UITableView>()
                .expect("saved computers");
            assert!(list.indexPathForSelectedRow().is_none());
            assert_eq!(list.numberOfRowsInSection(0), 2);
            assert_eq!(
                spoken(root, "choose-link-host"),
                "Choose the computer for this linked draft."
            );
            let caption = control(root, "choose-link-host")?
                .downcast::<UILabel>()
                .expect("caption");
            let mut size = caption.bounds().size;
            size.height = f64::MAX;
            assert!(
                caption.sizeThatFits(size).height <= caption.bounds().size.height + 1.,
                "clipped chooser explanation"
            );
            let label = |index| {
                super::super::row(&list, index)
                    .accessibilityLabel(root.mtm())
                    .expect("computer name and origin")
                    .to_string()
            };
            assert_eq!(label(0), "Test laptop, https://test.invalid");
            assert_eq!(label(1), "Test desktop, https://desktop.invalid");
            assert!(control(root, "prepare-linked-draft").is_none());
            assert!(control(root, "manage-connections").is_none());
            assert!(button(root, "dismiss-link").bounds().size.height >= 44.);
            assert_eq!(SELECTED.load(Ordering::SeqCst), 0);
            assert_eq!(COMMANDS.load(Ordering::SeqCst), 0);
            assert!(!peel::open_test_url(url));
            if step == 5 {
                if capture("chooser") {
                    return None;
                }
                if pair {
                    assert_eq!(spoken(root, "pair-link-host"), "Connect a computer");
                    activate(root, "pair-link-host");
                    if peel::ios_text_scale() > 1. && control(root, "scan").is_some() {
                        check_setup_actions(root);
                    }
                    STAGE.set(8);
                } else {
                    activate(root, "dismiss-link");
                    STAGE.set(7);
                }
            } else {
                super::super::connections::select(&list, 1);
                STAGE.set(1);
            }
            return None;
        }
        8 => {
            control(root, "scan")?;
            assert_eq!(
                spoken(root, "setup-caption"),
                "Connect the computer for this linked draft."
            );
            assert_eq!(spoken(root, "paste"), "Paste pairing link");
            assert_eq!(spoken(root, "dismiss-link"), "Cancel");
            assert!(control(root, "advanced").is_none());
            assert!(control(root, "prepare-linked-draft").is_none());
            assert_eq!(PAIRS.load(Ordering::SeqCst), 0);
            assert_eq!(COMMANDS.load(Ordering::SeqCst), 0);
            assert!(!peel::open_test_url(url));
            if peel::ios_text_scale() > 1. {
                for key in ["setup-title", "setup-caption", "wifi", "sharing", "access"] {
                    let label = control(root, key)?
                        .downcast::<UILabel>()
                        .expect("setup text");
                    let mut size = label.bounds().size;
                    let height = size.height;
                    size.height = f64::MAX;
                    let needed = label.sizeThatFits(size).height;
                    assert!(
                        needed <= height + 1.,
                        "clipped setup {key}, need {needed} have {height}"
                    );
                }
                check_setup_actions(root);
                let container = button(root, "scan")
                    .superview()?
                    .downcast::<objc2_ui_kit::UIScrollView>()
                    .expect("setup scroller");
                if !choose {
                    super::super::connections::reveal(root, "dismiss-link");
                    if container.contentSize().height > container.bounds().size.height + 1. {
                        assert!(container.contentOffset().y > 0.);
                    }
                }
                println!(
                    "SETUP_LAYOUT scale={} height={} content={} offset={}",
                    peel::ios_text_scale(),
                    container.bounds().size.height,
                    container.contentSize().height,
                    container.contentOffset().y
                );
            }
            if capture("setup") {
                return None;
            }
            activate(root, "paste");
            STAGE.set(9);
            return None;
        }
        9 => {
            let details = control(root, "pair-origin")?
                .downcast::<objc2_ui_kit::UITextView>()
                .expect("pairing address");
            let text = details.text().to_string();
            assert!(text.contains(origin) && text.contains("only this computer"));
            assert!(details.bounds().size.height > 0.);
            assert_eq!(spoken(root, "pair"), "Pair");
            assert_eq!(PAIRS.load(Ordering::SeqCst), 0);
            assert_eq!(COMMANDS.load(Ordering::SeqCst), 0);
            assert_eq!(SELECTED.load(Ordering::SeqCst), 0);
            assert!(control(root, "prepare-linked-draft").is_none());
            if capture("pair") {
                return None;
            }
            activate(root, "pair");
            STAGE.set(1);
            return None;
        }
        7 => {
            let list = control(root, "hosts")?
                .downcast::<UITableView>()
                .expect("saved computers");
            assert_eq!(list.numberOfRowsInSection(0), 3);
            assert!(control(root, "choose-link-host").is_none());
            assert!(!peel::open_test_url("bruhs://thread/phone-1?prompt=No"));
            assert!(peel::open_test_url(url));
            STAGE.set(6);
            return None;
        }
        0 => {
            control(root, "results")?;
            assert!(peel::open_test_url("bruhs://new?prompt=Two&repo=bad"));
            assert!(spoken(root, "invalid-link").contains("unreadable repository"));
            assert!(control(root, "prepare-linked-draft").is_none());
            activate(root, "dismiss-invalid-link");
            for invalid in [
                "bruhs://new?prompt=One&host=other",
                "bruhs://new?pr=demo%2Fgarden%2342&prompt=Three&repo=demo%2Fgarden",
                "https://other.invalid/prompt#/new?prompt=Four",
            ] {
                assert!(!peel::open_test_url(invalid));
            }
            assert!(peel::open_test_url(url));
        }
        1 | 3 => {
            let prepare = step == 1;
            let key = if prepare {
                "prepare-linked-draft"
            } else {
                "open-linked-draft"
            };
            control(root, key)?;
            if no_text {
                assert!(control(root, "linked-text").is_none());
            } else {
                assert_eq!(spoken(root, "linked-text"), TEXT);
            }
            assert_eq!(PAIRS.load(Ordering::SeqCst), usize::from(pair));
            assert_eq!(spoken(root, "linked-host"), origin);
            assert!(spoken(root, "linked-target").contains(if repo {
                "demo/garden"
            } else {
                "demo/garden#42"
            }));
            assert_eq!(control(root, "linked-fallback").is_some(), repo && !prepare);
            assert_eq!(
                spoken(root, key),
                if prepare {
                    "Prepare on computer"
                } else if repo {
                    "Append to saved draft"
                } else if no_text {
                    "Open thread"
                } else {
                    "Open draft"
                }
            );
            assert_eq!(COMMANDS.load(Ordering::SeqCst), if prepare { 0 } else { 2 });
            assert_eq!(READS.load(Ordering::SeqCst), 0);
            assert_eq!(WRITES.load(Ordering::SeqCst), 0);
            assert!(!peel::open_test_url(url));
            show(key);
            if capture(if prepare { "review" } else { "ready" }) {
                return None;
            }
            activate(root, key);
        }
        2 => {
            control(root, choice)?;
            assert!(button(root, choice).isEnabled());
            assert!(button(root, "without-project").isEnabled());
            assert_eq!(COMMANDS.load(Ordering::SeqCst), 1);
            assert_eq!(CHECKS.load(Ordering::SeqCst), 1);
            assert!(!peel::open_test_url(url));
            if no_text {
                assert!(control(root, "linked-text").is_none());
            } else {
                assert_eq!(spoken(root, "linked-text"), TEXT);
            }
            assert_eq!(PAIRS.load(Ordering::SeqCst), usize::from(pair));
            assert_eq!(spoken(root, "linked-host"), origin);
            assert!(button(root, "close-progress").isEnabled());
            show("without-project");
            show(choice);
            if capture("confirm") {
                return None;
            }
            activate(root, choice);
        }
        4 => {
            control(root, "message")?;
            if capture("open") {
                return None;
            }
            assert_eq!(
                editor(root, "message").text().to_string(),
                if no_text { DRAFT.into() } else { value(repo) }
            );
            assert!(button(root, "send").isEnabled());
            assert_eq!(spoken(root, "status"), "Garden");
            assert_eq!(SELECTED.load(Ordering::SeqCst), usize::from(choose || pair));
            assert_eq!(COMMANDS.load(Ordering::SeqCst), 2);
            let writes = usize::from(!no_text);
            assert_eq!(WRITES.load(Ordering::SeqCst), writes);
            assert_eq!(READS.load(Ordering::SeqCst), 1);
            println!(
                "PREPARE_RESULT {mode} commands=2 prompt_sends=0 link_checks=4 reads=1 writes={writes}"
            );
            return Some(mode);
        }
        _ => unreachable!(),
    }
    STAGE.set(step + 1);
    None
}

fn check_setup_actions(root: &UIView) {
    for key in ["scan", "paste", "dismiss-link"] {
        let control = button(root, key);
        let title = control.titleLabel().expect("pairing action title");
        let needed = title.intrinsicContentSize().width;
        let width = title.bounds().size.width;
        println!(
            "SETUP_ACTION {key} width={width} needed={needed} button={}",
            control.bounds().size.width
        );
        assert!(
            needed <= width + 1.,
            "clipped setup action {key}, need {needed} have {width}"
        );
    }
}

fn invalid(root: &UIView) -> Option<&'static str> {
    thread_local! {static SHOWN:Cell<bool>=const{Cell::new(false)};}
    control(root, "results")?;
    if !SHOWN.replace(true) {
        let start = Instant::now();
        assert!(peel::open_test_url("bruhs://new?pr=invalid"));
        println!("INVALID_PRESENT elapsed_us={}", start.elapsed().as_micros());
        return None;
    }
    assert_eq!(spoken(root, "dismiss-invalid-link"), "Dismiss link error");
    assert_eq!(spoken(root,"invalid-link"),"The link has an unreadable pull request. Use a GitHub pull request URL or owner/repository#number.");
    let label = control(root, "invalid-link")?
        .downcast::<UILabel>()
        .expect("feedback caption");
    let mut size = label.bounds().size;
    let height = size.height;
    size.height = f64::MAX;
    assert!(
        label.sizeThatFits(size).height <= height + 1.,
        "clipped feedback"
    );
    assert!(button(root, "dismiss-invalid-link").bounds().size.height >= 44.);
    assert!(control(root, "prepare-linked-draft").is_none());
    if hold("PREPARE_READY", "--capture-prepare", "error") {
        return None;
    }
    activate(root, "dismiss-invalid-link");
    assert!(control(root, "invalid-link").is_none());
    assert!(control(root, "results").is_some());
    assert_eq!(COMMANDS.load(Ordering::SeqCst), 0);
    assert_eq!(CHECKS.load(Ordering::SeqCst), 0);
    assert_eq!(READS.load(Ordering::SeqCst), 0);
    assert_eq!(WRITES.load(Ordering::SeqCst), 0);
    println!(
        "PREPARE_RESULT invalid-link commands=0 prompt_sends=0 link_checks=0 reads=0 writes=0"
    );
    Some("invalid-link")
}
