#[path = "../examples/support/catalog.rs"]
mod catalog;
use bruhs_peel::companion::Inbox;
use peel::{Control, Input, Session};

fn keys(ui: &Session<Inbox>, name: &str) -> Vec<u64> {
    let Control::List { rows, .. } = &ui.node(name).expect("mounted list").control else {
        panic!("list")
    };
    rows.items().iter().map(|row| row.id).collect()
}

#[test]
fn companion_sorts_working_separately_and_keeps_pins_local() {
    let mut ui = Session::new(catalog::sample(), 390., 844.);
    assert_eq!(keys(&ui, "working"), [0, 4]);
    assert_eq!(keys(&ui, "results"), [3, 2, 1]);
    assert!(ui.input("working-toggle", Input::Activate));
    assert!(ui.node("working").is_none());
    assert!(ui.input("search-inbox", Input::Activate));
    assert!(ui.input("search", Input::Edit("MAIN pinned working".into())));
    assert_eq!(keys(&ui, "results"), [0]);
    assert!(ui.input("search", Input::Cancel));
    assert!(ui.node("working").is_none());
    assert!(ui.input("working-toggle", Input::Activate));
    assert!(ui.input("working", Input::Open(4)));
    assert_eq!(ui.model().opened().unwrap().id, "phone-4");
    assert!(ui.input("pin", Input::Activate));
    assert!(ui.input("back", Input::Activate));
    assert_eq!(keys(&ui, "working"), [4, 0]);
    assert_eq!(ui.node("working").unwrap().selected, Some(4));
    assert!(ui.model().pins().contains("phone-4"));
}

#[test]
fn companion_filters_project_status_and_context_without_changing_identity() {
    let mut ui = Session::new(catalog::sample(), 390., 844.);
    assert!(ui.input("filter", Input::Activate));
    assert!(ui.input("active", Input::Activate));
    assert_eq!(keys(&ui, "results"), [0, 4, 3, 1]);
    assert!(ui.input("filter", Input::Activate));
    assert!(ui.input("projects", Input::Activate));
    let grouped = keys(&ui, "results");
    assert_eq!(
        grouped
            .iter()
            .copied()
            .filter(|k| *k < 5)
            .collect::<Vec<_>>(),
        [0, 4, 3, 1, 2]
    );
    assert!(ui.input("results", Input::Open(grouped[2])));
    assert!(!keys(&ui, "results").contains(&4));
    assert!(ui.model().opened().is_none());
    assert!(ui.input("results", Input::Open(grouped[2])));
    assert_eq!(keys(&ui, "results"), grouped);
    assert!(ui.input("filter", Input::Activate));
    assert!(ui.input("context", Input::Activate));
    assert_eq!(keys(&ui, "results"), [0, 1, 3, 2, 4]);
    assert!(ui.input("search-inbox", Input::Activate));
    assert!(ui.input("search", Input::Edit("CAFÉ approval".into())));
    assert_eq!(keys(&ui, "results"), [1]);
    assert!(ui.input("search", Input::Activate));
    assert_eq!(ui.node("status").unwrap().control.name(), "Needs approval");
    assert!(ui.input("project-only", Input::Activate));
    assert_eq!(keys(&ui, "results"), [0, 1]);
    assert!(ui.input("filter", Input::Activate));
    assert!(ui.input("all", Input::Activate));
    assert!(ui.input("results", Input::Open(3)));
    assert_eq!(ui.node("status").unwrap().control.name(), "Needs an answer");
}

#[test]
fn companion_handles_empty_catalog_and_empty_results() {
    let mut ui = Session::new(Inbox::new(vec![], Default::default()).unwrap(), 390., 844.);
    assert_eq!(ui.node("empty").unwrap().control.name(), "No threads yet.");
    assert!(ui.input("filter", Input::Activate));
    ui.input("active", Input::Activate);
    assert_eq!(
        ui.node("empty").unwrap().control.name(),
        "No active threads."
    );
    assert!(ui.input("search-inbox", Input::Activate));
    ui.input("search", Input::Edit("query".into()));
    assert_eq!(
        ui.node("empty").unwrap().control.name(),
        "No matching threads."
    );
    assert!(!ui.input("search", Input::Activate));
}

