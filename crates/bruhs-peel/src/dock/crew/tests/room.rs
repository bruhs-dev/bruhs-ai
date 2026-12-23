use super::*;

pub(super) const PRIMARY: Key = if cfg!(target_os = "macos") {
    "crew-save-room"
} else {
    "crew-review"
};

pub(super) fn submit(ui: &mut Session<Sidebar>, lead: &str) {
    if cfg!(target_os = "macos") {
        assert!(ui.node("crew-lead").unwrap().control.name().contains(lead));
        let label = if ui.model().dock.crew.form.as_ref().unwrap().new {
            CREATE_ROOM
        } else {
            SAVE_ROOM
        };
        assert_eq!(ui.node(PRIMARY).unwrap().control.name(), label);
        press(ui, PRIMARY);
        assert!(!ui.input(PRIMARY, Input::Activate));
        finish(ui);
        finish(ui);
    } else {
        press(ui, PRIMARY);
        assert!(doc(ui, "crew-review-text").contains(&format!("Lead\n{lead}")));
        confirm(ui);
    }
}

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
    assert!(list.y + list.height <= ui.node(PRIMARY).unwrap().bounds.y);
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
    let review = ui.node(PRIMARY).unwrap().bounds;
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
    for key in ["crew-members", "crew-lead", "crew-leads", PRIMARY] {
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
fn return_in_room_name_validates_without_losing_the_lead_or_sending() {
    let (mut ui, host) = open(data(), false);
    select(&mut ui, 2);
    press(&mut ui, "crew-edit");
    write(&mut ui, "crew-name", " ");
    assert!(ui.input("crew-name", Input::Activate));
    assert!(ui.node("crew-dialog-error").is_some());
    assert!(ui.node("crew-lead").unwrap().control.name().contains("Ada"));
    assert!(ui.take_requests().is_empty());
    assert!(host.writes.lock().unwrap().is_empty());
    assert!(ui.dismiss_dialog());
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("crew-name"));
    assert!(
        matches!(&ui.node("crew-name").unwrap().control, Control::Field {value, ..} if value == " ")
    );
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
    press(&mut ui, PRIMARY);
    assert!(ui.node("crew-dialog-error").is_some());
    let members = ui.node("crew-members").unwrap();
    assert!((32.0..=120.).contains(&members.bounds.height));
    let Control::List { rows, .. } = &members.control else {
        panic!("Expected membership checklist")
    };
    assert_eq!(rows.items().len(), 18);
    let review = ui.node(PRIMARY).unwrap().bounds;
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

#[cfg(target_os = "macos")]
#[test]
fn room_recovery_keeps_the_failed_edit_and_checks_the_original_before_retry() {
    for conflicted in [false, true] {
        let (mut ui, host) = open(data(), false);
        select(&mut ui, 2);
        write(&mut ui, WRITE, "Keep my draft");
        press(&mut ui, "crew-edit");
        write(&mut ui, "crew-name", "Harvest 🍏");
        choose(&mut ui, 2);
        ui.take_announcements();
        host.fail.store(true, Ordering::SeqCst);
        press(&mut ui, PRIMARY);
        let failed_rev = ui.model().dock.crew.rev;
        assert!(!ui.input("crew-confirm", Input::Activate));
        finish(&mut ui);
        assert!(
            ui.node("crew-dialog-error").is_some(),
            "failed room save closed the editor"
        );
        assert_eq!(ui.take_focus(), Some("crew-name"));
        assert_eq!(
            ui.take_announcements(),
            ["Couldn’t confirm this action. Refresh first."]
        );
        assert!(
            matches!(&ui.node("crew-name").unwrap().control, Control::Field {value,..} if value=="Harvest 🍏")
        );
        assert!(ui.node("crew-lead").unwrap().control.name().contains("Sol"));
        assert_eq!(ui.model().dock.crew.draft(), "Keep my draft");
        assert!(ui.take_requests().is_empty());
        host.fail.store(false, Ordering::SeqCst);
        if conflicted {
            host.state.lock().unwrap().rooms[0].room.name = "Elsewhere".into();
        }
        write(&mut ui, "crew-name", "Harvest retry");
        press(&mut ui, PRIMARY);
        ui.dispatch(edit(Edit::Saved(failed_rev, Err("Late failure".into()))));
        assert!(ui.model().dock.crew.saving);
        finish(&mut ui);
        if conflicted {
            assert_eq!(host.writes.lock().unwrap().len(), 1);
            assert!(ui.node("crew-dialog-error").is_some());
            assert!(ui.dismiss_dialog());
            press(&mut ui, "crew-discard");
            assert!(ui.model().dock.crew.refresh_needed);
            assert!(ui.node("crew-error").is_some());
            assert_eq!(ui.take_focus(), Some("crew-refresh"));
        } else {
            assert_eq!(host.writes.lock().unwrap().len(), 2);
            assert!(ui.node("crew-name").is_none());
            finish(&mut ui);
            let page = &ui.model().dock.crew;
            assert_eq!(page.room().unwrap().name, "Harvest retry");
            assert_eq!(page.room().unwrap().lead.as_deref(), Some("sol"));
            assert!(page.writable());
        }
        assert_eq!(ui.model().dock.crew.draft(), "Keep my draft");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn room_recovery_never_repeats_a_creation_that_reached_the_service() {
    let (mut ui, host) = open(data(), false);
    press(&mut ui, "crew-new-room");
    write(&mut ui, "crew-name", "Harvest");
    for i in [0, 1] {
        assert!(ui.input("crew-members", Input::Open(i)));
    }
    choose(&mut ui, 1);
    host.fail.store(true, Ordering::SeqCst);
    press(&mut ui, PRIMARY);
    finish(&mut ui);
    assert!(
        ui.node("crew-name").is_some(),
        "unconfirmed create dropped the room draft"
    );
    let ReactiveCommand::CreateRoom { room } = host.writes.lock().unwrap()[0].clone() else {
        panic!()
    };
    host.state.lock().unwrap().rooms.push(RoomState {
        room,
        last_seq: 0,
        working: Vec::new(),
    });
    host.fail.store(false, Ordering::SeqCst);
    press(&mut ui, PRIMARY);
    finish(&mut ui);
    assert!(ui.node("crew-dialog-error").is_some());
    assert_eq!(host.writes.lock().unwrap().len(), 1);
    assert!(ui.take_requests().is_empty());
}

#[test]
fn room_recovery_requires_the_requested_room_in_the_reply() {
    struct Unchanged(ReactiveSnapshot);
    impl AutomationHost for Unchanged {
        fn snapshot(&self) -> Result<ReactiveSnapshot, String> {
            Ok(self.0.clone())
        }
        fn change(&self, _: ReactiveCommand) -> Result<ReactiveSnapshot, String> {
            self.snapshot()
        }
        fn runs(&self, _: &str) -> Result<Vec<ReactiveRun>, String> {
            unreachable!()
        }
        fn models(&self, _: &str) -> Result<WriterCatalog, String> {
            unreachable!()
        }
        fn trusted(&self, _: &str) -> bool {
            unreachable!()
        }
    }
    let host = Unchanged(data());
    let original = service::load(&host).unwrap();
    let mut room = original.rooms[0].room.clone();
    room.name = "Harvest".into();
    let update = ReactiveCommand::UpdateRoom { room: room.clone() };
    room.id = "harvest".into();
    for command in [update, ReactiveCommand::CreateRoom { room }] {
        assert!(
            matches!(service::commit(&host,&original,command), Err(reason) if reason.contains("verify this change")),
            "an unchanged snapshot passed as a saved room"
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn room_submit_uses_return_in_the_name_or_members_and_sends_only_once() {
    for key in ["crew-name", "crew-members"] {
        let (mut ui, host) = open(data(), false);
        select(&mut ui, 2);
        press(&mut ui, "crew-edit");
        write(&mut ui, "crew-name", "Conference");
        if key == "crew-members" {
            assert!(ui.input(key, Input::Select(1)));
            assert!(ui.input(key, Input::ToggleCheck));
            assert!(host.writes.lock().unwrap().is_empty());
            assert!(ui.take_requests().is_empty());
        }
        assert!(ui.input(key, Input::Activate));
        assert!(
            ui.model().dock.crew.saving,
            "Return did not submit room settings"
        );
        ui.input(key, Input::Activate);
        assert!(!ui.input("crew-confirm", Input::Activate));
        finish(&mut ui);
        finish(&mut ui);
        assert_eq!(host.writes.lock().unwrap().len(), 1);
        let room = ui.model().dock.crew.room().unwrap();
        assert_eq!(room.name, "Conference");
        assert_eq!(
            room.members.len(),
            if key == "crew-members" { 1 } else { 2 }
        );
        assert_eq!(room.lead.as_deref(), Some("ada"));
        assert!(ui.node("crew-name").is_none());
    }
}

#[cfg(target_os = "macos")]
#[test]
fn room_submit_closes_unchanged_settings_without_a_request() {
    let (mut ui, host) = open(data(), false);
    select(&mut ui, 2);
    press(&mut ui, "crew-edit");
    write(&mut ui, "crew-name", " Orchard ");
    assert!(ui.input("crew-name", Input::Activate));
    assert!(
        ui.node("crew-name").is_none(),
        "unchanged room settings stayed open"
    );
    assert!(ui.take_requests().is_empty());
    assert!(host.writes.lock().unwrap().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn room_member_portraits_follow_the_bruh_without_replacing_checkboxes() {
    struct Member(Rows, usize);
    impl peel::App for Member {
        type Action = ();
        fn view(&self) -> View<()> {
            self.0
                .cell(self.1, appearance::theme())
                .expect("Room checklist has no member portrait cell")
        }
        fn update(&mut self, (): (), _: &mut Context<()>) {}
    }
    let mut snapshot = data();
    snapshot.bruhs[1].status = BruhStatus::Paused;
    let (mut ui, host) = open(snapshot, false);
    select(&mut ui, 2);
    press(&mut ui, "crew-edit");
    ui.resize(320., 400.);
    assert!(ui.input("crew-members", Input::Check(1, false)));
    let Control::List { rows, .. } = &ui.node("crew-members").unwrap().control else {
        panic!("Expected room checklist")
    };
    for (index, member) in ui.model().dock.crew.snapshot.bruhs.iter().enumerate() {
        let entry = &rows.items()[index];
        assert_eq!(entry.checked, Some(index == 0));
        let cell = Session::new(Member(rows.clone(), index), 202., 32.);
        let icon = cell.node("crew-room-mark").unwrap();
        let name = cell.node("crew-room-member").unwrap();
        assert_eq!(name.control.name(), member.name);
        assert!(name.bounds.width >= 160. && name.bounds.x >= icon.bounds.x + icon.bounds.width);
        let face = rail::portrait(
            face_view(&member.look, member.status, 0, true),
            RAIL_FACE_PX,
        );
        assert!(
            matches!(&icon.control,Control::Label {style: Some(style),..} if style.row_mark.as_ref()==Some(&face))
        );
    }
    let step = rows.cell_height().unwrap() + 2;
    assert!(
        ui.node("crew-members").unwrap().bounds.height >= f64::from(2 * step),
        "Two room members should fit without scrolling"
    );
    assert!(host.writes.lock().unwrap().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn room_lead_check_tracks_the_value_instead_of_the_keyboard_cursor() {
    struct Choice(Rows, usize);
    impl peel::App for Choice {
        type Action = ();
        fn view(&self) -> View<()> {
            self.0
                .cell(self.1, appearance::theme())
                .expect("Room lead choice has no checked indicator cell")
        }
        fn update(&mut self, (): (), _: &mut Context<()>) {}
    }
    let (mut ui, host) = open(data(), false);
    select(&mut ui, 2);
    press(&mut ui, "crew-edit");
    write(&mut ui, "crew-name", "Keep my edits");
    for (width, height, selected) in [(1280., 820., 1), (390., 480., 2), (380., 350., 0)] {
        ui.resize(width, height);
        press(&mut ui, "crew-lead");
        assert_eq!(ui.take_focus(), Some("crew-leads"));
        if selected == 2 {
            assert!(ui.input("crew-leads", Input::Up));
            assert!(ui.input("crew-leads", Input::Up));
        } else {
            assert!(ui.input("crew-leads", Input::Down));
        }
        let Control::List { rows, .. } = &ui.node("crew-leads").unwrap().control else {
            panic!("Expected lead choices")
        };
        for (index, item) in rows.items().iter().enumerate() {
            let cell = Session::new(Choice(rows.clone(), index), 216., 32.);
            let label = cell.node("crew-room-option").unwrap();
            assert_eq!(label.control.name(), item.label.as_ref());
            assert!(label.bounds.width >= 160.);
            assert_eq!(
                item.trailing.as_deref(),
                (index == selected).then_some("Selected")
            );
            let check = cell.node("crew-room-check");
            assert_eq!(check.is_some(), index == selected);
            if let Some(check) = check {
                assert!(label.bounds.x + label.bounds.width <= check.bounds.x);
                assert!(
                    matches!(&check.control,Control::Label{style:Some(style),..} if style.svg == Some(appearance::icon(icons::CHECK,"").bytes))
                );
            }
        }
        assert!(ui.input("crew-leads", Input::Activate));
        assert_eq!(ui.take_focus(), Some("crew-lead"));
        assert!(
            matches!(&ui.node("crew-name").unwrap().control,Control::Field{value,..} if value=="Keep my edits")
        );
    }
    assert!(host.writes.lock().unwrap().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn crew_profile_tabs_already_report_the_selected_page() {
    let (mut ui, _) = open(data(), false);
    for key in ["crew-memory", "crew-access"] {
        press(&mut ui, key);
        let on: Vec<_> = ui
            .nodes()
            .iter()
            .filter(|n| {
                matches!(
                    n.control,
                    Control::Button {
                        radio: Some(("crew-tabs", true)),
                        ..
                    }
                )
            })
            .map(|n| n.key)
            .collect();
        assert_eq!(on, [key]);
    }
}

#[test]
fn crew_refresh_keeps_focus_through_a_load() {
    let (mut ui, _) = open(data(), false);
    let enabled = |ui: &Session<Sidebar>| ui.node("crew-refresh").unwrap().control.is_enabled();
    ui.take_focus();
    press(&mut ui, "crew-refresh");
    assert_eq!(ui.take_focus(), Some("crew-refresh"));
    assert!(enabled(&ui), "focus landed on a disabled control");
    ui.set_focus(Some("crew-refresh"));
    press(&mut ui, "crew-refresh");
    finish(&mut ui);
    let landed = ui.take_focus().expect("a loaded crew takes focus");
    assert_ne!(landed, "crew-refresh");
    assert!(ui.node(landed).unwrap().control.is_enabled());
    finish(&mut ui);

    press(&mut ui, "crew-refresh");
    ui.take_focus();
    ui.set_focus(Some("crew-chat"));
    finish(&mut ui);
    assert_eq!(ui.take_focus(), Some("crew-chat"), "the load moved focus");
    finish(&mut ui);

    press(&mut ui, "crew-refresh");
    ui.take_focus();
    ui.set_focus(Some("crew-refresh"));
    assert_eq!(ui.take_requests().len(), 1);
    ui.dispatch(edit(Edit::Loaded(Err("Offline".into()), false)));
    assert!(ui.node("crew-error").is_some());
    assert!(matches!(ui.take_focus(), None | Some("crew-refresh")));
    assert!(enabled(&ui));
}

#[test]
fn crew_title_is_centered_in_its_bar() {
    let (ui, _) = open(data(), false);
    crate::appearance::tests::check_page_title(&ui.node("crew-heading").unwrap().control);
    let title = ui.node("crew-heading").unwrap().bounds;
    let chat = ui.node("crew-chat").unwrap().bounds;
    assert!(title.height < chat.height, "title fills the bar: {title:?}");
    assert_eq!(title.y * 2. + title.height, chat.y * 2. + chat.height);
}
