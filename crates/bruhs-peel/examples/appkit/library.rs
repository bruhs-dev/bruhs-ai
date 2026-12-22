use super::mac::{
    control, draft, enter, find_control, press, schedule_driver, send_key, test_window,
};
use bruhs_models::{KnowledgeDocument, PersonProfile, SourceClip};
use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{
    NSEventModifierFlags as Mod, NSTableView, NSTextField, NSTextInputClient, NSTextView,
};
use objc2_foundation::{NSRange, NSString};
use std::{
    fs,
    time::{Duration, Instant},
};

#[path = "library/ledger.rs"]
mod ledger;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Probe {
    Read,
    Write,
    People,
    Meetings,
    Life,
    Ledger,
    Licenses,
}

pub(super) fn navigate(window: &objc2_app_kit::NSWindow, destination: &str) {
    assert!(super::mac::shortcut(window, "k", 40, false));
    super::creation::type_field(
        window,
        "command-query",
        "Search commands and threads",
        destination,
    );
    enter(window);
}

pub fn run(probe: Probe) -> std::io::Result<()> {
    let root = std::sync::Arc::new(bruhs_os::temp::tempdir()?);
    let source = root.path().join("saved.json");
    let mut saved = serde_json::json!({
        "threads": [],
        "knowledge_documents": [KnowledgeDocument::new("Harvest", "Orchard notes", 1)],
        "source_clips": [SourceClip::new("Weather", "https://weather.invalid", "Forecast", 2)],
        "people_cache":{"records":[PersonProfile::new("Robin"), PersonProfile::new("Dana")]}
    });
    if probe == Probe::Meetings {
        let now = bruhs_models::EpochMs::now();
        let meeting = bruhs_models::Meeting::new("Roadmap", now.as_f64());
        saved["people_cache"]["records"][1]["observations"] =
            serde_json::json!([bruhs_models::PersonObservation {
                at_meeting_id: meeting.id.clone(),
                kind: bruhs_models::ObservationKind::ActionItemOwner,
                text: "Invite reviewers".into(),
                created_at: now.as_millis(),
            }]);
        let id = meeting.id.clone();
        saved["meeting_cache"] =
            serde_json::json!({"records":{(id.clone()):meeting},"transcripts":{}});
        saved["meeting_cache"]["records"][&id]["summary"] = serde_json::json!({
            "tldr":"Plan agreed","decisions":["Ship on Friday"],"action_items":[],"topics":[]
        });
    }
    let bytes = serde_json::to_vec(&saved)?;
    fs::write(&source, &bytes)?;
    let workspace = root.clone();
    let files = FileStore::new(
        move |_, _| unreachable!("unexpected file write in {}", workspace.path().display()),
        |_| false,
    );
    let services = DesktopServices::from(files);
    let services = if probe == Probe::Licenses {
        services.with_about(bruhs_peel::chat::About {
            version: "fixture",
            load: || {
                Ok(vec![bruhs_peel::chat::Component {
                    name: "Orchard".into(),
                    version: Some("1.0".into()),
                    bundle: "Test".into(),
                    license: "MIT".into(),
                    source: None,
                    texts: vec!["Fixture notice".into()],
                }])
            },
            open: std::sync::Arc::new(|_| false),
        })
    } else {
        services
    };
    let services = if probe != Probe::Read {
        services.with_desktop_workspace(source.clone())
    } else {
        services.with_desktop_history(source.clone())
    };
    let model = desktop_with_files(
        Some(root.path()),
        Some(root.path()),
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        services,
        |_| unreachable!(),
    )?;
    schedule_driver(true, move || {
        let ok = std::panic::catch_unwind(|| {
            let window = test_window();
            let editor = draft(&window);
            assert!(window.makeFirstResponder(Some(&editor)));
            // SAFETY: The fixture draft is empty and belongs to the test window on this thread.
            unsafe {
                editor.insertText_replacementRange(
                    &NSString::from_str("untouched draft"),
                    NSRange::new(0, 0),
                );
            }
            if probe == Probe::Licenses {
                press(&window, "settings");
                press(&window, "settings-about");
                press(&window, "about-open-licenses");
                return;
            }
            navigate(
                &window,
                match probe {
                    Probe::Meetings => "Meetings",
                    Probe::Life | Probe::Ledger => "Life",
                    Probe::People => "People",
                    Probe::Read | Probe::Write => "Knowledge",
                    Probe::Licenses => unreachable!(),
                },
            );
        })
        .is_ok();
        if !ok {
            drop(root);
            std::process::exit(1)
        }
        if probe == Probe::Licenses {
            wait(
                "licenses-search",
                Instant::now(),
                check_licenses,
                move || {
                    drop(root);
                    println!("AppKit license browser passed");
                    std::process::exit(0);
                },
            );
            return;
        }
        if probe == Probe::Meetings {
            wait("meeting-history", Instant::now(), check_all, move || {
                wait(
                    "meeting-history",
                    Instant::now(),
                    check_decision,
                    move || {
                        wait("meeting-history", Instant::now(), open_recent, move || {
                            wait("people-profile", Instant::now(), check_owner, move || {
                                let ok = fs::read(source).is_ok_and(|current| current == bytes);
                                drop(root);
                                if ok {
                                    println!("AppKit meeting history passed");
                                }
                                std::process::exit(i32::from(!ok));
                            });
                        });
                    },
                );
            });
            return;
        }
        if probe == Probe::Ledger {
            ledger::run(move || {
                drop(root);
                println!("AppKit Life ledger passed");
                std::process::exit(0);
            });
            return;
        }
        if probe == Probe::Life {
            wait("life-first", Instant::now(), begin_life, move || {
                wait("life-records", Instant::now(), check_life, move || {
                    let ok = fs::read(&source)
                        .ok()
                        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
                        .is_some_and(|data| {
                            data["life_context"]["finance"]["accounts"][0]["name"] == "Orchard"
                                && data["knowledge_documents"][0]["title"] == "Harvest"
                        });
                    drop(root);
                    if ok {
                        println!("AppKit Life write passed");
                    }
                    std::process::exit(i32::from(!ok));
                });
            });
            return;
        }
        if probe == Probe::People {
            wait("people-search", Instant::now(), edit_contact, move || {
                wait("people-contact", Instant::now(), check_contact, move || {
                    let ok = fs::read(&source)
                        .ok()
                        .and_then(|data| serde_json::from_slice::<serde_json::Value>(&data).ok())
                        .is_some_and(|state| {
                            let profile = &state["relationships"][0];
                            profile["company"] == "Orchard" && profile["notes"] == NOTES
                        })
                        && fs::read(source.with_extension("json.bak"))
                            .is_ok_and(|data| data == bytes);
                    drop(root);
                    if ok {
                        println!("AppKit People write passed");
                    }
                    std::process::exit(i32::from(!ok));
                });
            });
            return;
        }
        if probe == Probe::Write {
            wait(
                "knowledge-search",
                Instant::now(),
                begin_revision,
                move || {
                    wait(
                        "knowledge-body",
                        Instant::now(),
                        check_revision,
                        move || {
                            wait("citation-search", Instant::now(), check_links, move || {
                                let ok = fs::read(&source)
                                    .ok()
                                    .and_then(|data| {
                                        serde_json::from_slice::<serde_json::Value>(&data).ok()
                                    })
                                    .is_some_and(|state| {
                                        let doc = &state["knowledge_documents"][0];
                                        doc["body_markdown"] == REVISED
                                            && doc["versions"][0]["body_markdown"]
                                                == "Orchard notes"
                                    })
                                    && fs::read(source.with_extension("json.bak"))
                                        .is_ok_and(|data| data == bytes);
                                drop(root);
                                if ok {
                                    println!("AppKit library write passed");
                                }
                                std::process::exit(i32::from(!ok));
                            });
                        },
                    );
                },
            );
            return;
        }
        wait(
            "knowledge-search",
            Instant::now(),
            || check(false, "knowledge-search"),
            move || {
                wait(
                    "people-search",
                    Instant::now(),
                    || check(true, "people-search"),
                    move || {
                        let ok = fs::read(source).is_ok_and(|current| current == bytes);
                        drop(root);
                        if ok {
                            println!("AppKit library passed");
                        }
                        std::process::exit(i32::from(!ok));
                    },
                );
            },
        );
    });
    peel::run("Peel checks", 1180, 820, model)
}