fn read(ui: &mut Session<Inbox>) -> peel::Completion<bruhs_peel::companion::Action> {
    let mut pending = ui.take_requests();
    assert_eq!(pending.len(), 1);
    pending.pop().expect("one read").run().expect("active read")
}

fn transcript(ui: &Session<Inbox>) -> peel::TextSnapshot {
    let Control::Document { text, .. } = &ui.node("history").expect("mounted document").control
    else {
        panic!("expected selectable transcript")
    };
    text.clone()
}

#[test]
fn companion_tablet_switches_outside_search_and_rejects_late_history() {
    let mut ui = Session::new(catalog::sample(), 719., 844.);
    assert!(ui.input("search-inbox", Input::Activate));
    assert!(ui.input("search", Input::Edit("CAFÉ approval".into())));
    assert_eq!(keys(&ui, "results"), [1]);
    assert!(ui.input("results", Input::Open(1)));
    let late = read(&mut ui);
    assert!(ui.node("thread-sidebar").is_none());
    ui.resize(720., 844.);
    let sidebar = ui.node("thread-sidebar").expect("wide thread switcher");
    assert_eq!(sidebar.bounds.width, 220.);
    assert_eq!(sidebar.selected, Some(1));
    assert_eq!(keys(&ui, "thread-sidebar"), [0, 1, 2, 3, 4]);
    assert!(ui.input("thread-sidebar", Input::Open(4)));
    assert_eq!(ui.model().opened().unwrap().id, "phone-4");
    let current = read(&mut ui);
    assert!(!ui.complete(late));
    assert!(ui.complete(current));
    assert!(transcript(&ui).text().contains("Prepare release"));
    assert!(ui.node("history").unwrap().bounds.x >= 252.);
    assert_eq!(ui.node("thread-sidebar").unwrap().selected, Some(4));
    ui.resize(390., 844.);
    assert!(ui.node("thread-sidebar").is_none());
    assert!(transcript(&ui).text().contains("Prepare release"));
    assert!(ui.input("back", Input::Activate));
    assert_eq!(keys(&ui, "results"), [1]);
}

#[test]
fn companion_routes_snapshots_by_identity_and_rejects_late_delivery() {
    let mut ui = Session::new(catalog::sample(), 390., 844.);
    assert!(ui.input("results", Input::Open(1)));
    assert!(ui.node("loading").is_some());
    let late = read(&mut ui);
    assert!(ui.input("back", Input::Activate));
    assert!(ui.input("working", Input::Open(4)));
    let current = read(&mut ui);
    assert!(!ui.complete(late));
    assert!(ui.node("history").is_none());
    assert!(ui.complete(current));
    let document = transcript(&ui);
    let text = document.text();
    assert!(text.contains("What changed in Prepare release?"));
    assert!(!text.contains("Review café"));
    assert!(text.contains(
        "Worked for 1m 1s\nSummary\n\nReviewed café 👩🏽‍💻.\n\n1. Check preview\n2. Read 日本語"
    ));
    assert!(text.contains("See [details](https://example.org)"));
    assert!(document
        .runs()
        .iter()
        .any(|run| &text[run.bytes.clone()] == "café 👩🏽‍💻"));
    assert!(ui.input("pin", Input::Activate));
    assert_eq!(transcript(&ui).appended_since(&document), Some(text.len()));
}

#[test]
fn companion_never_displays_another_threads_history() {
    let model =
        catalog::sample().with_reader(|_| Some(catalog::history(catalog::threads().remove(0))));
    let mut ui = Session::new(model, 390., 844.);
    ui.input("results", Input::Open(1));
    let wrong = read(&mut ui);
    assert!(ui.complete(wrong));
    assert!(ui.node("unavailable").is_some());
    assert!(ui.node("history").is_none());
}

