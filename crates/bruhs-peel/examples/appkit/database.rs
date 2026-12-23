use super::{
    creation::{capture, replace, row_name, type_field},
    mac::{control, draft, enter, find_control, press, schedule_driver, send_key, test_window},
};
use bruhs_models::{database::*, workspace_trust::WorkspaceTrustStatus, Uuid};
use bruhs_peel::{
    chat::{desktop_with_files, DesktopServices, FileStore},
    panel::{
        database::{Command, Reply},
        Backend, Page, Read, Snapshot,
    },
};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{NSAccessibility, NSEventModifierFlags as Mod, NSTableView, NSTextView};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const DRAFT: &str = "Orchard report";
#[derive(Clone)]
struct Fake(PathBuf);

const QUERY: &str = "SELECT variety, crates FROM apples WHERE crates IS NOT NULL";

fn sqlite() -> std::process::Command {
    let mut program = std::process::Command::new("/usr/bin/sqlite3");
    program.args(["-batch", "-init", "/dev/null", "-bail"]);
    program
}

#[derive(serde::Deserialize)]
struct Harvest {
    variety: String,
    crates: Option<u32>,
}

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
    fn supports_databases(&self) -> bool {
        true
    }
    fn database(&self, project: &str, request: Command) -> Result<Reply, String> {
        assert_eq!(
            self.0
                .parent()
                .expect("fixture project")
                .canonicalize()
                .expect("fixture directory"),
            Path::new(project).canonicalize().expect("query directory")
        );
        let c = DatabaseConnection {
            id: Uuid::from_u128(7),
            revision: 1,
            name: "Orchard".into(),
            project_path: project.into(),
            agent_access: false,
            password_saved: false,
            credential_version: Uuid::nil(),
            target: DatabaseTarget::Sqlite {
                path: self.0.to_str().expect("SQLite path").into(),
            },
        };
        Ok(match request {
            Command::List => Reply::Connections(vec![c]),
            Command::Tables(found) => {
                assert_eq!(found, c);
                Reply::Tables(vec![DatabaseTable {
                    schema: "main".into(),
                    name: "apples".into(),
                    kind: "table".into(),
                }])
            }
            Command::Browse(_) | Command::Query(_) => {
                let statement = match request {
                    Command::Query(q) => {
                        assert_eq!((q.id, q.revision), (c.id, c.revision));
                        assert_eq!(q.sql, QUERY);
                        QUERY
                    }
                    Command::Browse(q) => {
                        assert_eq!(q.table, "apples");
                        "SELECT variety, crates FROM apples ORDER BY rowid"
                    }
                    _ => unreachable!(),
                };
                let output = sqlite()
                    .args(["-readonly", "-json"])
                    .arg(&self.0)
                    .arg(statement)
                    .output()
                    .expect("run SQLite query");
                assert!(output.status.success(), "{output:?}");
                let harvest: Vec<Harvest> =
                    serde_json::from_slice(&output.stdout).expect("harvest rows");
                Reply::Rows(DatabaseResult {
                    connection_id: c.id,
                    revision: 1,
                    elapsed_ms: 4,
                    truncated: false,
                    next_offset: None,
                    columns: vec![
                        DatabaseColumn {
                            name: "variety".into(),
                            data_type: "TEXT".into(),
                        },
                        DatabaseColumn {
                            name: "crates".into(),
                            data_type: "INT".into(),
                        },
                    ],
                    rows: harvest
                        .into_iter()
                        .map(|r| vec![Some(r.variety), r.crates.map(|count| count.to_string())])
                        .collect(),
                })
            }
            _ => panic!("unexpected database operation"),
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
    Connections,
    Tables,
    Queried,
    Result,
    Draft,
}

fn advance(step: Step, directory: &Path) -> Option<Step> {
    let window = test_window();
    let window = &*window;
    let ready = match step {
        Step::Chat => "draft",
        Step::Connections => "database-connect",
        Step::Tables => "database-sql",
        Step::Queried | Step::Result => "database-attach",
        Step::Draft => "database-notice",
    };
    if find_control(window, ready).is_none() || find_control(window, "database-loading").is_some() {
        return Some(step);
    }
    let list = || {
        control(window, "database-list")
            .downcast::<NSTableView>()
            .expect("database list")
    };
    let open = || {
        let table = list();
        assert!(window.makeFirstResponder(Some(&table)));
        enter(window);
    };
    let esc = || send_key(window, "\u{1b}", 53, Mod::empty());
    match step {
        Step::Chat => {
            let chat = draft(window);
            assert!(window.makeFirstResponder(Some(&chat)));
            replace(&chat, DRAFT);
            press(window, "panel-toggle");
            press(window, "panel-files");
            press(window, "databases-mode");
            Some(Step::Connections)
        }
        Step::Connections => {
            assert!(row_name(&list(), 0).contains("Orchard"));
            capture(window, directory, "connections");
            press(window, "database-connect");
            type_field(window, "database-name", "Connection name", "Field station");
            press(window, "database-provider");
            capture(window, directory, "connect");
            esc();
            press(window, "database-confirm");
            open();
            Some(Step::Tables)
        }
        Step::Tables => {
            assert!(row_name(&list(), 0).contains("apples"));
            press(window, "database-edit");
            type_field(window, "database-name", "Connection name", "Weather");
            press(window, "database-review");
            assert!(control(window, "database-review-text")
                .downcast::<NSTextView>()
                .expect("review text")
                .string()
                .to_string()
                .contains("Weather"));
            capture(window, directory, "edit-review");
            esc();
            esc();
            press(window, "database-confirm");
            assert!(find_control(window, "database-name").is_none());
            press(window, "database-grant");
            capture(window, directory, "grant");
            esc();
            press(window, "database-sql");
            let editor = control(window, "database-query")
                .downcast::<NSTextView>()
                .expect("query");
            assert_eq!(
                NSAccessibility::accessibilityLabel(&*editor)
                    .expect("query label")
                    .to_string(),
                "Read-only SQL"
            );
            assert!(window.makeFirstResponder(Some(&editor)));
            replace(&editor, QUERY);
            capture(window, directory, "query");
            press(window, "database-run");
            Some(Step::Queried)
        }
        Step::Queried => {
            assert_eq!(list().numberOfRows(), 1);
            assert!(row_name(&list(), 0).contains("Gala"));
            capture(window, directory, "query-result");
            press(window, "database-back");
            assert_eq!(
                control(window, "database-query")
                    .downcast::<NSTextView>()
                    .expect("SQL editor")
                    .string()
                    .to_string(),
                QUERY
            );
            press(window, "database-back");
            open();
            capture(window, directory, "table");
            press(window, "database-browse");
            Some(Step::Result)
        }
        Step::Result => {
            assert!(row_name(&list(), 0).contains("Gala"));
            assert!(row_name(&list(), 1).contains("NULL"));
            open();
            capture(window, directory, "rows");
            press(window, "database-inspect");
            capture(window, directory, "detail");
            esc();
            press(window, "database-all");
            press(window, "database-all");
            open();
            press(window, "database-attach");
            capture(window, directory, "attach");
            let review = control(window, "database-review-text")
                .downcast::<NSTextView>()
                .expect("selected records")
                .string()
                .to_string();
            assert!(review.contains("Gala") && !review.contains("Fuji"));
            esc();
            assert_eq!(draft(window).string().to_string(), DRAFT);
            press(window, "database-attach");
            press(window, "database-confirm");
            Some(Step::Draft)
        }
        Step::Draft => {
            let text = draft(window).string().to_string();
            assert!(
                text.starts_with(DRAFT) && text.contains("Gala") && !text.contains("Fuji"),
                "{text}"
            );
            capture(window, directory, "draft");
            None
        }
    }
}
fn drive(root: bruhs_os::temp::TempDir, directory: PathBuf, step: Step, deadline: Instant) {
    let result = std::panic::catch_unwind(|| {
        assert!(
            Instant::now() < deadline,
            "Database check stalled at {step:?}"
        );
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
        println!("AppKit Databases passed");
    }
    std::process::exit(i32::from(result.is_err()));
}

pub(super) fn run(directory: PathBuf) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let project = root.path().join("Orchard");
    fs::create_dir(&project)?;
    let client = Fake(project.join("harvest.sqlite"));
    let setup = sqlite().arg(&client.0).arg("CREATE TABLE apples(variety TEXT, crates INT); INSERT INTO apples VALUES ('Gala',22),('Fuji',NULL);").output()?;
    assert!(setup.status.success(), "{setup:?}");
    fs::create_dir_all(&directory)?;
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_desktop_workspace(root.path().join("desktop.json"))
        .with_panel(client.clone())
        .with_workspace_trust(client);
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
