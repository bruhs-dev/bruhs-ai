use super::*;

pub(super) fn choose(ui: &mut Session<Sidebar>, index: usize) {
    press(ui, "crew-lead");
    if cfg!(target_os = "macos") {
        assert_eq!(ui.take_focus(), Some("crew-leads"));
        let Control::List { rows, .. } = &ui.node("crew-leads").unwrap().control else {
            panic!("expected lead choices")
        };
        let id = rows.items()[index].id;
        assert!(ui.input("crew-leads", Input::Open(id)));
        assert_eq!(ui.take_focus(), Some("crew-lead"));
    }
}

#[cfg(target_os = "macos")]
#[test]
fn escape_and_stale_lead_choices_do_not_change_the_room() {
    let (mut ui, host) = open(data(), false);
    select(&mut ui, 2);
    press(&mut ui, "crew-edit");
    let before = ui.node("crew-lead").unwrap().control.name().to_owned();
    press(&mut ui, "crew-lead");
    let Control::List { rows, .. } = &ui.node("crew-leads").unwrap().control else {
        panic!("expected lead choices")
    };
    let old = rows.items()[0].id;
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("crew-lead"));
    assert_eq!(ui.node("crew-lead").unwrap().control.name(), before);
    press(&mut ui, "crew-lead");
    ui.dispatch(edit(Edit::ChooseLead(old)));
    assert!(ui.node("crew-leads").is_some());
    assert!(ui.dismiss_dialog());
    assert!(ui.dismiss_dialog());
    assert!(ui.node("crew-discard").is_none());
    assert!(ui.node("crew-name").is_none());
    assert!(host.writes.lock().unwrap().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn choosing_a_room_lead_keeps_room_context_and_the_unsaved_name() {
    let (mut ui, host) = open(data(), false);
    ui.resize(1280., 820.);
    select(&mut ui, 2);
    press(&mut ui, "crew-edit");
    assert!(ui.input("crew-name", Input::Edit("Unsaved name".into())));
    press(&mut ui, "crew-lead");
    assert_eq!(ui.take_focus(), Some("crew-leads"));
    let name = ui
        .node("crew-name")
        .expect("Lead choices hid the room name");
    assert!(matches!(&name.control, Control::Field {value, ..} if value == "Unsaved name"));
    let members = ui.node("crew-members").unwrap().bounds;
    let toggle = ui.node("crew-lead").unwrap().bounds;
    let list = ui.node("crew-leads").unwrap().bounds;
    assert!(members.height >= 60. && members.y + members.height <= toggle.y);
    assert!(list.y >= toggle.y + toggle.height && list.height >= 84.);
    assert!(list.y + list.height <= ui.node("crew-review").unwrap().bounds.y);
    ui.resize(380., 350.);
    assert!(ui.node("crew-leads").unwrap().bounds.height >= 84.);
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("crew-lead"));
    assert!(
        matches!(&ui.node("crew-name").unwrap().control, Control::Field {value, ..} if value == "Unsaved name")
    );
    assert!(host.writes.lock().unwrap().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn room_settings_grows_with_lead_choices_and_keeps_a_single_action_row() {
    let (mut ui, host) = open(data(), false);
    ui.resize(1280., 820.);
    select(&mut ui, 2);
    press(&mut ui, "crew-edit");
    assert_eq!(ui.take_focus(), Some("crew-name"));
    let closed = ui.dialog_bounds().unwrap();
    let members = ui.node("crew-members").unwrap().bounds;
    assert!(
        (60.0..=76.).contains(&members.height),
        "Room members reserve empty rows before the lead picker"
    );
    assert_eq!(closed.width, 576.);
    assert!((350.0..=370.).contains(&closed.height));
    press(&mut ui, "crew-lead");
    let expanded = ui.dialog_bounds().unwrap();
    let choices = ui.node("crew-leads").unwrap().bounds;
    assert_eq!(
        members.height,
        ui.node("crew-members").unwrap().bounds.height
    );
    assert!((100.0..=116.).contains(&(expanded.height - closed.height)));
    let review = ui.node("crew-review").unwrap().bounds;
    assert_eq!(ui.node("crew-delete-room").unwrap().bounds.y, review.y);
    assert_eq!(ui.node("crew-cancel").unwrap().bounds.y, review.y);
    assert!(choices.y + choices.height <= review.y);
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.dialog_bounds(), Some(closed));
    assert!(host.writes.lock().unwrap().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn compact_room_lead_picker_preserves_context_and_keyboard_return() {
    let (mut ui, host) = open(data(), false);
    ui.resize(390., 480.);
    select(&mut ui, 2);
    press(&mut ui, "crew-edit");
    write(&mut ui, "crew-name", "Unsaved");
    press(&mut ui, "crew-lead");
    assert_eq!(ui.take_focus(), Some("crew-leads"));
    let name = ui
        .node("crew-name")
        .expect("Compact picker hid the room name");
    assert!(matches!(&name.control, Control::Field {value, ..} if value == "Unsaved"));
    let bounds = ui.dialog_bounds().unwrap();
    assert!(bounds.height <= 456.);
    for key in ["crew-members", "crew-lead", "crew-leads", "crew-review"] {
        let item = ui.node(key).unwrap().bounds;
        assert!(item.height >= 26. && item.y + item.height <= bounds.y + bounds.height);
    }
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("crew-lead"));
    assert!(ui.dismiss_dialog());
    assert!(ui.node("crew-discard").is_some());
    assert!(host.writes.lock().unwrap().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn return_in_room_name_opens_review_without_saving_or_losing_the_lead() {
    let (mut ui, host) = open(data(), false);
    select(&mut ui, 2);
    press(&mut ui, "crew-edit");
    write(&mut ui, "crew-name", "Harvest");
    assert!(
        ui.input("crew-name", Input::Activate),
        "Return in the room name does not open Review"
    );
    let summary = doc(&ui, "crew-review-text");
    assert!(summary.starts_with("Harvest") && summary.ends_with("Lead\nAda"));
    assert_eq!(ui.take_focus(), Some("crew-cancel"));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("crew-name"));
    assert!(
        matches!(&ui.node("crew-name").unwrap().control, Control::Field {value, ..} if value == "Harvest")
    );
    assert!(host.writes.lock().unwrap().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn room_settings_keeps_all_members_reachable_with_validation_at_a_small_size() {
    let mut state = data();
    for i in 2..18 {
        let mut agent = state.agents[0].clone();
        agent.id = format!("agent-{i}");
        agent.name = format!("Team member {i:02}");
        state.bruhs.push(bruh(&agent.id, &agent.name));
        state.agents.push(agent);
    }
    let (mut ui, host) = open(state, false);
    ui.resize(320., 400.);
    press(&mut ui, "crew-new-room");
    press(&mut ui, "crew-review");
    assert!(ui.node("crew-dialog-error").is_some());
    let members = ui.node("crew-members").unwrap();
    assert!((32.0..=120.).contains(&members.bounds.height));
    let Control::List { rows, .. } = &members.control else {
        panic!("Expected membership checklist")
    };
    assert_eq!(rows.items().len(), 18);
    let review = ui.node("crew-review").unwrap().bounds;
    assert!(review.height >= 26. && review.y + review.height <= 400.);
    assert!(ui.input("crew-members", Input::Check(17, true)));
    write(&mut ui, "crew-name", "A new room");
    choose(&mut ui, 1);
    assert!(ui
        .node("crew-lead")
        .unwrap()
        .control
        .name()
        .contains("Team member 17"));
    assert!(host.writes.lock().unwrap().is_empty());
}