#[test]
fn companion_keeps_partial_and_streaming_text_literal_and_notices_unique() {
    let model = catalog::sample().with_reader(|id| {
        let mut snapshot = catalog::history(catalog::threads().into_iter().find(|t| t.id == id)?);
        let mut item = snapshot.messages.remove(1);
        snapshot.messages.clear();
        for (index, source) in ["**stream**", "**fragment**", "Interrupted", ""]
            .into_iter()
            .enumerate()
        {
            item.index = index;
            item.streaming = index == 0;
            item.byte_offset = if index == 1 { 8 } else { 0 };
            item.text = source.into();
            item.full_bytes = source.len() + item.byte_offset;
            item.notice = (index == 2).then(|| source.into());
            snapshot.messages.push(item.clone());
        }
        Some(snapshot)
    });
    let mut ui = Session::new(model, 390., 844.);
    ui.input("results", Input::Open(1));
    let result = read(&mut ui);
    assert!(ui.complete(result));
    let text = transcript(&ui).text();
    assert!(text.contains("streaming\n**stream**"));
    assert!(text.contains("…**fragment**"));
    assert_eq!(text.matches("Interrupted").count(), 1);
    assert!(text.ends_with("No reply received. Check the agent on your computer."));
}

#[test]
fn companion_refresh_appends_only_an_unchanged_streaming_prefix() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let calls = AtomicUsize::new(0);
    let model = catalog::sample().with_reader(move |id| {
        let mut page = catalog::history(catalog::threads().into_iter().find(|t| t.id == id)?);
        let call = calls.fetch_add(1, Ordering::Relaxed);
        let reply = page.messages.last_mut()?;
        reply.streaming = call < 3;
        reply.text = ["**café", "**café 🍊", "**café 🍊**", "**café 🍊**"][call].into();
        reply.full_bytes = reply.text.len();
        if call == 2 {
            page.messages[0].text = "corrected prompt".into();
        }
        if call == 3 {
            page.thread.state = bruhs_models::mobile::MobileThreadState::Running;
        }
        Some(page)
    });
    let mut ui = Session::new(model, 390., 844.);
    ui.input("results", Input::Open(1));
    let mut snapshots = Vec::new();
    for i in 0..4 {
        if i != 0 {
            assert!(ui.input("refresh", Input::Activate));
        }
        assert!(!ui.input("refresh", Input::Activate));
        let result = read(&mut ui);
        assert!(ui.complete(result));
        snapshots.push(transcript(&ui));
    }
    assert!(snapshots[0].text().ends_with("**café"));
    assert_eq!(
        snapshots[1].appended_since(&snapshots[0]),
        Some(snapshots[0].text().len())
    );
    assert!(snapshots[1].text().ends_with("**café 🍊"));
    assert!(snapshots[2].appended_since(&snapshots[1]).is_none());
    assert!(snapshots[2].text().contains("corrected prompt"));
    assert!(snapshots[3].appended_since(&snapshots[2]).is_none());
    assert!(snapshots[3].same_document(&snapshots[2]));
    assert!(snapshots[3].text().ends_with("café 🍊"));
    assert!(!snapshots[3].text().contains("Streaming"));
    ui.input("back", Input::Activate);
    assert!(keys(&ui, "working").contains(&1));
    assert_eq!(ui.node("working").unwrap().selected, Some(1));
}

