use super::{
    tests::{folder, job, model, row, run, Host},
    *,
};
use crate::panel::{
    api::{Command, Reply},
    Snapshot,
};
use bruhs_models::{api_client::*, Uuid};
use peel::{Control, Input, Key, Session};
use std::{
    future::Future,
    pin::Pin,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
};

const API: &str = "api-read";
const WRITE: &str = "api-save";
const LIST: &str = "api-list";

struct Service {
    snapshot: Mutex<ApiCollectionSnapshot>,
    offers: Mutex<Vec<ApiProposal>>,
    sent: Mutex<Vec<ApiExecution>>,
    decisions: Mutex<Vec<bool>>,
    cancelled: Mutex<Vec<Uuid>>,
    credential: Mutex<Option<String>>,
    mismatch: AtomicBool,
}
fn response(id: Uuid) -> ApiResponse {
    let body = r#"{"fruit":{"variety":"Gala"}}"#;
    ApiResponse {
        request_id: id,
        status: 200,
        elapsed_ms: 7,
        size_bytes: body.len(),
        redacted: true,
        headers: vec![ApiHeader {
            name: "Content-Type".into(),
            value: "application/json".into(),
        }],
        body: body.into(),
    }
}
impl Service {
    fn new() -> Self {
        let request = ApiRequest {
            name: "Harvest".into(),
            url: "{{base_url}}/rows".into(),
            ..Default::default()
        };
        let mut collection = ApiCollection::default();
        collection.requests.push(request.clone());
        collection
            .environment
            .values
            .insert("base_url".into(), "https://orchard.invalid".into());
        let offer = ApiProposal {
            id: Uuid::new_v4(),
            project_path: folder("project"),
            thread_id: "Field notes".into(),
            request,
            environment: collection.environment.clone(),
            destination: "https://orchard.invalid/rows".into(),
            state: ApiProposalState::Pending,
        };
        Self {
            snapshot: Mutex::new(ApiCollectionSnapshot {
                collection,
                revision: Some("old revision".into()),
            }),
            offers: Mutex::new(vec![offer]),
            sent: Mutex::default(),
            decisions: Mutex::default(),
            cancelled: Mutex::default(),
            credential: Mutex::default(),
            mismatch: AtomicBool::new(false),
        }
    }
}
impl Backend for Service {
    fn supports_api(&self) -> bool {
        true
    }
    fn api(&self, project: &str, request: Command) -> Result<Reply, String> {
        assert_eq!(project, folder("project"));
        Ok(match request {
            Command::Load => Reply::Loaded(
                self.snapshot.lock().unwrap().clone(),
                self.offers.lock().unwrap().clone(),
            ),
            Command::Proposals => Reply::Proposals(self.offers.lock().unwrap().clone()),
            Command::Save(s) => {
                let mut current = self.snapshot.lock().unwrap();
                assert_eq!(s.project_path, project);
                if s.expected_revision != current.revision {
                    return Err("Collection changed".into());
                }
                current.collection = s.collection;
                current.revision = Some("saved".into());
                Reply::Saved(current.clone())
            }
            Command::Credential { name, value } => {
                assert_eq!(value.expose(), "synthetic-value");
                *self.credential.lock().unwrap() = Some(name);
                Reply::CredentialSaved
            }
            Command::Execute(e) => {
                assert_eq!(e.project_path, project);
                let id = if self.mismatch.load(Ordering::SeqCst) {
                    Uuid::new_v4()
                } else {
                    e.request_id
                };
                self.sent.lock().unwrap().push(e);
                Reply::Sent(response(id))
            }
            Command::Decide(d) => {
                let mut offers = self.offers.lock().unwrap();
                let p = &mut offers[0];
                assert_eq!(p.id, d.id);
                assert_eq!(p.project_path, d.project_path);
                assert_eq!(p.state, ApiProposalState::Pending);
                self.decisions.lock().unwrap().push(d.approve);
                p.state = if d.approve {
                    ApiProposalState::Finished {
                        response: response(p.id),
                    }
                } else {
                    ApiProposalState::Declined
                };
                let result = p.clone();
                drop(offers);
                Reply::Decided(Box::new(result))
            }
            Command::Cancel(id) => {
                self.cancelled.lock().unwrap().push(id);
                Reply::Cancelled
            }
        })
    }
    fn read(&self, _: &str, request: Read) -> Result<Page, String> {
        assert!(matches!(request, Read::Folder(_)));
        Ok(Page::Folder(Vec::new()))
    }
    fn tasks(&self, _: Option<u64>) -> Pin<Box<dyn Future<Output = Snapshot>>> {
        unreachable!()
    }
    fn stop(&self, _: &str) -> Result<(), String> {
        unreachable!()
    }
    fn dismiss(&self, _: &str) -> Result<(), String> {
        unreachable!()
    }
}

