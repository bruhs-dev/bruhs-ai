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