#[test]
fn companion_prepends_history_without_duplicate_rows_and_preserves_it_on_refresh() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let calls = AtomicUsize::new(0);
    let model = catalog::sample().with_paged_reader(move |id, before| {
        let mut page = catalog::history(catalog::threads().into_iter().find(|t| t.id == id)?);
        let step = calls.fetch_add(1, Ordering::Relaxed);
        match step {
            0 | 4 => {
                assert_eq!(before, None);
                page.messages.remove(0);
                page.next_before = Some(1);
                if step == 4 {
                    page.messages[1].text = "Updated".into();
                }
            }
            1 => {
                assert_eq!(before, Some(1));
                return None;
            }
            2 => {
                assert_eq!(before, Some(1));
                page.next_before = Some(1);
            }
            3 => {
                assert_eq!(before, Some(1));
                page.messages[1].text = "Stale overlapping reply".into();
                page.thread.title = "Stale title".into();
            }
            _ => panic!("unexpected read"),
        }
        Some(page)
    });
    let mut ui = Session::new(model, 390., 844.);
    assert!(ui.input("results", Input::Open(1)));
    let first = read(&mut ui);
    assert!(ui.complete(first));
    let initial = transcript(&ui);
    assert!(!initial.starts_at_top());
    assert!(!initial.text().contains("What changed"));
    for step in 1..=3 {
        assert!(ui.input("earlier", Input::Activate));
        assert!(!ui.input("earlier", Input::Activate));
        assert!(!ui.input("refresh", Input::Activate));
        let result = read(&mut ui);
        assert!(ui.complete(result));
        if step != 3 {
            assert_eq!(transcript(&ui).text(), initial.text());
            assert_eq!(
                ui.node("earlier").unwrap().control.name(),
                "Retry earlier messages"
            );
        }
    }
    let full = transcript(&ui);
    assert!(full.starts_at_top());
    assert!(!full.same_document(&initial));
    assert!(full.text().contains("What changed"));
    assert!(!full.text().contains("Stale"));
    assert_eq!(full.text().matches("Reviewed café").count(), 1);
    assert!(ui.node("earlier").is_none());
    assert_eq!(ui.node("title").unwrap().control.name(), "Review café");
    assert!(ui.input("refresh", Input::Activate));
    let latest = read(&mut ui);
    assert!(ui.complete(latest));
    let latest = transcript(&ui);
    let old = full.text();
    let start = old[..old.find("👩🏽‍💻").unwrap()].encode_utf16().count();
    let selection = start..start + "👩🏽‍💻".encode_utf16().count();
    assert_eq!(
        latest.remap_utf16(&full, selection.clone()),
        Some(selection)
    );
    let refreshed = latest.text();
    assert!(refreshed.contains("What changed") && refreshed.ends_with("Updated"));
    assert!(ui.node("earlier").is_none());
}

#[test]
fn companion_merges_neither_another_threads_messages_nor_out_of_order_pages() {
    use bruhs_models::logic::mobile_reply::{prepend, retain_earlier};
    let other = catalog::history(catalog::threads().remove(0));
    let mut current = catalog::history(catalog::threads().remove(1));
    let mut earlier = current.clone();
    current.messages.drain(..2);
    current.next_before = Some(2);
    let original = current.clone();
    assert!(!prepend(&mut current, other.clone()));
    retain_earlier(&mut current, &other);
    assert_eq!(current, original);
    earlier.messages.swap(0, 1);
    assert!(!prepend(&mut current, earlier));
    assert_eq!(current, original);
}

#[test]
fn companion_restyles_the_open_page_without_another_request() {
    use peel::App;
    let mut ui = Session::new(catalog::sample(), 390., 844.);
    assert!(ui.set_system_dark(false));
    let light = ui.model().theme().unwrap();
    assert!(!light.dark);
    assert!(ui.input("results", Input::Open(1)));
    let result = read(&mut ui);
    assert!(ui.complete(result));
    let first = transcript(&ui);
    assert_eq!(first.runs()[0].style.foreground, light.heading.foreground);
    let revision = ui.revision();
    assert!(!ui.set_system_dark(false));
    assert_eq!(revision, ui.revision());
    assert!(ui.set_system_dark(true));
    let dark = ui.model().theme().unwrap();
    assert!(dark.dark);
    assert_ne!(light.window, dark.window);
    let second = transcript(&ui);
    assert_eq!(first.text(), second.text());
    assert_eq!(second.runs()[0].style.foreground, dark.heading.foreground);
    assert_ne!(
        first.runs()[0].style.foreground,
        second.runs()[0].style.foreground
    );
    assert!(ui.take_requests().is_empty());
}