fn press(ui: &mut Session<Sidebar>, key: Key) {
    assert!(ui.input(key, Input::Activate), "{key}")
}
fn type_in(ui: &mut Session<Sidebar>, key: Key, text: &str) {
    assert!(ui.input(key, Input::Edit(text.to_string())), "{key}")
}
fn open_row(ui: &mut Session<Sidebar>) {
    let id = row(ui, LIST);
    assert!(ui.input(LIST, Input::Open(id)));
}
fn review(ui: &Session<Sidebar>) -> String {
    let Control::Document { text, .. } = &ui.node("api-review-text").unwrap().control else {
        panic!("expected review")
    };
    text.text()
}
fn window(readonly: bool) -> (Session<Sidebar>, Arc<Service>, Arc<Host>) {
    let trust = Arc::new(Host::default());
    let service = Arc::new(Service::new());
    let mut app = model(&trust);
    app.panel.service = Some(service.clone());
    if readonly {
        app.dock.library.source = Some(folder("empty").into());
    }
    let mut ui = Session::new(app, 1280., 740.);
    run(&mut ui, "worktree-repo-defaults");
    ui.dispatch(Action::Panel(Event::Open(Tool::Files)));
    run(&mut ui, READ);
    press(&mut ui, "api-mode");
    run(&mut ui, API);
    (ui, service, trust)
}

