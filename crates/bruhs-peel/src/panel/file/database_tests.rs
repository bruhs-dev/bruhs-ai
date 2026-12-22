use super::{
    tests::{folder, job, model, row, run, Host},
    *,
};
use crate::panel::{
    database::{Command, Reply},
    Snapshot,
};
use bruhs_models::{database::*, Uuid};
use peel::{Control, Input, Key, Session};
use std::{
    future::Future,
    pin::Pin,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
};

const DB: &str = "database-read";
const WRITE: &str = "database-save";
const LIST: &str = "database-list";

struct Service {
    current: Mutex<DatabaseConnection>,
    changes: Mutex<Vec<String>>,
    browsed: Mutex<Vec<BrowseDatabase>>,
    queried: Mutex<Vec<DatabaseQuery>>,
    cancelled: Mutex<Vec<Uuid>>,
    mismatch: AtomicBool,
}
impl Service {
    fn new() -> Self {
        let current = DatabaseConnection {
            id: Uuid::new_v4(),
            project_path: folder("project"),
            name: "Orchard".into(),
            target: DatabaseTarget::Sqlite {
                path: folder("orchard.sqlite"),
            },
            revision: 1,
            agent_access: false,
            password_saved: false,
            credential_version: Uuid::new_v4(),
        };
        Self {
            current: Mutex::new(current),
            changes: Mutex::default(),
            browsed: Mutex::default(),
            queried: Mutex::default(),
            cancelled: Mutex::default(),
            mismatch: AtomicBool::new(false),
        }
    }
    fn result(&self, offset: u64) -> Reply {
        let c = self.current.lock().unwrap();
        Reply::Rows(DatabaseResult {
            connection_id: c.id,
            revision: if self.mismatch.load(Ordering::SeqCst) {
                77
            } else {
                c.revision
            },
            elapsed_ms: 7,
            columns: vec![
                DatabaseColumn {
                    name: "name".into(),
                    data_type: "TEXT".into(),
                },
                DatabaseColumn {
                    name: "notes".into(),
                    data_type: "TEXT".into(),
                },
            ],
            rows: if offset == 0 {
                vec![
                    vec![Some("Gala".into()), None],
                    vec![Some("Fuji".into()), Some(String::new())],
                ]
            } else {
                vec![vec![Some("Pink Lady".into()), Some("Fresh".into())]]
            },
            truncated: offset == 0,
            next_offset: (offset == 0).then_some(2),
        })
    }
}