mod pairing {
    use super::*;
    use bruhs_peel::companion::{
        paired::{Event, Issue, Offer, Paired, Route, Source},
        Action,
    };

    fn model() -> Paired {
        Paired::new(|| Ok(Vec::new())).with_pairing(|source| {
            Ok(Box::new(move || match source {
                Source::Scan => Ok(None),
                Source::Paste => Ok(Some(Offer::new(
                    "https://example.invalid".into(),
                    true,
                    Route::Remote,
                    || Err(Issue::Uncertain),
                ))),
            }))
        })
    }

    #[test]
    fn pairing_keeps_every_primary_action_in_bounds_on_rotation() {
        let mut ui = Session::new(model(), 390., 844.);
        for (w, h) in [
            (320., 480.),
            (375., 559.),
            (390., 692.),
            (496., 260.),
            (852., 346.),
            (834., 1130.),
        ] {
            ui.resize(w, h);
            let instructions = ui
                .node("sharing")
                .or_else(|| ui.node("pairing-guide"))
                .expect("instructions remain available on short screens");
            assert!(instructions.bounds.height >= 44.);
            if let Control::Document { text, .. } = &instructions.control {
                assert!(text.starts_at_top());
                for phrase in [
                    "same Wi-Fi",
                    "Settings → Sharing & access",
                    "Show pairing QR",
                ] {
                    assert!(text.text().contains(phrase));
                }
            }
            let mut bottom = 0.;
            for key in ["scan", "paste", "advanced"] {
                let b = ui.node(key).unwrap().bounds;
                assert_eq!(b.height, 44., "{key} at {w}x{h}");
                assert!(b.y >= bottom && b.y + b.height <= h);
                assert!(b.width <= 456. && b.x >= 16. && b.x + b.width <= w - 16.);
                bottom = b.y + b.height;
            }
        }
        assert!(ui.take_requests().is_empty());
    }

    #[test]
    fn pairing_dismissal_and_stale_sheet_cannot_replace_review() {
        let mut ui = Session::new(model(), 390., 844.);
        ui.input("scan", Input::Activate);
        let dismissed = ui.take_requests().pop().unwrap().run().unwrap();
        assert!(ui.complete(dismissed));
        assert!(ui.node("scan").is_some());
        ui.input("paste", Input::Activate);
        let abandoned = ui.take_requests().pop().unwrap().run().unwrap();
        ui.input("back", Input::Activate);
        ui.input("advanced", Input::Activate);
        ui.input("manual", Input::Activate);
        assert!(!ui.complete(abandoned));
        assert!(ui.node("pair").is_none());
        let current = ui.take_requests().pop().unwrap().run().unwrap();
        assert!(ui.complete(current));
        let Control::Document { text, .. } = &ui.node("pair-origin").unwrap().control else {
            panic!("missing origin")
        };
        for required in [
            "https://example.invalid",
            "relay.bruhs.ai",
            "network addresses and timing",
            "only this computer",
        ] {
            assert!(text.text().contains(required));
        }
        let Control::Button {
            action,
            binding: Some(_),
            ..
        } = &ui.node("pair").unwrap().control
        else {
            panic!("missing offer-bound confirmation");
        };
        let retry = action.clone();
        ui.input("pair", Input::Activate);
        let pending = ui.take_requests().pop().unwrap().run().unwrap();
        for event in [Event::Disconnect, Event::List] {
            ui.dispatch(Action::Connection(event));
        }
        ui.dispatch(retry);
        assert!(ui.node("pairing").is_some());
        assert!(ui.take_requests().is_empty());
        assert!(ui.complete(pending));
        assert!(ui.node("problem").is_some());
        assert!(ui.node("pair").is_none());
    }