fn wait(key: &'static str, start: Instant, step: fn(), done: impl FnOnce() + Send + 'static) {
    let delay = DispatchTime::try_from(Duration::from_millis(50))
        .expect("represent the library polling delay");
    DispatchQueue::main()
        .after(delay, move || {
            let window = test_window();
            if (find_control(&window, key).is_none()
                || find_control(&window, "knowledge-saving").is_some())
                && start.elapsed() < Duration::from_secs(5)
            {
                return wait(key, start, step, done);
            }
            let ok = std::panic::catch_unwind(step).is_ok();
            if !ok {
                drop(done);
                std::process::exit(1)
            }
            done();
        })
        .expect("schedule library");
}

fn check(people: bool, key: &str) {
    let window = test_window();
    let search = control(&window, key)
        .downcast::<NSTextField>()
        .expect("library search field");
    let field = search
        .currentEditor()
        .expect("search focus")
        .downcast::<NSTextView>()
        .expect("native search field editor");
    let rows = control(
        &window,
        if people {
            "people-list"
        } else {
            "knowledge-list"
        },
    )
    .downcast::<NSTableView>()
    .expect("library results table");
    assert_eq!(rows.numberOfRows(), 2);
    let query = if people { "Robin" } else { "Orchard" };
    // SAFETY: The selected search field is an empty native editor in the active test window.
    unsafe {
        field.insertText_replacementRange(&NSString::from_str(query), NSRange::new(0, 0));
    }
    assert_eq!(rows.numberOfRows(), 1);
    assert!(window.makeFirstResponder(Some(&rows)));
    send_key(&window, "\u{f701}", 125, Mod::Function);
    enter(&window);
    let detail = control(
        &window,
        if people {
            "people-profile"
        } else {
            "knowledge-detail"
        },
    )
    .downcast::<NSTextView>()
    .expect("selectable library detail");
    assert!(detail.string().to_string().contains(query));
    send_key(&window, "\u{1b}", 53, Mod::empty());
    if people {
        press(&window, "library-chat");
        let restored = draft(&window);
        assert!(window.firstResponder().as_deref() == Some(&*restored));
        assert_eq!(restored.string().to_string(), "untouched draft");
    } else {
        navigate(&window, "People");
    }
}