#[test]
fn review_expands_variables_and_only_appends_a_confirmed_response_to_the_draft() {
    let (mut ui, service, _) = window(false);
    type_in(&mut ui, "draft", "Field report");
    press(&mut ui, "api-secrets");
    type_in(&mut ui, "api-content", "session=orchard");
    press(&mut ui, "api-headers");
    type_in(&mut ui, "api-content", "Authorization: Bearer {{session}}");
    press(&mut ui, "api-send");
    let text = review(&ui);
    assert!(
        text.contains("GET https://orchard.invalid/rows")
            && text.contains("Bearer [keychain: orchard]"),
        "{text}"
    );
    assert!(ui.dismiss_dialog());
    assert!(service.sent.lock().unwrap().is_empty());
    press(&mut ui, "api-send");
    press(&mut ui, "api-confirm");
    run(&mut ui, API);
    assert_eq!(service.sent.lock().unwrap().len(), 1);
    press(&mut ui, "api-response-headers");
    let Control::Document { text, .. } = &ui.node("api-response").unwrap().control else {
        panic!()
    };
    assert!(text.text().contains("application/json"));
    press(&mut ui, "api-json");
    open_row(&mut ui);
    open_row(&mut ui);
    press(&mut ui, "api-attach");
    let preview = review(&ui);
    assert!(preview.contains("Gala") && preview.contains("untrusted data"));
    assert!(ui.dismiss_dialog());
    assert_eq!(
        ui.model().threads[&ui.model().current].draft,
        "Field report"
    );
    press(&mut ui, "api-attach");
    press(&mut ui, "api-confirm");
    run(&mut ui, API);
    assert_eq!(
        ui.model().threads[&ui.model().current].draft,
        format!("Field report\n\n{preview}")
    );
}
#[test]
fn proposals_require_a_separate_explicit_decision_and_reject_changed_contents() {
    for choice in [None, Some(false), Some(true)] {
        let (mut ui, service, _) = window(false);
        press(&mut ui, "api-approvals");
        run(&mut ui, API);
        open_row(&mut ui);
        assert!(review(&ui).contains("Field notes"));
        assert!(ui.dismiss_dialog());
        assert!(service.decisions.lock().unwrap().is_empty());
        open_row(&mut ui);
        press(
            &mut ui,
            if choice == Some(false) {
                "api-decline"
            } else {
                "api-confirm"
            },
        );
        if choice.is_none() {
            service.offers.lock().unwrap()[0].request.body = "New content".into()
        }
        run(&mut ui, API);
        assert_eq!(
            *service.decisions.lock().unwrap(),
            choice.into_iter().collect::<Vec<_>>()
        );
        assert_eq!(ui.node("api-error").is_some(), choice.is_none());
        assert_eq!(
            ui.node("api-response-status").is_some(),
            choice == Some(true)
        );
        assert!(service.sent.lock().unwrap().is_empty());
    }
}
#[test]
fn cancellation_discards_late_replies_and_preserves_the_remote_delivery_warning() {
    let (mut ui, service, _) = window(false);
    press(&mut ui, "api-send");
    press(&mut ui, "api-confirm");
    let late = job(&mut ui, API).run().unwrap();
    press(&mut ui, "api-cancel");
    run(&mut ui, "api-cancel");
    assert!(!ui.complete(late));
    assert_eq!(
        service.sent.lock().unwrap()[0].request_id,
        service.cancelled.lock().unwrap()[0]
    );
    assert!(ui.node("api-notice").is_some());
    assert!(ui.node("api-response-status").is_none());
}
#[test]
fn send_requires_the_original_trust_and_current_response_id() {
    for revoke in [true, false] {
        let (mut ui, service, trust) = window(false);
        press(&mut ui, "api-send");
        press(&mut ui, "api-confirm");
        trust.deny_project.store(revoke, Ordering::SeqCst);
        service.mismatch.store(!revoke, Ordering::SeqCst);
        run(&mut ui, API);
        assert!(ui.node("api-error").is_some());
        assert!(ui.node("api-response-status").is_none());
        assert_eq!(service.sent.lock().unwrap().is_empty(), revoke);
    }
}
#[test]
fn credential_review_shows_only_the_name_and_close_prevents_queued_saves() {
    for close in [false, true] {
        let (mut ui, service, _) = window(false);
        press(&mut ui, "api-secrets");
        press(&mut ui, "api-credential");
        type_in(&mut ui, "api-credential-name", "orchard");
        assert!(ui.input("api-secret", Input::Secret("synthetic-value".into())));
        press(&mut ui, "api-credential-review");
        let text = review(&ui);
        assert!(text.contains("orchard") && !text.contains("synthetic-value"));
        press(&mut ui, "api-confirm");
        let work = job(&mut ui, WRITE);
        if close {
            ui.dispatch(Action::Panel(Event::Close));
        }
        ui.complete(work.run().unwrap());
        assert_eq!(service.credential.lock().unwrap().is_none(), close);
    }
}
#[test]
fn save_rechecks_collection_revision_and_discard_restores_the_saved_environment() {
    for stale in [false, true] {
        let (mut ui, service, _) = window(false);
        press(&mut ui, "api-values");
        type_in(&mut ui, "api-content", "base_url=https://other.invalid");
        press(&mut ui, "api-save");
        assert!(review(&ui).contains("https://other.invalid"));
        press(&mut ui, "api-confirm");
        if stale {
            service.snapshot.lock().unwrap().revision = Some("changed".into());
        }
        run(&mut ui, WRITE);
        assert_eq!(ui.node("api-error").is_some(), stale);
        press(&mut ui, "api-collection");
        open_row(&mut ui);
        if stale {
            assert!(ui.node("api-discard-message").is_some());
            press(&mut ui, "api-confirm");
        }
        press(&mut ui, "api-send");
        assert_eq!(review(&ui).contains("https://orchard.invalid/rows"), stale);
    }
}
#[test]
fn invalid_destinations_and_unsafe_headers_never_reach_send_or_save() {
    let (mut ui, service, _) = window(false);
    for url in [
        "file:///tmp",
        "https://user@orchard.invalid",
        "https://orchard.invalid#fragment",
        "{{unknown}}/",
    ] {
        type_in(&mut ui, "api-url", url);
        for key in ["api-save", "api-send"] {
            press(&mut ui, key);
            assert!(ui.node("api-error").is_some(), "{url}");
        }
    }
    type_in(&mut ui, "api-url", "https://orchard.invalid");
    type_in(&mut ui, "api-content", "Authorization: Bearer literal");
    for key in ["api-save", "api-send"] {
        press(&mut ui, key);
        assert!(ui.node("api-error").is_some());
    }
    assert!(service.sent.lock().unwrap().is_empty());
}
#[test]
fn read_only_session_can_inspect_saved_requests_but_not_send_or_approve() {
    let (mut ui, service, _) = window(true);
    assert!(ui.node("api-read-only-request").is_some());
    assert!(ui.node("api-send").is_none());
    press(&mut ui, "api-approvals");
    run(&mut ui, API);
    open_row(&mut ui);
    assert!(!ui.input("api-confirm", Input::Activate));
    assert!(!ui.input("api-decline", Input::Activate));
    assert!(service.decisions.lock().unwrap().is_empty());
}

#[test]
fn attachment_rechecks_workspace_trust_before_modifying_the_unsent_message() {
    let (mut ui, _, trust) = window(false);
    type_in(&mut ui, "draft", "Field report");
    press(&mut ui, "api-send");
    press(&mut ui, "api-confirm");
    run(&mut ui, API);
    press(&mut ui, "api-attach");
    press(&mut ui, "api-confirm");
    trust.deny_project.store(true, Ordering::SeqCst);
    run(&mut ui, API);
    assert!(ui.node("api-error").is_some());
    assert_eq!(
        ui.model().threads[&ui.model().current].draft,
        "Field report"
    );
}