    #[test]
    fn pairing_advanced_lists_saved_computers_without_opening_a_sheet() {
        let mut ui = Session::new(model(), 390., 844.);
        ui.input("advanced", Input::Activate);
        assert!(ui.take_requests().is_empty());
        assert!(ui.input("computers", Input::Activate));
        let response = ui.take_requests().pop().unwrap().run().unwrap();
        assert!(ui.complete(response));
        assert!(ui.node("empty").is_some());
        ui.input("disconnect", Input::Activate);
        assert!(ui.node("scan").is_some());
    }
}

#[test]
fn pairing_restore_runs_once_and_cancel_discards_the_pending_host() {
    use bruhs_peel::companion::paired::{Catalog, Computer, Launch, Paired};
    let app = || {
        Paired::new(|| panic!("unexpected list"))
            .with_pairing(|_| panic!("unexpected input"))
            .with_restore(|| {
                Ok(Launch::Resume(
                    Computer::new("Saved".into(), || {
                        Ok(Catalog::new(
                            catalog::threads(),
                            Default::default(),
                            |_, _| unreachable!(),
                        ))
                    })
                    .on_select(|| panic!("resuming must not write the vault")),
                ))
            })
    };
    let mut ui = Session::new(app(), 390., 844.);
    ui.resize(844., 390.);
    ui.set_system_dark(false);
    let mut requests = ui.take_requests();
    assert_eq!(requests.len(), 1);
    let late = requests.pop().unwrap().run().unwrap();
    assert!(ui.input("disconnect", Input::Activate));
    assert!(!ui.complete(late));
    assert!(ui.node("scan").is_some());
    assert!(ui.take_requests().is_empty());
    let mut ui = Session::new(app(), 390., 844.);
    for _ in 0..2 {
        let result = ui.take_requests().pop().unwrap().run().unwrap();
        assert!(ui.complete(result));
    }
    assert!(ui.node("directory").is_some());
    ui.input("disconnect", Input::Activate);
    assert!(ui.node("scan").is_some());
    assert!(ui.take_requests().is_empty());
}

#[test]
fn companion_opens_search_and_project_picker_from_the_header() {
    let mut ui = Session::new(catalog::sample(), 390., 844.);
    assert!(ui.node("search").is_none());
    assert!(ui.input("search-inbox", Input::Activate));
    assert_eq!(ui.take_focus(), Some("search"));
    assert!(ui.node("working").is_none());
    assert!(ui.input("search", Input::Edit("café".into())));
    assert_eq!(keys(&ui, "results"), [1]);
    assert!(ui.input("clear-search", Input::Activate));
    assert_eq!(keys(&ui, "results").len(), 5);
    assert!(ui.input("cancel-search", Input::Activate));
    assert!(ui.input("filter", Input::Activate));
    assert!(ui.node("results").is_none());
    assert!(ui.input("project-list", Input::Open(2)));
    assert_eq!(keys(&ui, "results"), [3]);
    assert_eq!(keys(&ui, "working"), [4]);
    assert_eq!(ui.node("filter").unwrap().control.name(), "Garden");
    assert!(ui.input("settings", Input::Activate));
    assert!(ui.node("directory").is_none());
    assert!(ui.input("threads", Input::Activate));
    assert_eq!(keys(&ui, "results"), [3]);
}

#[test]
fn companion_docks_working_below_results_and_preserves_touch_targets() {
    let ui = Session::new(catalog::sample(), 402., 804.);
    let working = ui.node("working").unwrap().bounds;
    let toggle = ui.node("working-toggle").unwrap().bounds;
    let results = ui.node("results").unwrap().bounds;
    assert!(results.y + results.height <= toggle.y);
    assert!(toggle.y + toggle.height <= working.y);
    let dock = ui.node("threads").unwrap().bounds;
    assert!(working.y + working.height <= dock.y);
    for key in [
        "threads",
        "settings",
        "usage",
        "filter",
        "search-inbox",
        "working-toggle",
    ] {
        let b = ui.node(key).unwrap().bounds;
        assert!(b.height >= 44. && b.width >= 44., "{key}: {b:?}");
    }
}