const REVISED: &str = "Orchard notes\n\n**Harvest** 🍊";

fn begin_revision() {
    let window = test_window();
    let rows = control(&window, "knowledge-list")
        .downcast::<NSTableView>()
        .expect("library list");
    assert!(window.makeFirstResponder(Some(&rows)));
    send_key(&window, "\u{f729}", 115, Mod::Function);
    enter(&window);
    let title = control(&window, "knowledge-title")
        .downcast::<NSTextField>()
        .expect("document title");
    assert!(title.currentEditor().is_some());
    enter(&window);
    let text = control(&window, "knowledge-body")
        .downcast::<NSTextView>()
        .expect("Markdown editor");
    assert!(window.firstResponder().as_deref() == Some(&*text));
    assert_eq!(text.string().to_string(), "Orchard notes");
    // SAFETY: The fixture owns this focused native editor and the range spans its current text.
    unsafe {
        text.insertText_replacementRange(
            &NSString::from_str(REVISED),
            NSRange::new(0, text.string().length()),
        );
    }
    window.setContentSize(objc2_foundation::NSSize::new(620., 470.));
    assert_eq!(text.string().to_string(), REVISED);
    assert!(window.firstResponder().as_deref() == Some(&*text));
    let selection = NSRange::new(17, 7);
    let source: &objc2_app_kit::NSText = &text;
    source.setSelectedRange(selection);
    assert_eq!(source.selectedRange(), selection);
    press(&window, "knowledge-preview-toggle");
    let preview = control(&window, "knowledge-document-preview")
        .downcast::<NSTextView>()
        .expect("rendered preview");
    assert!(window.firstResponder().as_deref() == Some(&*preview));
    let rendered = preview.string().to_string();
    assert!(rendered.contains("Harvest") && !rendered.contains("**"));
    window.setContentSize(objc2_foundation::NSSize::new(910., 690.));
    send_key(&window, "\u{1b}", 53, Mod::empty());
    let restored = control(&window, "knowledge-body")
        .downcast::<NSTextView>()
        .expect("editor after preview");
    assert!(window.firstResponder().as_deref() == Some(&*restored));
    assert_eq!(restored.string().to_string(), REVISED);
    assert_eq!(
        NSTextInputClient::selectedRange(&*restored),
        selection,
        "preview lost the selected text"
    );
    let undo = restored.undoManager().expect("document undo manager");
    assert!(undo.canUndo(), "preview lost undo");
    undo.undo();
    assert_eq!(restored.string().to_string(), "Orchard notes");
    undo.redo();
    assert_eq!(restored.string().to_string(), REVISED);
    assert!(super::mac::shortcut(&window, "s", 1, false));
}

