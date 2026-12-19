use super::*;
use crate::chat::{RuntimeCheck, RuntimeHost};
use crate::dock::settings::roles as role;
use bruhs_models::{agent::AgentProvider, roles::RoleBook};
use peel::Shortcut;

struct Runtimes;

impl RuntimeHost for Runtimes {
    fn disabled(&self) -> io::Result<std::collections::HashSet<AgentProvider>> {
        Ok(Default::default())
    }

    fn set_enabled(&self, _: AgentProvider, _: bool) -> io::Result<()> {
        Ok(())
    }

    fn check(&self) -> Vec<RuntimeCheck> {
        Vec::new()
    }
}

fn drain(ui: &mut Session<Sidebar>) {
    for _ in 0..8 {
        let requests = ui.take_requests();
        if requests.is_empty() {
            return;
        }
        for request in requests {
            if let Some(done) = request.run() {
                ui.complete(done);
            }
        }
    }
}

fn choose(ui: &mut Session<Sidebar>, pick: &str, label: &str) {
    assert!(ui.input(pick, Input::Activate));
    let Control::List { rows, .. } = &ui.node(role::OPTIONS).unwrap().control else {
        panic!("expected the role options")
    };
    let id = rows
        .items()
        .iter()
        .find(|item| &*item.label == label)
        .unwrap_or_else(|| panic!("{label} is offered"))
        .id;
    assert!(ui.input(role::OPTIONS, Input::Open(id)));
}

#[test]
fn role_edits_reach_the_desktop_store_without_dropping_what_peel_does_not_know() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    fs::write(
        &path,
        serde_json::to_vec(&json!({
            "threads": [],
            "roles": {
                "roles": [{"id": "writer", "name": "Writer", "model": "claude/sonnet",
                           "effort": "high", "use_for": "Drafts", "kept": 1}],
                "by_project": {
                    "Site": [{"role": "writer", "effort": "low", "extra": true}],
                    "Old": [{"role": "writer", "instructions": "Old voice."}]
                },
                "shelf": "kept"
            }
        }))
        .unwrap(),
    )
    .unwrap();
    let sent = Sent::default();
    let mut ui = launch_with(dir.path(), &path, None, &sent, |sidebar| {
        sidebar.dock.runtimes.host = Some(Arc::new(Runtimes));
        let live = sidebar.live.as_mut().unwrap();
        assert!(live.roles.book.override_for("Old", "writer").is_some());
        live.roles
            .book
            .update_override("Old", "writer", |change| change.instructions = None);
    })
    .unwrap();
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-providers", Input::Activate));
    choose(&mut ui, role::ROLE, "Writer");
    choose(&mut ui, role::MODEL, "The sender's model");
    assert!(ui.input(role::USE_FOR, Input::Edit(String::new())));
    assert!(ui.input(role::NEW, Input::Activate));
    drain(&mut ui);
    drop(ui);
    let saved = read(&path);
    let roles = &saved["roles"];
    assert_eq!(roles["shelf"], "kept");
    let writer = &roles["roles"][0];
    assert_eq!(writer["id"], "writer");
    assert_eq!(writer["kept"], 1);
    assert_eq!(writer["model"], Value::Null);
    assert_eq!(writer["use_for"], "");
    assert_eq!(writer["effort"], "high");
    assert_eq!(roles["roles"][1]["name"], "New role");
    assert_eq!(roles["by_project"]["Site"][0]["extra"], true);
    assert_eq!(roles["by_project"]["Old"], json!([]));
    let book: RoleBook = serde_json::from_value(roles.clone()).unwrap();
    let book = book.sanitized();
    assert_eq!(book.roles[0].model, None);
    assert!(book.roles[0].use_for.is_empty());
    assert_eq!(book.roles[1].name, "New role");
    assert!(book.override_for("Old", "writer").is_none());
    assert_eq!(
        book.override_for("Site", "writer")
            .unwrap()
            .effort
            .as_deref(),
        Some("low")
    );
}