#[test]
fn companion_project_filter_exposes_disclosure_and_current_selection() {
    let mut ui = Session::new(catalog::sample(), 402., 804.);
    let filter = |ui: &Session<Inbox>| ui.node("filter").unwrap().control.expanded();
    assert_eq!(
        filter(&ui),
        Some(false),
        "project filter has no disclosure state"
    );
    assert!(ui.input("filter", Input::Activate));
    assert_eq!(filter(&ui), Some(true));
    assert_eq!(ui.node("recent").unwrap().control.toggled(), Some(true));
    assert_eq!(ui.node("projects").unwrap().control.toggled(), Some(false));
    assert_eq!(ui.node("all").unwrap().control.toggled(), Some(true));
    assert!(ui.input("projects", Input::Activate));
    assert_eq!(filter(&ui), Some(false));
    assert!(ui.input("filter", Input::Activate));
    assert_eq!(ui.node("projects").unwrap().control.toggled(), Some(true));
    assert_eq!(ui.node("recent").unwrap().control.toggled(), Some(false));
    assert!(ui.input("project-list", Input::Open(2)));
    assert_eq!(filter(&ui), Some(false));
    assert_eq!(
        ui.node("filter").unwrap().control.accessibility_label(),
        Some("Filter projects, Garden")
    );
    assert!(ui.input("filter", Input::Activate));
    assert_eq!(ui.node("all").unwrap().control.toggled(), Some(false));
    assert!(ui.input("search-inbox", Input::Activate));
    assert_eq!(filter(&ui), Some(false));
    assert!(ui.node("project-list").is_none());
}

#[test]
fn companion_project_filter_retains_its_touch_target_for_short_names() {
    let mut thread = catalog::threads().remove(3);
    thread.project = "Q".into();
    let inbox = Inbox::new(vec![thread], Default::default()).unwrap();
    let mut ui = Session::new(inbox, 320., 568.);
    assert!(ui.input("filter", Input::Activate));
    assert!(ui.input("project-list", Input::Open(0)));
    let filter = ui.node("filter").expect("project filter");
    assert_eq!(filter.control.name(), "Q");
    assert!(
        filter.bounds.width >= 44. && filter.bounds.height >= 44.,
        "short project name shrank the filter below 44pt"
    );
}

#[test]
fn companion_project_picker_takes_focus_without_losing_the_search_query() {
    let mut ui = Session::new(catalog::sample(), 390., 844.);
    assert!(ui.input("search-inbox", Input::Activate));
    assert!(ui.input("search", Input::Edit("café".into())));
    assert_eq!(keys(&ui, "results"), [1]);
    assert_eq!(ui.take_focus(), Some("search"));
    assert!(ui.input("filter", Input::Activate));
    assert!(ui.node("project-list").is_some());
    assert_eq!(
        ui.take_focus(),
        Some("filter"),
        "project picker kept the keyboard on search"
    );
    assert!(ui.input("filter", Input::Activate));
    assert_eq!(keys(&ui, "results"), [1]);
    assert!(ui.input("clear-search", Input::Activate));
    assert_eq!(ui.take_focus(), Some("search"));
    assert_eq!(keys(&ui, "results").len(), 5);
}

#[test]
fn companion_working_disclosure_announces_changes_and_restores_rows() {
    let mut ui = Session::new(catalog::sample(), 390., 844.);
    for (expanded, status) in [(false, "Collapsed"), (true, "Expanded")] {
        assert!(ui.input("working-toggle", Input::Activate));
        assert_eq!(ui.node("working").is_some(), expanded);
        assert_eq!(
            ui.take_announcements(),
            [format!("Working, {status}")],
            "working disclosure did not announce its new state"
        );
    }
    assert_eq!(keys(&ui, "working"), [0, 4]);
}