fn check_revision() {
    let window = test_window();
    let detail = control(&window, "knowledge-body")
        .downcast::<NSTextView>()
        .expect("document detail");
    assert!(detail.string().to_string().contains(REVISED));
    press(&window, "knowledge-history");
    let versions = control(&window, "knowledge-versions")
        .downcast::<NSTableView>()
        .expect("version history");
    assert!(window.firstResponder().as_deref() == Some(&*versions));
    send_key(&window, "\u{f729}", 115, Mod::Function);
    enter(&window);
    let previous = control(&window, "knowledge-version-preview")
        .downcast::<NSTextView>()
        .expect("version preview");
    assert!(previous.string().to_string().contains("Orchard notes"));
    assert!(!previous.string().to_string().contains("Harvest**"));
    send_key(&window, "\u{1b}", 53, Mod::empty());
    press(&window, "knowledge-citations");
    let search = control(&window, "citation-search")
        .downcast::<NSTextField>()
        .expect("source search");
    assert!(search.currentEditor().is_some());
    send_key(&window, "\u{f701}", 125, Mod::Function);
    enter(&window);
    let cited = control(&window, "citation-cited")
        .downcast::<NSTableView>()
        .expect("cited sources");
    assert_eq!(cited.numberOfRows(), 1);
    press(&window, "knowledge-cancel");
    press(&window, "knowledge-discard");
    assert!(control(&window, "knowledge-title")
        .downcast::<NSTextField>()
        .expect("document title")
        .currentEditor()
        .is_some());
    press(&window, "knowledge-links");
}

fn check_links() {
    let window = test_window();
    let search = control(&window, "citation-search")
        .downcast::<NSTextField>()
        .expect("record search");
    assert!(search.currentEditor().is_some());
    let records = control(&window, "citation-sources")
        .downcast::<NSTableView>()
        .expect("link candidates");
    assert_eq!(records.numberOfRows(), 2);
    send_key(&window, "\u{f701}", 125, Mod::Function);
    enter(&window);
    let linked = control(&window, "citation-cited")
        .downcast::<NSTableView>()
        .expect("linked records");
    assert_eq!(linked.numberOfRows(), 1);
    press(&window, "knowledge-cancel");
    press(&window, "knowledge-discard");
    let body = control(&window, "knowledge-body")
        .downcast::<NSTextView>()
        .expect("reopened editor");
    assert_eq!(body.string().to_string(), REVISED);
    press(&window, "knowledge-delete");
    let cancel = control(&window, "knowledge-cancel");
    assert!(window.firstResponder().as_deref() == Some(&*cancel));
    send_key(&window, "\u{1b}", 53, Mod::empty());
    assert!(control(&window, "knowledge-title")
        .downcast::<NSTextField>()
        .expect("document title")
        .currentEditor()
        .is_some());
    press(&window, "knowledge-ask");
    let restored = draft(&window);
    assert!(window.firstResponder().as_deref() == Some(&*restored));
    let value = restored.string().to_string();
    assert!(value.starts_with("untouched draft\n\n"));
    assert!(value.contains(REVISED));
    assert!(value.contains("</local_document>"));
}

const NOTES: &str = "First visit\n🍊 greenhouse";

fn edit_contact() {
    let window = test_window();
    let rows = control(&window, "people-list")
        .downcast::<NSTableView>()
        .expect("people list");
    assert!(window.makeFirstResponder(Some(&rows)));
    send_key(&window, "\u{f729}", 115, Mod::Function);
    enter(&window);
    press(&window, "people-contact");
    let field = control(&window, "contact-company")
        .downcast::<NSTextField>()
        .expect("company");
    let input = field
        .currentEditor()
        .expect("active company field")
        .downcast::<NSTextView>()
        .expect("company text editor");
    // SAFETY: The empty company field belongs to this window on the main thread.
    unsafe {
        input.insertText_replacementRange(&NSString::from_str("Orchard"), NSRange::new(0, 0));
    }
    for key in [
        "contact-role",
        "contact-email",
        "contact-phone",
        "contact-location",
    ] {
        enter(&window);
        let field = control(&window, key)
            .downcast::<NSTextField>()
            .expect("contact text field");
        assert!(
            field.currentEditor().is_some(),
            "Return did not reach {key}"
        );
    }
    enter(&window);
    let text = control(&window, "contact-notes")
        .downcast::<NSTextView>()
        .expect("contact notes editor");
    assert!(window.firstResponder().as_deref() == Some(&*text));
    // SAFETY: The fixture starts with an empty notes editor owned by this window.
    unsafe {
        text.insertText_replacementRange(&NSString::from_str(NOTES), NSRange::new(0, 0));
    }
    window.setContentSize(objc2_foundation::NSSize::new(520., 540.));
    assert_eq!(text.string().to_string(), NOTES);
    assert!(window.firstResponder().as_deref() == Some(&*text));
    assert!(super::mac::shortcut(&window, "s", 1, false));
}

