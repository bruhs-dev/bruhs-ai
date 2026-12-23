use super::{
    creation::{capture, replace, row_name, type_field},
    mac::{control, draft, enter, find_control, press, schedule_driver, send_key, test_window},
};
use bruhs_models::{api_client::*, workspace_trust::WorkspaceTrustStatus, Uuid};
use bruhs_peel::{
    chat::{desktop_with_files, DesktopServices, FileStore},
    panel::{
        api::{Command, Reply},
        Backend, Page, Read, Snapshot,
    },
};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{
    NSAccessibility, NSEventModifierFlags as Mod, NSTableView, NSTextField, NSTextView,
};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const DRAFT: &str = "Orchard report";
#[derive(Clone)]
struct Fake(PathBuf);
impl bruhs_peel::chat::WorkspaceTrustHost for Fake {
    fn inspect(&self, path: &Path) -> WorkspaceTrustStatus {
        WorkspaceTrustStatus {
            path: path.to_str().expect("fixture path").into(),
            trusted: path.file_name().is_some_and(|name| name == "Orchard"),
            ..Default::default()
        }
    }
    fn trust(&self, _: &Path) -> Result<WorkspaceTrustStatus, String> {
        unreachable!()
    }
    fn trusted(&self) -> Result<Vec<String>, String> {
        unreachable!()
    }
    fn revoke(&self, _: &str) -> Result<Vec<String>, String> {
        unreachable!()
    }
}

