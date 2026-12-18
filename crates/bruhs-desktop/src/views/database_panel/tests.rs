use super::{
    value, DatabaseAttachment, DatabaseColumn, DatabasePanel, DatabaseResult, ServerClient, Uuid,
};
use crate::theme;
use bruhs_models::database::{BrowseDatabase, DatabaseConnection, DatabaseTable, DatabaseTarget};
use gpui::{px, size, AppContext, Modifiers, TestAppContext};
use std::rc::Rc;
#[gpui::test]
fn database_native_controls_keep_data_private_until_selected(cx: &mut TestAppContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
        cx.set_global(crate::app_state::DesktopState::new().unwrap());
    });
    let holder = Rc::new(std::cell::RefCell::new(None));
    let capture = Rc::clone(&holder);
    let (_, cx) = cx.add_window_view(|window, cx| {
        let client = ServerClient::new("http://127.0.0.1:0", "http://127.0.0.1:0").unwrap();
        let panel = cx
            .new(|cx| DatabasePanel::with_client("/synthetic/project".into(), client, window, cx));
        *capture.borrow_mut() = Some(panel.clone());
        bruhs_ui::Root::new(panel, window, cx)
    });
    cx.simulate_resize(size(px(640.0), px(1100.0)));
    let panel = holder.borrow().clone().unwrap();
    let attached = Rc::new(std::cell::RefCell::new(Vec::<DatabaseAttachment>::new()));
    let capture = Rc::clone(&attached);
    let subscription = cx.update(|_, cx| {
        cx.subscribe(&panel, move |_, event: &DatabaseAttachment, _| {
            capture.borrow_mut().push(event.clone())
        })
    });
    panel.update_in(cx, |panel, window, cx| {
        panel.generation = panel.generation.wrapping_add(1);
        panel.busy = false;
        panel.error = None;
        panel.edit(None, window, cx);
        assert!(!panel.editor.as_ref().unwrap().postgres);
        let editor = panel.editor.as_ref().unwrap();
        editor.name.set_value("Fixture", window, cx);
        editor.path.set_value("/synthetic/db.sqlite3", window, cx);
        let old_name = value(&editor.name, cx);
        panel.notice = Some("A view refresh".into());
        assert_eq!(value(&panel.editor.as_ref().unwrap().name, cx), old_name);
        panel.editor = None;
        panel.result = Some(DatabaseResult {
            connection_id: Uuid::new_v4(),
            revision: 1,
            columns: vec![DatabaseColumn {
                name: "name".into(),
                data_type: "text".into(),
            }],
            rows: vec![vec![Some("Ada".into())], vec![Some("Lin".into())]],
            truncated: false,
            elapsed_ms: 1,
            next_offset: None,
        });
        cx.notify();
    });
    cx.run_until_parked();
    assert!(attached.borrow().is_empty());
    assert!(
        cx.debug_bounds("database-result-table").is_some(),
        "results container should mount as an accessible table"
    );
    assert!(
        cx.debug_bounds("database-col-header-0").is_some(),
        "column header should mount with table semantics"
    );
    assert!(
        cx.debug_bounds("database-cell-0-0").is_some(),
        "data cell should mount with row/column semantics"
    );
    let select = cx
        .debug_bounds("database-Select row 1")
        .expect("row selection control");
    cx.simulate_click(select.center(), Modifiers::default());
    cx.run_until_parked();
    let attach = cx
        .debug_bounds("database-Add selected to draft")
        .expect("explicit attachment control");
    cx.simulate_click(attach.center(), Modifiers::default());
    cx.run_until_parked();
    assert_eq!(attached.borrow().len(), 1);
    assert!(attached.borrow()[0].text.contains("Ada"));
    assert!(!attached.borrow()[0].text.contains("Lin"));
    assert_eq!(attached.borrow()[0].project_path, "/synthetic/project");
    panel.update_in(cx, |panel, _, cx| {
        assert_eq!(panel.selected.len(), 1);
        assert!(panel.notice.as_deref().unwrap().contains("current draft"));
        cx.notify();
    });
    // Exercise real native controls with a partial page whose cursor is below ROW_LIMIT.
    cx.simulate_resize(size(px(640.0), px(1600.0)));
    let id = Uuid::new_v4();
    let partial = DatabaseResult {
        connection_id: id,
        revision: 1,
        columns: vec![DatabaseColumn {
            name: "name".into(),
            data_type: "text".into(),
        }],
        rows: (1..=15)
            .map(|row| vec![Some(format!("Page row {row}"))])
            .collect(),
        truncated: true,
        elapsed_ms: 1,
        next_offset: Some(15),
    };
    panel.update_in(cx, |panel, _, cx| {
        panel.generation = panel.generation.wrapping_add(1);
        panel.busy = false;
        panel.error = None;
        panel.notice = None;
        panel.current = Some(DatabaseConnection {
            id,
            project_path: panel.project_path.clone(),
            name: "Fixture".into(),
            target: DatabaseTarget::Sqlite {
                path: "/synthetic/data.sqlite3".into(),
            },
            revision: 1,
            agent_access: false,
            password_saved: false,
            credential_version: Uuid::new_v4(),
        });
        panel.table = Some(DatabaseTable {
            schema: "main".into(),
            name: "customers".into(),
            kind: "table".into(),
        });
        panel.result = Some(partial.clone());
        panel.result_is_table = true;
        panel.last_browse = Some(BrowseDatabase {
            request_id: Uuid::new_v4(),
            id,
            revision: 1,
            schema: "main".into(),
            table: "customers".into(),
            offset: 0,
            sort_column: None,
            descending: false,
            filter_column: None,
            filter: String::new(),
        });
        cx.notify();
    });
    cx.run_until_parked();
    let next = cx
        .debug_bounds("database-Next rows")
        .expect("next table page");
    cx.simulate_click(next.center(), Modifiers::default());
    cx.run_until_parked();
    panel.update_in(cx, |panel, _, cx| {
        assert_eq!(panel.offset, 15);
        assert_eq!(panel.last_browse.as_ref().unwrap().offset, 15);
        assert_eq!(panel.previous_offsets, vec![0]);
        panel.generation = panel.generation.wrapping_add(1);
        panel.busy = false;
        panel.error = None;
        panel.result = Some(partial.clone());
        cx.notify();
    });
    cx.run_until_parked();
    let previous = cx
        .debug_bounds("database-Previous rows")
        .expect("previous table page");
    cx.simulate_click(previous.center(), Modifiers::default());
    cx.run_until_parked();
    panel.update_in(cx, |panel, window, cx| {
        assert_eq!(panel.offset, 0);
        assert!(panel.previous_offsets.is_empty());
        panel.generation = panel.generation.wrapping_add(1);
        panel.busy = false;
        panel.error = None;
        panel.result = Some(partial.clone());
        panel.sort.set_value("name", window, cx);
        cx.notify();
    });
    cx.run_until_parked();
    let next = cx.debug_bounds("database-Next rows").unwrap();
    cx.simulate_click(next.center(), Modifiers::default());
    cx.run_until_parked();
    panel.update_in(cx, |panel, _, _| {
        assert_eq!(panel.offset, 0);
        assert_eq!(panel.last_browse.as_ref().unwrap().sort_column, None);
    });
    let browse = cx
        .debug_bounds("database-Browse rows")
        .expect("restart with changed criteria");
    cx.simulate_click(browse.center(), Modifiers::default());
    cx.run_until_parked();
    panel.update_in(cx, |panel, _, _| {
        assert_eq!(panel.offset, 0);
        assert_eq!(
            panel.last_browse.as_ref().unwrap().sort_column.as_deref(),
            Some("name")
        );
    });
    drop(subscription);
}