fn check_contact() {
    let window = test_window();
    let person = control(&window, "people-profile")
        .downcast::<NSTextView>()
        .expect("saved profile");
    let content = person.string().to_string();
    assert!(content.contains(NOTES) && content.contains("Orchard"));
    let back = control(&window, "people-back");
    assert!(window.firstResponder().as_deref() == Some(&*back));
    press(&window, "people-timeline");
    let activity = control(&window, "timeline-text")
        .downcast::<NSTextView>()
        .expect("activity editor");
    assert!(window.firstResponder().as_deref() == Some(&*activity));
    // SAFETY: This fixture opens a new, empty activity draft in the current window.
    unsafe {
        activity.setMarkedText_selectedRange_replacementRange(
            &NSString::from_str("に"),
            NSRange::new(1, 0),
            NSRange::new(0, 0),
        );
        assert!(NSTextInputClient::hasMarkedText(&*activity));
    }
    send_key(&window, "\u{1b}", 53, Mod::empty());
    assert!(window.firstResponder().as_deref() == Some(&*activity));
    assert!(find_control(&window, "knowledge-discard").is_none());
    // SAFETY: Replace the entire current draft whether AppKit cleared marked text or kept it.
    unsafe {
        activity.insertText_replacementRange(
            &NSString::from_str("Meet tomorrow"),
            NSRange::new(0, activity.string().to_string().encode_utf16().count()),
        );
    }
    enter(&window);
    let items = find_control(&window, "timeline-list")
        .expect("Return should add the activity")
        .downcast::<NSTableView>()
        .expect("activity table");
    assert_eq!(items.numberOfRows(), 1);
    send_key(&window, "\u{1b}", 53, Mod::empty());
    press(&window, "knowledge-discard");
    press(&window, "people-timeline");
    assert!(find_control(&window, "timeline-empty").is_some());
    let empty = control(&window, "timeline-text");
    assert!(window.firstResponder().as_deref() == Some(&*empty));
    send_key(&window, "\u{1b}", 53, Mod::empty());
    let profile = find_control(&window, "people-profile")
        .expect("Escape from activity should restore the profile");
    assert!(window.firstResponder().as_deref() == Some(&*profile));
    press(&window, "library-chat");
    let restored = draft(&window);
    assert_eq!(restored.string().to_string(), "untouched draft");
    assert!(window.firstResponder().as_deref() == Some(&*restored));
}

fn enter_life_field(key: &str, value: &str) {
    let window = test_window();
    let field = control(&window, key)
        .downcast::<NSTextField>()
        .expect("Life input");
    let expected = if key == "life-first" {
        bruhs_models::finance_copy::ACCOUNT_NAME
    } else {
        bruhs_models::finance_copy::ACCOUNT_BALANCE
    };
    assert_eq!(
        objc2_app_kit::NSAccessibility::accessibilityLabel(&*field)
            .expect("Life label")
            .to_string(),
        expected.label,
    );
    assert!(field.isBezeled());
    let editor = field
        .currentEditor()
        .expect("active Life field")
        .downcast::<NSTextView>()
        .expect("Life field editor");
    // SAFETY: This empty field belongs to the fixture window on the main thread.
    unsafe {
        editor.insertText_replacementRange(&NSString::from_str(value), NSRange::new(0, 0));
    }
    assert_eq!(editor.string().to_string(), value);
}

fn begin_life() {
    let window = test_window();
    press(&window, "life-account");
    enter_life_field("life-first", "Orchard");
    enter(&window);
    enter_life_field("life-second", "123.45");
    window.setContentSize(objc2_foundation::NSSize::new(540., 580.));
    let amount = control(&window, "life-second")
        .downcast::<NSTextField>()
        .expect("amount field");
    assert_eq!(amount.stringValue().to_string(), "123.45");
    assert!(amount.currentEditor().is_some());
    enter(&window);
}