impl Backend for Fake {
    fn supports_api(&self) -> bool {
        true
    }
    fn supports_databases(&self) -> bool {
        true
    }
    fn api(&self, project: &str, request: Command) -> Result<Reply, String> {
        let saved = ApiRequest {
            name: "Harvest".into(),
            url: "{{base_url}}/fruit".into(),
            method: "POST".into(),
            ..Default::default()
        };
        let mut collection = ApiCollection::default();
        collection.requests.push(saved.clone());
        collection
            .environment
            .values
            .insert("base_url".into(), "https://orchard.invalid".into());
        let proposals = vec![ApiProposal {
            id: Uuid::from_u128(8),
            project_path: project.into(),
            thread_id: "Field notes".into(),
            request: saved,
            environment: collection.environment.clone(),
            destination: "https://orchard.invalid/fruit".into(),
            state: ApiProposalState::Pending,
        }];
        assert_eq!(
            self.0.canonicalize().expect("fixture directory"),
            Path::new(project)
                .canonicalize()
                .expect("project directory")
        );
        let store = self.0.join("fixture-api.json");
        Ok(match request {
            Command::Load if store.exists() => Reply::Loaded(
                serde_json::from_slice(&fs::read(&store).expect("read collection"))
                    .expect("load snapshot"),
                proposals,
            ),
            Command::Save(change) => {
                assert_eq!(change.project_path, project);
                assert_eq!(change.expected_revision, None);
                assert_eq!(change.collection.requests.len(), 1);
                assert_eq!(change.collection.requests[0].body, BODY);
                let snapshot = ApiCollectionSnapshot {
                    collection: change.collection,
                    revision: Some("fixture revision".into()),
                };
                fs::write(
                    &store,
                    serde_json::to_vec(&snapshot).expect("encode collection"),
                )
                .expect("save fixture");
                Reply::Saved(snapshot)
            }
            Command::Load => Reply::Loaded(
                ApiCollectionSnapshot {
                    collection,
                    revision: None,
                },
                proposals,
            ),
            Command::Proposals => Reply::Proposals(proposals),
            Command::Execute(e) => {
                assert_eq!(e.request.body, BODY);
                let body = r#"{"fruit":{"variety":"Gala","crates":22}}"#;
                Reply::Sent(ApiResponse {
                    request_id: e.request_id,
                    status: 200,
                    elapsed_ms: 14,
                    size_bytes: body.len(),
                    redacted: false,
                    headers: vec![ApiHeader {
                        name: "Content-Type".into(),
                        value: "application/json".into(),
                    }],
                    body: body.into(),
                })
            }
            _ => panic!("unexpected API command"),
        })
    }
    fn read(&self, _: &str, request: Read) -> Result<Page, String> {
        assert!(matches!(request, Read::Folder(_)));
        Ok(Page::Folder(vec![]))
    }
    fn tasks(
        &self,
        _: Option<u64>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Snapshot>>> {
        unreachable!()
    }
    fn stop(&self, _: &str) -> Result<(), String> {
        unreachable!()
    }
    fn dismiss(&self, _: &str) -> Result<(), String> {
        unreachable!()
    }
}

#[derive(Debug, Clone, Copy)]
enum Step {
    Chat,
    Request,
    Response,
    Headers,
    Draft,
    Saved,
    Reloaded,
    Approvals,
}
const BODY: &str = r#"{"orchard":"North field"}"#;
fn advance(step: Step, directory: &Path) -> Option<Step> {
    let window = test_window();
    let window = &*window;
    let ready = match step {
        Step::Chat => "draft",
        Step::Request => "api-send",
        Step::Response => "api-json",
        Step::Headers => "api-response",
        Step::Draft | Step::Saved => "api-notice",
        Step::Reloaded => "api-send",
        Step::Approvals => "api-list",
    };
    if find_control(window, ready).is_none() || find_control(window, "api-loading").is_some() {
        return Some(step);
    }
    let list = || {
        control(window, "api-list")
            .downcast::<NSTableView>()
            .expect("API results")
    };
    let text = |key| {
        control(window, key)
            .downcast::<NSTextView>()
            .expect("API text")
    };
    let esc = || send_key(window, "\u{1b}", 53, Mod::empty());
    match step {
        Step::Chat => {
            let chat = draft(window);
            assert!(window.makeFirstResponder(Some(&chat)));
            replace(&chat, DRAFT);
            press(window, "panel-toggle");
            press(window, "panel-files");
            press(window, "api-mode");
            Some(Step::Request)
        }
        Step::Request => {
            type_field(window, "api-url", "Request URL", "{{base_url}}/fruit");
            press(window, "api-body");
            let editor = text("api-content");
            assert_eq!(
                NSAccessibility::accessibilityLabel(&*editor)
                    .expect("body label")
                    .to_string(),
                "Request body"
            );
            assert!(window.makeFirstResponder(Some(&editor)));
            replace(&editor, BODY);
            send_key(window, "\u{f709}", 97, Mod::Function);
            assert!(control(window, "filter")
                .downcast::<NSTextField>()
                .expect("sidebar search")
                .currentEditor()
                .is_some());
            send_key(window, "\u{f709}", 97, Mod::Function | Mod::Shift);
            assert!(window.firstResponder().as_deref() == Some(&*editor));
            capture(window, directory, "request");
            press(window, "api-send");
            let preview = text("api-review-text").string().to_string();
            assert!(
                preview.contains("POST https://orchard.invalid/fruit") && preview.contains(BODY),
                "{preview}"
            );
            capture(window, directory, "send");
            esc();
            assert_eq!(text("api-content").string().to_string(), BODY);
            let parts = ["api-headers", "api-body", "api-values", "api-secrets"];
            super::limits::semantics::check_selected(window, &parts, "api-body");
            let pages = ["api-request", "api-collection", "api-approvals"];
            super::limits::semantics::check_selected(window, &pages, "api-request");
            press(window, "api-send");
            press(window, "api-confirm");
            Some(Step::Response)
        }
        Step::Response => {
            let table = list();
            assert_eq!(table.numberOfRows(), 2);
            assert!(window.firstResponder().as_deref() == Some(&*table));
            capture(window, directory, "response");
            assert!(row_name(&table, 1).contains("fruit"));
            assert!(row_name(&table, 1).ends_with("Collapsed"));
            let attach = control(window, "api-attach");
            let tree = table.enclosingScrollView().expect("response area");
            assert!((tree.frame().size.width - attach.frame().size.width).abs() < 2.);

            assert!(window.makeFirstResponder(Some(&table)));
            send_key(window, "\u{f701}", 125, Mod::empty());
            enter(window);
            assert!((0..list().numberOfRows()).any(|i| row_name(&list(), i).contains("Gala")));
            assert!(row_name(&list(), 1).ends_with("Expanded"));
            assert_eq!(list().selectedRow(), 1);
            capture(window, directory, "json");
            let tab = control(window, "api-json");
            assert!(window.makeFirstResponder(Some(&tab)));
            send_key(window, "\u{f703}", 124, Mod::Function);
            assert!(
                window.firstResponder().as_deref() == Some(&*control(window, "api-response-body"))
            );
            assert!(text("api-response").string().to_string().contains("Gala"));
            capture(window, directory, "body");
            send_key(window, "\u{f703}", 124, Mod::Function);
            assert!(
                window.firstResponder().as_deref()
                    == Some(&*control(window, "api-response-headers"))
            );
            press(window, "api-request");
            press(window, "api-send");
            press(window, "api-confirm");
            Some(Step::Headers)
        }
        Step::Headers => {
            assert!(text("api-response")
                .string()
                .to_string()
                .contains("application/json"));
            capture(window, directory, "headers");
            press(window, "api-attach");
            assert!(text("api-review-text")
                .string()
                .to_string()
                .contains("Gala"));
            capture(window, directory, "attach");
            esc();
            assert_eq!(draft(window).string().to_string(), DRAFT);
            press(window, "api-attach");
            press(window, "api-confirm");
            Some(Step::Draft)
        }
        Step::Draft => {
            let message = draft(window).string().to_string();
            assert!(
                message.starts_with(DRAFT) && message.contains("Gala"),
                "{message}"
            );
            capture(window, directory, "draft");
            press(window, "api-request");
            press(window, "api-save");
            assert!(text("api-review-text")
                .string()
                .to_string()
                .contains("Harvest"));
            capture(window, directory, "save");
            press(window, "api-confirm");
            Some(Step::Saved)
        }
        Step::Saved => {
            press(window, "api-new");
            press(window, "api-body");
            assert_eq!(text("api-content").string().to_string(), "");
            press(window, "api-refresh");
            Some(Step::Reloaded)
        }
        Step::Reloaded => {
            press(window, "api-new");
            press(window, "api-collection");
            let table = list();
            assert_eq!(table.numberOfRows(), 1);
            assert!(row_name(&table, 0).contains("Harvest"));
            assert!(window.makeFirstResponder(Some(&table)));
            capture(window, directory, "saved");
            enter(window);
            press(window, "api-body");
            assert_eq!(text("api-content").string().to_string(), BODY);
            assert!(draft(window).string().to_string().contains("Gala"));
            capture(window, directory, "reopened");
            press(window, "api-approvals");
            Some(Step::Approvals)
        }
        Step::Approvals => {
            let table = list();
            assert!(row_name(&table, 0).contains("Harvest"));
            assert!(window.makeFirstResponder(Some(&table)));
            enter(window);
            assert!(text("api-review-text")
                .string()
                .to_string()
                .contains("Field notes"));
            capture(window, directory, "proposal");
            esc();
            assert!(find_control(window, "api-confirm").is_none());
            None
        }
    }
}
fn drive(root: bruhs_os::temp::TempDir, directory: PathBuf, step: Step, deadline: Instant) {
    let result = std::panic::catch_unwind(|| {
        assert!(Instant::now() < deadline, "API check stalled at {step:?}");
        advance(step, &directory)
    });
    if let Ok(Some(next)) = result {
        let delay = DispatchTime::try_from(Duration::from_millis(80)).expect("driver delay");
        DispatchQueue::main()
            .after(delay, move || drive(root, directory, next, deadline))
            .expect("schedule check");
        return;
    }
    drop(root);
    if result.is_ok() {
        println!("AppKit API client passed");
    }
    std::process::exit(i32::from(result.is_err()));
}

pub(super) fn run(directory: PathBuf) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let project = root.path().join("Orchard");
    fs::create_dir(&project)?;
    fs::create_dir_all(&directory)?;
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_desktop_workspace(root.path().join("desktop.json"))
        .with_panel(Fake(project.clone()))
        .with_workspace_trust(Fake(project.clone()));
    let model = desktop_with_files(
        None,
        Some(&project),
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        services,
        |_| unreachable!(),
    )?;
    peel::assume_key_window(true);
    schedule_driver(false, move || {
        drive(
            root,
            directory,
            Step::Chat,
            Instant::now() + Duration::from_secs(12),
        )
    });
    peel::run("Peel checks", 1280, 820, model)
}