impl Backend for Service {
    fn supports_databases(&self) -> bool {
        true
    }
    fn database(&self, project: &str, request: Command) -> Result<Reply, String> {
        assert_eq!(project, folder("project"));
        Ok(match request {
            Command::List => Reply::Connections(vec![self.current.lock().unwrap().clone()]),
            Command::Tables(connection) => {
                assert_eq!(connection, *self.current.lock().unwrap());
                Reply::Tables(vec![DatabaseTable {
                    schema: "main".into(),
                    name: "apples".into(),
                    kind: "table".into(),
                }])
            }
            Command::Query(q) => {
                self.queried.lock().unwrap().push(q);
                self.result(0)
            }
            Command::Browse(b) => {
                let offset = b.offset;
                self.browsed.lock().unwrap().push(b);
                self.result(offset)
            }
            Command::Describe(b) => {
                assert_eq!(b.table, "apples");
                self.result(0)
            }
            Command::Cancel(id) => {
                self.cancelled.lock().unwrap().push(id);
                Reply::Cancelled
            }
            Command::Grant(g) => {
                let mut c = self.current.lock().unwrap();
                assert_eq!(g.expected_revision, c.revision);
                assert_eq!(g.id, c.id);
                c.agent_access = g.enabled;
                c.revision += 1;
                self.changes
                    .lock()
                    .unwrap()
                    .push(format!("access {}", g.enabled));
                Reply::Saved(c.clone())
            }
            Command::Save(save) => {
                let mut c = self.current.lock().unwrap();
                assert_eq!(save.project_path, project);
                if let Some(rev) = save.expected_revision {
                    assert_eq!(rev, c.revision);
                    assert_eq!(save.id, c.id);
                }
                if matches!(save.target, DatabaseTarget::Postgres { .. }) {
                    assert_eq!(save.password.as_deref(), Some("synthetic-password"));
                } else {
                    assert!(save.password.is_none());
                }
                c.id = save.id;
                c.revision = save.expected_revision.unwrap_or_default() + 1;
                c.name = save.name;
                c.target = save.target;
                self.changes.lock().unwrap().push(c.name.clone());
                Reply::Saved(c.clone())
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
    let Control::Document { text, .. } = &ui.node("database-review-text").unwrap().control else {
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
    press(&mut ui, "databases-mode");
    run(&mut ui, DB);
    (ui, service, trust)
}
fn tables(ui: &mut Session<Sidebar>) {
    open_row(ui);
    run(ui, DB);
    assert!(ui.node("database-sql").is_some());
}
fn browse(ui: &mut Session<Sidebar>) {
    tables(ui);
    open_row(ui);
    press(ui, "database-browse");
    run(ui, DB);
}
fn confirm_change(ui: &mut Session<Sidebar>) {
    press(ui, "database-confirm");
    assert!(!ui.input("database-confirm", Input::Activate));
    run(ui, WRITE);
    run(ui, DB);
}

#[test]
fn table_filters_sort_and_offset_pagination_do_not_leak_selections() {
    let (mut ui, service, _) = window(false);
    tables(&mut ui);
    open_row(&mut ui);
    press(&mut ui, "database-describe");
    run(&mut ui, DB);
    assert!(ui.node("database-next").is_none());
    press(&mut ui, "database-back");
    type_in(&mut ui, "database-column", "name");
    type_in(&mut ui, "database-filter", "a");
    type_in(&mut ui, "database-sort", "notes");
    press(&mut ui, "database-order");
    press(&mut ui, "database-browse");
    run(&mut ui, DB);
    let stale = row(&ui, LIST);
    open_row(&mut ui);
    press(&mut ui, "database-next");
    run(&mut ui, DB);
    assert!(!ui.input(LIST, Input::Open(stale)));
    assert!(!ui.input("database-attach", Input::Activate));
    assert!(!ui.input("database-next", Input::Activate));
    press(&mut ui, "database-prev");
    run(&mut ui, DB);
    let calls = service.browsed.lock().unwrap();
    assert_eq!(
        calls.iter().map(|b| b.offset).collect::<Vec<_>>(),
        vec![0, 2, 0]
    );
    assert!(calls
        .iter()
        .all(|b| browse_criteria_match(b, "name", "a", "notes", true)));
    drop(calls);
}

#[test]
fn attach_is_selected_only_unsent_and_rechecks_project_revision() {
    for stale in [false, true] {
        let (mut ui, service, _) = window(false);
        type_in(&mut ui, "draft", "Existing message");
        browse(&mut ui);
        open_row(&mut ui);
        press(&mut ui, "database-attach");
        let text = review(&ui);
        assert!(text.contains("Gala") && text.contains("null") && !text.contains("Fuji"));
        assert!(ui.dismiss_dialog());
        assert_eq!(
            ui.model().threads[&ui.model().current].draft,
            "Existing message"
        );
        press(&mut ui, "database-attach");
        if stale {
            service.current.lock().unwrap().revision += 1;
        }
        press(&mut ui, "database-confirm");
        run(&mut ui, DB);
        let draft = &ui.model().threads[&ui.model().current].draft;
        if stale {
            assert_eq!(draft, "Existing message");
            assert!(ui.node("database-error").is_some());
        } else {
            assert!(draft.starts_with("Existing message\n\nSelected database results"));
            assert!(draft.contains("Gala") && !draft.contains("Fuji"));
            assert_eq!(ui.take_focus(), Some("draft"));
        }
    }
}

#[test]
fn cancel_pending_sql_delivers_the_matching_id_and_discards_late_rows() {
    let (mut ui, service, _) = window(false);
    tables(&mut ui);
    press(&mut ui, "database-sql");
    type_in(&mut ui, "database-query", "SELECT * FROM apples");
    press(&mut ui, "database-run");
    let late = job(&mut ui, DB).run().unwrap();
    press(&mut ui, "database-cancel");
    run(&mut ui, "database-cancel");
    assert!(ui.node("database-notice").is_some());
    assert!(!ui.complete(late));
    assert_eq!(
        service.queried.lock().unwrap()[0].request_id,
        service.cancelled.lock().unwrap()[0]
    );
    assert!(ui.node("database-attach").is_none());
    service.mismatch.store(true, Ordering::SeqCst);
    press(&mut ui, "database-run");
    run(&mut ui, DB);
    assert!(ui.node("database-error").is_some());
    assert!(ui.node("database-attach").is_none());
}

#[test]
fn credentials_stay_out_of_review_and_grants_require_separate_confirmation() {
    let (mut ui, service, _) = window(false);
    press(&mut ui, "database-connect");
    press(&mut ui, "database-provider");
    for (key, text) in [
        ("database-name", "Weather"),
        ("database-host", "example.invalid"),
        ("database-db", "forecast"),
        ("database-user", "fixture"),
        ("database-port", "invalid"),
    ] {
        type_in(&mut ui, key, text);
    }
    press(&mut ui, "database-review");
    assert!(ui.node("database-form-error").is_some());
    type_in(&mut ui, "database-port", "5432");
    assert!(ui.node("database-password").unwrap().control.is_secure());
    assert!(ui.input(
        "database-password",
        Input::Secret("synthetic-password".into())
    ));
    press(&mut ui, "database-review");
    assert!(!review(&ui).contains("synthetic-password"));
    assert!(review(&ui).contains("Agent access will be off"));
    assert!(service.changes.lock().unwrap().is_empty());
    confirm_change(&mut ui);
    press(&mut ui, "database-grant");
    assert!(review(&ui).contains("read-only"));
    assert!(ui.dismiss_dialog());
    assert_eq!(service.changes.lock().unwrap().len(), 1);
    for _ in 0..2 {
        press(&mut ui, "database-grant");
        confirm_change(&mut ui);
    }
    assert_eq!(
        *service.changes.lock().unwrap(),
        ["Weather", "access true", "access false"]
    );
}

#[test]
fn closing_a_panel_or_revoking_trust_before_a_write_suppresses_the_service_call() {
    for close in [true, false] {
        let (mut ui, service, trust) = window(false);
        tables(&mut ui);
        press(&mut ui, "database-edit");
        type_in(&mut ui, "database-name", "Rename");
        press(&mut ui, "database-review");
        press(&mut ui, "database-confirm");
        let task = job(&mut ui, WRITE);
        if close {
            ui.dispatch(Action::Panel(Event::Close));
        } else {
            trust.deny_project.store(true, Ordering::SeqCst);
        }
        let done = task.run().unwrap();
        ui.complete(done);
        assert!(service.changes.lock().unwrap().is_empty());
    }
}

#[test]
fn read_only_desktop_cannot_save_connections_share_with_agents_or_attach_rows() {
    let (mut ui, service, _) = window(true);
    assert!(!ui.input("database-connect", Input::Activate));
    tables(&mut ui);
    assert!(!ui.input("database-edit", Input::Activate));
    assert!(!ui.input("database-grant", Input::Activate));
    open_row(&mut ui);
    press(&mut ui, "database-browse");
    run(&mut ui, DB);
    open_row(&mut ui);
    assert!(!ui.input("database-attach", Input::Activate));
    assert!(service.changes.lock().unwrap().is_empty());
}

#[test]
fn view_row_distinguishes_null_from_empty_and_select_all_is_page_scoped() {
    let (mut ui, _, _) = window(false);
    browse(&mut ui);
    let first = row(&ui, LIST);
    assert!(ui.input(LIST, Input::Open(first)));
    press(&mut ui, "database-inspect");
    let Control::Document { text, .. } = &ui.node("database-detail").unwrap().control else {
        panic!("row details")
    };
    assert!(text.text().contains("NULL"));
    press(&mut ui, "database-dismiss");
    press(&mut ui, "database-all");
    assert!(!ui.input("database-inspect", Input::Activate));
    press(&mut ui, "database-attach");
    let text = review(&ui);
    assert!(text.contains("Fuji") && text.contains("Gala") && !text.contains("Pink Lady"));
    assert!(ui.dismiss_dialog());
    open_row(&mut ui);
    press(&mut ui, "database-inspect");
    let Control::Document { text, .. } = &ui.node("database-detail").unwrap().control else {
        panic!("row details")
    };
    assert!(text.text().contains("Empty string"));
    assert!(ui.dismiss_dialog());
    press(&mut ui, "database-next");
    run(&mut ui, DB);
    assert!(!ui.input("database-attach", Input::Activate));
}

#[test]
fn reviewed_sqlite_edits_use_the_selected_revision_and_cancel_keeps_the_form() {
    let (mut ui, service, _) = window(false);
    tables(&mut ui);
    press(&mut ui, "database-edit");
    type_in(&mut ui, "database-name", "Weather");
    press(&mut ui, "database-review");
    assert!(review(&ui).contains("orchard.sqlite"));
    assert!(ui.dismiss_dialog());
    assert!(ui.dismiss_dialog());
    assert!(ui.dismiss_dialog());
    press(&mut ui, "database-review");
    assert!(review(&ui).contains("Weather"));
    confirm_change(&mut ui);
    assert_eq!(service.current.lock().unwrap().revision, 2);
    assert_eq!(*service.changes.lock().unwrap(), ["Weather"]);
}