fn check_life() {
    let window = test_window();
    let first = control(&window, "life-first")
        .downcast::<NSTextField>()
        .expect("account name field");
    assert!(first.currentEditor().is_some());
    assert_eq!(first.stringValue().to_string(), "");
    let rows = control(&window, "life-records")
        .downcast::<NSTableView>()
        .expect("Life records");
    assert_eq!(rows.numberOfRows(), 1);
    assert!(window.makeFirstResponder(Some(&rows)));
    send_key(&window, "\u{f729}", 115, Mod::Function);
    enter(&window);
    let detail = control(&window, "life-detail")
        .downcast::<NSTextView>()
        .expect("Life detail");
    let saved = detail.string().to_string();
    assert!(
        saved.contains("Orchard") && saved.contains("123.45"),
        "{saved}"
    );
    press(&window, "life-chat");
    let editor = draft(&window);
    assert_eq!(editor.string().to_string(), "untouched draft");
    assert!(window.firstResponder().as_deref() == Some(&*editor));
}

fn check_licenses() {
    let window = test_window();
    let search = control(&window, "licenses-search")
        .downcast::<NSTextField>()
        .expect("license search");
    let editor = search
        .currentEditor()
        .expect("search focused")
        .downcast::<NSTextView>()
        .expect("field editor");
    // SAFETY: The field editor is active and empty on the main thread.
    unsafe {
        editor.insertText_replacementRange(&NSString::from_str("mit orchard"), NSRange::new(0, 0));
    }
    window.setContentSize(objc2_foundation::NSSize::new(540., 520.));
    assert!(search.currentEditor().is_some());
    enter(&window);
    let notice = control(&window, "licenses-notice")
        .downcast::<NSTextView>()
        .expect("notice document");
    assert_eq!(notice.string().to_string(), "Fixture notice");
    assert!(window.firstResponder().as_deref() == Some(&*notice));
    send_key(&window, "\u{1b}", 53, Mod::empty());
    let rows = control(&window, "licenses-list");
    assert!(window.firstResponder().as_deref() == Some(&*rows));
    send_key(&window, "\u{1b}", 53, Mod::empty());
    let field = control(&window, "licenses-search")
        .downcast::<NSTextField>()
        .expect("restored search");
    assert!(field.currentEditor().is_some());
    assert_eq!(field.stringValue().to_string(), "");
    send_key(&window, "\u{1b}", 53, Mod::empty());
    assert!(window.firstResponder().as_deref() == Some(&*control(&window, "about-open-licenses")));
    press(&window, "settings-close");
    assert_eq!(draft(&window).string().to_string(), "untouched draft");
}

fn capture_history(name: &str) {
    if let Some(dir) = std::env::var_os("BRUHS_APPKIT_HISTORY_CAPTURES") {
        super::mac::save_window(&test_window(), &std::path::Path::new(&dir).join(name));
    }
}

fn check_all() {
    let window = test_window();
    let list = control(&window, "meeting-history")
        .downcast::<NSTableView>()
        .expect("saved meetings list");
    assert!(window.firstResponder().as_deref() == Some(&*list));
    assert_eq!(list.numberOfRows(), 1);
    capture_history("all.png");
    press(&window, "meeting-decisions");
}

fn open_recent() {
    let window = test_window();
    let list = control(&window, "meeting-history")
        .downcast::<NSTableView>()
        .expect("meeting results");
    assert_eq!(list.numberOfRows(), 1);
    assert_eq!(list.selectedRow(), 0);
    assert!(window.firstResponder().as_deref() == Some(&*list));
    enter(&window);
}

fn check_decision() {
    capture_history("decisions.png");
    open_recent();
    let window = test_window();
    let summary = control(&window, "meeting-summary")
        .downcast::<NSTextView>()
        .expect("meeting summary");
    assert!(window.firstResponder().as_deref() == Some(&*summary));
    let text = summary.string().to_string();
    capture_history("summary.png");
    assert!(text.contains("Roadmap") && text.contains("Ship on Friday"));
    send_key(&window, "\u{1b}", 53, Mod::empty());
    assert!(find_control(&window, "meeting-summary").is_none());
    let list = control(&window, "meeting-history");
    assert!(window.firstResponder().as_deref() == Some(&*list));
    press(&window, "meeting-follow-ups");
}

fn check_owner() {
    let window = test_window();
    let profile = control(&window, "people-profile")
        .downcast::<NSTextView>()
        .expect("follow up owner");
    assert!(profile.string().to_string().contains("Dana"));
    assert!(window.firstResponder().as_deref() == Some(&*profile));
    press(&window, "library-chat");
    let editor = draft(&window);
    assert!(window.firstResponder().as_deref() == Some(&*editor));
    assert_eq!(editor.string().to_string(), "untouched draft");
}