#[test]
fn leaving_api_before_the_worker_runs_cancels_the_send_and_reopening_keeps_the_draft() {
    let (mut ui, service, _) = window(false);
    press(&mut ui, "api-body");
    type_in(&mut ui, "api-content", "Local changes");
    press(&mut ui, "api-send");
    press(&mut ui, "api-confirm");
    let pending = job(&mut ui, API);
    press(&mut ui, "files-mode");
    if let Some(done) = pending.run() {
        assert!(!ui.complete(done));
    }
    assert!(service.sent.lock().unwrap().is_empty());
    run(&mut ui, READ);
    press(&mut ui, "api-mode");
    run(&mut ui, API);
    press(&mut ui, "api-send");
    assert!(review(&ui).contains("Local changes"));
}

#[cfg(target_os = "macos")]
#[test]
fn apple_api_response_starts_in_the_tree_and_remembers_the_selected_tab() {
    let (mut ui, service, _) = window(false);
    for tab in [
        None,
        Some("api-response-headers"),
        Some("api-response-body"),
    ] {
        if let Some(tab) = tab {
            press(&mut ui, tab);
            press(&mut ui, "api-request");
        }
        press(&mut ui, "api-send");
        press(&mut ui, "api-confirm");
        run(&mut ui, API);
        if let Some(tab) = tab {
            let Control::Document { text, .. } = &ui.node("api-response").expect("view").control
            else {
                panic!("expected selectable response");
            };
            if tab == "api-response-headers" {
                assert!(
                    text.text().contains("application/json"),
                    "A new response changed the selected tab"
                );
            } else {
                assert!(text.text().contains("Gala"));
            }
        } else {
            assert!(
                ui.node(LIST).is_some(),
                "Expected the JSON tree on first response"
            );
            assert!(ui.node("api-response-redacted").is_some());
            open_row(&mut ui);
            for (from, to) in [
                ("api-json", "api-response-body"),
                ("api-response-body", "api-response-headers"),
                ("api-response-headers", "api-json"),
            ] {
                assert!(ui.input(from, Input::Right));
                assert_eq!(ui.take_focus(), Some(to));
            }
        }
    }
    assert_eq!(service.sent.lock().unwrap().len(), 3);
}

#[cfg(target_os = "macos")]
#[test]
fn apple_api_tree_exposes_expansion_and_keeps_attach_aligned_with_the_response() {
    let (mut ui, service, _) = window(false);
    press(&mut ui, "api-send");
    press(&mut ui, "api-confirm");
    run(&mut ui, API);
    for expanded in [false, true, false] {
        let list = ui.node(LIST).expect("JSON tree");
        let Control::List { rows, .. } = &list.control else {
            panic!("Expected the API tree")
        };
        let fruit = &rows.items()[1];
        let name = fruit.display_text(", ");
        let state = if expanded { "Expanded" } else { "Collapsed" };
        assert!(
            name.contains("fruit") && name.ends_with(state),
            "JSON property is missing its expansion state: {name}"
        );
        assert_eq!(rows.items().len(), if expanded { 3 } else { 2 });
        if expanded {
            assert_eq!(rows.items()[2].trailing, None);
        }
        let attach = ui.node("api-attach").unwrap().bounds;
        assert_eq!(list.bounds.x, attach.x);
        assert_eq!(list.bounds.width, attach.width);
        assert!(ui.input(LIST, Input::Open(fruit.id)));
    }
    assert_eq!(service.sent.lock().unwrap().len(), 1);
}

#[test]
fn api_tabs_report_the_selected_page_and_keep_moving_focus_to_it() {
    let (mut ui, _, _) = window(false);
    let on = |ui: &Session<Sidebar>, keys: &[Key]| {
        keys.iter()
            .copied()
            .filter(|key| ui.node(key).unwrap().control.toggled() == Some(true))
            .collect::<Vec<_>>()
    };
    let pages = [
        "api-request",
        "api-collection",
        "api-approvals",
        "api-result",
    ];
    for (key, focus) in [("api-collection", LIST), ("api-request", "api-url")] {
        press(&mut ui, key);
        assert_eq!(ui.take_focus(), Some(focus));
        assert_eq!(on(&ui, &pages), [key], "selected API page");
    }
    let parts = ["api-headers", "api-body", "api-values", "api-secrets"];
    for key in parts {
        press(&mut ui, key);
        assert_eq!(ui.take_focus(), Some("api-content"));
        assert_eq!(on(&ui, &parts), [key], "selected request part");
    }
}
