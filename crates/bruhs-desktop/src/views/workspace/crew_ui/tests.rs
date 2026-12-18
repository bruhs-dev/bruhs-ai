use super::super::{performance_tests::fixture as chat_fixture, Workspace};
use super::{rail_rows, row_status, unread_text};
use bruhs_models::crew::room::{Room, RoomState, ADD_A_BRUH_FIRST, DELETE_ROOM_CONFIRM, NEW_ROOM};
use bruhs_models::crew::{
    BruhAccess, BruhLook, BruhState, BruhStatus, ServiceNotice, CREW_PROTOCOL, RAIL_FACE_PX,
};
use bruhs_models::reactive::{ReactiveCommand, ReactiveSnapshot};
use bruhs_models::EpochMs;
use gpui::{Entity, VisualTestContext};

fn bruh(name: &str, status: BruhStatus) -> BruhState {
    BruhState {
        agent_id: format!("id-{name}"),
        name: name.into(),
        look: BruhLook::default(),
        access: BruhAccess::default(),
        effort: None,
        status,
        next_wake_ms: None,
        unread: 0,
        computer: false,
        vault: Vec::new(),
        apps: Vec::new(),
        mail: Vec::new(),
    }
}

fn show(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    states: Vec<BruhState>,
    protocol: u32,
) {
    workspace.update_in(cx, |workspace, _, cx| {
        workspace.reactive_automations.update(cx, |panel, cx| {
            panel.show_crew_for_test(states, protocol, cx);
        });
        cx.notify();
    });
    cx.run_until_parked();
}

/// A workspace on the Crew app, whose sidebar lists the crew.
fn fixture(cx: &mut gpui::TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    let (workspace, cx) = chat_fixture(cx);
    workspace.update(cx, |workspace, cx| {
        workspace.active_view = bruhs_models::AppView::Crew;
        cx.notify();
    });
    cx.run_until_parked();
    (workspace, cx)
}

fn leak(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

#[gpui::test]
fn crew_rows_are_as_tall_as_the_web_rows(cx: &mut gpui::TestAppContext) {
    let (workspace, cx) = fixture(cx);
    cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(800.0)));
    show(
        &workspace,
        cx,
        vec![bruh("amy", BruhStatus::Asleep)],
        CREW_PROTOCOL,
    );
    let row = cx.debug_bounds("desktop-crew-row-id-amy").expect("amy");
    // Web: single-line compact control row (`min-h-control` = 32px) with
    // face, name, and right-aligned status chip.
    let web = crate::theme::CONTROL_PX;
    assert!(
        (f32::from(row.size.height) - web).abs() < 0.5,
        "row {:?}, web {web}",
        row.size.height
    );
}

#[gpui::test]
fn the_crew_and_the_threads_each_have_their_own_app(cx: &mut gpui::TestAppContext) {
    let (workspace, cx) = fixture(cx);
    cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(800.0)));
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.new_thread_in_project("proj".into(), "/tmp/bruhs-crew".into(), window, cx);
    });
    show(
        &workspace,
        cx,
        vec![
            bruh("amy", BruhStatus::Asleep),
            bruh("zed", BruhStatus::NeedsYou),
        ],
        CREW_PROTOCOL,
    );
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.activate_sidebar_view(bruhs_models::AppView::Crew, window, cx);
    });
    cx.run_until_parked();
    let rail = cx.debug_bounds("desktop-crew-rail").expect("the crew rail");
    assert!(
        cx.debug_bounds("desktop-sidebar-threads").is_none(),
        "the Crew app shows no threads"
    );
    // New bruh and New room sit where Chat's folder and new-thread
    // buttons do, under the command palette button.
    let palette = cx
        .debug_bounds("desktop-sidebar-command-palette")
        .expect("the palette button");
    let new_room = cx.debug_bounds("desktop-crew-new-room").expect("New room");
    assert_eq!(new_room.center().x, palette.center().x);
    let zed = cx.debug_bounds("desktop-crew-row-id-zed").expect("zed");
    let amy = cx.debug_bounds("desktop-crew-row-id-amy").expect("amy");
    assert!(zed.top() < amy.top(), "whoever needs you comes first");
    assert!(rail.contains(&zed.center()) && rail.contains(&amy.center()));
    // A row is a control: at least 32px tall, with a 20px face.
    assert!(zed.size.height >= gpui::px(crate::theme::CONTROL_PX));
    let face = cx
        .debug_bounds("desktop-bruh-face-crew-id-zed")
        .expect("zed's face");
    assert_eq!(face.size.width, gpui::px(20.0));
    // Clicking a row opens the bruh.
    cx.simulate_click(amy.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    workspace.update(cx, |workspace, cx| {
        assert_eq!(
            workspace.active_view,
            bruhs_models::AppView::Bruh {
                agent_id: "id-amy".into()
            }
        );
        assert_eq!(
            workspace.reactive_automations.read(cx).bruh_page_agent(),
            Some("id-amy")
        );
    });
    assert!(
        cx.debug_bounds("desktop-bruh-page").is_some(),
        "its page shows"
    );
    // Chat shows its threads and no crew.
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.activate_sidebar_view(bruhs_models::AppView::Chat, window, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("desktop-sidebar-threads").is_some());
    assert!(cx.debug_bounds("desktop-crew-rail").is_none());
    // Leaving the bruh closes its page; Automations draws the panel again.
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.activate_sidebar_view(bruhs_models::AppView::Automations, window, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("desktop-bruh-page").is_none());
    workspace.update(cx, |workspace, cx| {
        assert_eq!(
            workspace.reactive_automations.read(cx).bruh_page_agent(),
            None
        );
    });
}

#[gpui::test]
fn crew_faces_sweep_only_with_motion(cx: &mut gpui::TestAppContext) {
    let (workspace, cx) = fixture(cx);
    cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(800.0)));
    show(
        &workspace,
        cx,
        vec![bruh("bo", BruhStatus::Working)],
        CREW_PROTOCOL,
    );
    let face = leak("desktop-bruh-face-crew-id-bo".to_string());
    let sweep = leak("desktop-bruh-face-sweep-crew-id-bo".to_string());
    for reduced in [false, true] {
        cx.update(|_, cx| crate::motion::set_reduced_motion(reduced, cx));
        workspace.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        assert!(cx.debug_bounds(face).is_some(), "the face shows");
        assert_eq!(
            cx.debug_bounds(sweep).is_some(),
            !reduced,
            "reduced: {reduced}"
        );
    }
}

#[gpui::test]
fn a_failed_crew_load_says_why_and_retries(cx: &mut gpui::TestAppContext) {
    let (workspace, cx) = chat_fixture(cx);
    cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(800.0)));
    let thread = workspace.update_in(cx, |workspace, window, cx| {
        workspace.new_thread_in_project("proj".into(), "/tmp/bruhs-crew".into(), window, cx);
        workspace.active_thread_id.clone().expect("the new thread")
    });
    cx.run_until_parked();
    let thread_row = cx
        .debug_bounds(leak(format!(
            "desktop-thread-row-{}",
            super::super::element_key(&thread)
        )))
        .expect("the thread row");
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.activate_sidebar_view(bruhs_models::AppView::Crew, window, cx);
    });
    cx.run_until_parked();
    let fail = |cx: &mut VisualTestContext, offline: bool| {
        workspace.update_in(cx, |workspace, _, cx| {
            workspace.reactive_automations.update(cx, |panel, cx| {
                panel.fail_crew_load_for_test("snapshot → 500", offline, cx);
            });
            cx.notify();
        });
        cx.run_until_parked();
    };
    fail(cx, true);
    let card = cx
        .debug_bounds("desktop-crew-load-error")
        .expect("the load error card");
    let retry = cx.debug_bounds("desktop-crew-retry").expect("retry");
    assert!(card.contains(&retry.center()), "Retry sits in the card");
    let reason = cx
        .debug_bounds("desktop-crew-load-error-reason")
        .expect("the reason");
    assert!(
        reason.top() >= retry.top(),
        "the reason sits under the title row"
    );
    assert!(retry.size.height >= gpui::px(crate::theme::CONTROL_XS_PX));
    // The card's edges sit where Chat's thread cards do, so switching
    // apps keeps them still.
    assert_eq!(
        card.left(),
        thread_row.left(),
        "card {card:?}, thread {thread_row:?}"
    );
    assert_eq!(
        card.right(),
        thread_row.right(),
        "card {card:?}, thread {thread_row:?}"
    );
    workspace.update(cx, |workspace, cx| {
        assert!(workspace.reactive_automations.read(cx).crew_load_offline());
    });
    fail(cx, false);
    workspace.update(cx, |workspace, cx| {
        assert!(!workspace.reactive_automations.read(cx).crew_load_offline());
    });
    // Retry reads again; tests never reach a server, so the card stays.
    cx.simulate_click(retry.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("desktop-crew-load-error").is_some());
    // Once the crew loads, the card goes.
    show(&workspace, cx, Vec::new(), CREW_PROTOCOL);
    assert!(cx.debug_bounds("desktop-crew-load-error").is_none());
}

#[gpui::test]
fn an_older_service_shows_a_notice(cx: &mut gpui::TestAppContext) {
    let (workspace, cx) = fixture(cx);
    cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(800.0)));
    show(&workspace, cx, Vec::new(), CREW_PROTOCOL);
    assert!(cx.debug_bounds("desktop-crew-notice").is_none());
    show(&workspace, cx, Vec::new(), 0);
    assert!(cx.debug_bounds("desktop-crew-notice").is_some());
    // New bruh needs the newer service.
    let new = cx.debug_bounds("desktop-crew-new").expect("new bruh");
    cx.simulate_click(new.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    workspace.update(cx, |workspace, _| assert!(workspace.overlay.is_none()));
    // Like the web title, New bruh says why it is off.
    workspace.update(cx, |workspace, cx| {
        assert_eq!(
            workspace.new_bruh_title(cx),
            ServiceNotice::ServingOld.message()
        );
    });
    show(&workspace, cx, Vec::new(), CREW_PROTOCOL);
    workspace.update(cx, |workspace, cx| {
        assert_eq!(workspace.new_bruh_title(cx), super::NEW_BRUH_LABEL);
    });
}

#[gpui::test]
fn resume_all_sends_one_command(cx: &mut gpui::TestAppContext) {
    let (workspace, cx) = fixture(cx);
    cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(800.0)));
    show(
        &workspace,
        cx,
        vec![bruh("cy", BruhStatus::Paused)],
        CREW_PROTOCOL,
    );
    let resume = cx
        .debug_bounds("desktop-crew-resume-all")
        .expect("resume all");
    cx.simulate_click(resume.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    workspace.update(cx, |workspace, cx| {
        assert_eq!(
            workspace.reactive_automations.read(cx).sent_for_test(),
            [ReactiveCommand::ResumeAll]
        );
    });
}

fn queued_run(id: &str) -> bruhs_models::reactive::ReactiveRun {
    serde_json::from_value(serde_json::json!({
        "id": id, "agent_id": "id-amy", "source_id": null, "subscription_id": null,
        "event_id": null, "status": "queued", "prompt": id, "thread_id": "t",
        "session_id": null, "created_at": 1, "updated_at": 1,
        "not_before": 1, "result": null, "error": null,
    }))
    .unwrap()
}

fn show_runs(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    protocol: u32,
    runs: Vec<bruhs_models::reactive::ReactiveRun>,
) {
    workspace.update_in(cx, |workspace, _, cx| {
        workspace.reactive_automations.update(cx, |panel, cx| {
            panel.show_snapshot_for_test(
                bruhs_models::reactive::ReactiveSnapshot {
                    protocol,
                    runs,
                    ..Default::default()
                },
                cx,
            );
        });
    });
    cx.run_until_parked();
}

fn sent(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<ReactiveCommand> {
    workspace.update(cx, |workspace, cx| {
        workspace
            .reactive_automations
            .read(cx)
            .sent_for_test()
            .to_vec()
    })
}

fn dispatch(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    action: Box<dyn gpui::Action>,
) {
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.workspace_focus_handle.focus(window, cx);
        window.dispatch_action(action, cx);
    });
    cx.run_until_parked();
}

#[gpui::test]
fn stop_all_stops_the_streaming_thread_and_every_bruh(cx: &mut gpui::TestAppContext) {
    let (workspace, cx) = fixture(cx);
    cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(800.0)));
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.new_thread_in_project("proj".into(), "/tmp/bruhs-crew".into(), window, cx);
        let chat = workspace.active_thread().unwrap().chat.clone();
        chat.update(cx, |chat, _| chat.is_streaming = true);
    });
    show_runs(&workspace, cx, CREW_PROTOCOL, vec![queued_run("q")]);
    dispatch(&workspace, cx, Box::new(super::StopAll));
    workspace.update(cx, |workspace, cx| {
        let chat = workspace.active_thread().unwrap().chat.read(cx);
        assert!(!chat.is_streaming, "the thread on screen stopped");
    });
    assert_eq!(sent(&workspace, cx), [ReactiveCommand::StopAll]);
    workspace.update(cx, |workspace, cx| {
        let notice = workspace.meetings_hub.read(cx).notice.as_ref();
        assert_eq!(
            notice.map(|n| n.message.as_str()),
            Some("Stopped all bruhs.")
        );
    });
}

/// ⌘. never waits behind a command in flight, and says when it failed.
#[gpui::test]
fn stop_all_skips_the_queue_and_reports_a_failure(cx: &mut gpui::TestAppContext) {
    let (workspace, cx) = fixture(cx);
    cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(800.0)));
    show_runs(&workspace, cx, CREW_PROTOCOL, vec![queued_run("q")]);
    workspace.update(cx, |workspace, cx| {
        workspace.reactive_automations.update(cx, |panel, _| {
            panel.set_busy_for_test(true);
            panel.fail_stops_for_test("offline");
        });
    });
    dispatch(&workspace, cx, Box::new(super::StopAll));
    assert_eq!(sent(&workspace, cx), [ReactiveCommand::StopAll]);
    workspace.update(cx, |workspace, cx| {
        let notice = workspace.meetings_hub.read(cx).notice.as_ref();
        assert_eq!(
            notice.map(|n| n.message.as_str()),
            Some("Couldn't stop every bruh: offline")
        );
    });
}

/// The rail's Stop all stops the bruhs without touching the chat on screen.
#[gpui::test]
fn the_rail_stop_all_stops_every_bruh(cx: &mut gpui::TestAppContext) {
    let (workspace, cx) = fixture(cx);
    cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(800.0)));
    show(
        &workspace,
        cx,
        vec![bruh("amy", BruhStatus::Working)],
        CREW_PROTOCOL,
    );
    assert!(cx.debug_bounds("desktop-crew-resume-all").is_none());
    let stop = cx.debug_bounds("desktop-crew-stop-all").expect("stop all");
    cx.simulate_click(stop.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    assert_eq!(sent(&workspace, cx), [ReactiveCommand::StopAll]);
    workspace.update(cx, |workspace, cx| {
        let notice = workspace.meetings_hub.read(cx).notice.as_ref();
        assert_eq!(
            notice.map(|n| n.message.as_str()),
            Some("Stopped all bruhs.")
        );
    });
}

/// With no answer from the service yet, ⌘. sends nothing and says so.
#[gpui::test]
fn stop_all_before_the_service_answers_reports_a_failure(cx: &mut gpui::TestAppContext) {
    let (workspace, cx) = fixture(cx);
    cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(800.0)));
    dispatch(&workspace, cx, Box::new(super::StopAll));
    assert_eq!(sent(&workspace, cx), Vec::<ReactiveCommand>::new());
    workspace.update(cx, |workspace, cx| {
        let notice = workspace.meetings_hub.read(cx).notice.as_ref();
        assert_eq!(
            notice.map(|n| n.message.as_str()),
            Some("Couldn't stop every bruh: the background service hasn't answered yet")
        );
    });
}

#[gpui::test]
fn stop_all_cancels_each_live_run_on_an_old_service(cx: &mut gpui::TestAppContext) {
    let (workspace, cx) = fixture(cx);
    cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(800.0)));
    show_runs(&workspace, cx, 0, vec![queued_run("q")]);
    dispatch(&workspace, cx, Box::new(super::StopAll));
    assert_eq!(
        sent(&workspace, cx),
        [ReactiveCommand::CancelRun { id: "q".into() }]
    );
}

#[gpui::test]
fn cmd_shift_b_focuses_the_first_crew_row(cx: &mut gpui::TestAppContext) {
    let (workspace, cx) = chat_fixture(cx);
    cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(800.0)));
    show(
        &workspace,
        cx,
        vec![
            bruh("amy", BruhStatus::Asleep),
            bruh("zed", BruhStatus::NeedsYou),
        ],
        CREW_PROTOCOL,
    );
    // Chat's sidebar has no crew: the shortcut switches to the Crew app.
    assert!(cx.debug_bounds("desktop-crew-row-id-zed").is_none());
    dispatch(&workspace, cx, Box::new(super::FocusCrew));
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, window, _| {
        assert_eq!(
            workspace.sidebar_mode(),
            super::super::sidebar_ui::SidebarMode::Crew
        );
        assert!(
            workspace.crew_row_focus.is_focused(window),
            "the first row (whoever needs you) has focus"
        );
    });
    assert!(cx.debug_bounds("desktop-crew-row-id-zed").is_some());
}

#[gpui::test]
fn cmd_shift_b_with_no_bruhs_focuses_the_new_button(cx: &mut gpui::TestAppContext) {
    let (workspace, cx) = chat_fixture(cx);
    cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(800.0)));
    show(&workspace, cx, Vec::new(), CREW_PROTOCOL);
    dispatch(&workspace, cx, Box::new(super::FocusCrew));
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, window, _| {
        assert_eq!(workspace.active_view, bruhs_models::AppView::Crew);
        assert!(workspace.crew_new_focus.is_focused(window));
    });
    assert!(
        cx.debug_bounds("desktop-crew-page").is_some(),
        "with no bruh to open, the Crew page offers to make one"
    );
}

#[gpui::test]
fn new_bruh_opens_the_dialog(cx: &mut gpui::TestAppContext) {
    let (workspace, cx) = fixture(cx);
    cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(800.0)));
    show(
        &workspace,
        cx,
        vec![bruh("dee", BruhStatus::Asleep)],
        CREW_PROTOCOL,
    );
    assert!(cx.debug_bounds("desktop-crew-row-id-dee").is_some());
    assert!(
        cx.debug_bounds("desktop-crew-toggle").is_none(),
        "the Crew app's list does not fold"
    );
    let new = cx.debug_bounds("desktop-crew-new").expect("new bruh");
    cx.simulate_click(new.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("desktop-create-bruh").is_some());
    assert!(cx.debug_bounds("desktop-bruh-face-editor").is_some());
    // Web `max-w-2xl`.
    let dialog = cx.debug_bounds("desktop-modal-dialog").expect("dialog");
    assert_eq!(dialog.size.width, gpui::px(672.0));
    // Cancel closes it, and the panel forgets its bruh.
    let cancel = cx
        .debug_bounds("desktop-create-bruh-cancel")
        .expect("cancel");
    cx.simulate_click(cancel.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("desktop-create-bruh").is_none());
    workspace.update(cx, |workspace, cx| {
        assert!(!workspace.reactive_automations.read(cx).create_bruh_open());
    });
}

fn named(id: &str, name: &str) -> BruhState {
    BruhState {
        agent_id: id.into(),
        ..bruh(name, BruhStatus::Asleep)
    }
}

/// A room whose id is its name, so its rail selector reads as its name.
fn room(name: &str, members: &[&str]) -> RoomState {
    RoomState {
        room: Room {
            id: name.into(),
            name: name.into(),
            members: members.iter().map(|id| (*id).to_string()).collect(),
            lead: None,
        },
        last_seq: 0,
        working: Vec::new(),
    }
}

fn snapshot(protocol: u32, bruhs: Vec<BruhState>, rooms: Vec<RoomState>) -> ReactiveSnapshot {
    ReactiveSnapshot {
        protocol,
        bruhs,
        rooms,
        ..Default::default()
    }
}

fn show_rooms(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    bruhs: Vec<BruhState>,
    rooms: Vec<RoomState>,
    protocol: u32,
) {
    workspace.update_in(cx, |workspace, _, cx| {
        workspace.reactive_automations.update(cx, |panel, cx| {
            panel.show_snapshot_for_test(snapshot(protocol, bruhs, rooms), cx);
        });
    });
    cx.run_until_parked();
}

/// The service answers the last command with `answer`.
fn answer(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, answer: ReactiveSnapshot) {
    workspace.update_in(cx, |workspace, _, cx| {
        workspace.reactive_automations.update(cx, |panel, cx| {
            panel.answer_last_for_test(answer, cx);
        });
    });
    cx.run_until_parked();
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::default());
    cx.run_until_parked();
}

/// A key press as the app gets it, without the newline the test
/// platform would also type into a one-line field.
fn press(cx: &mut VisualTestContext, key: &'static str) {
    let keystroke = gpui::Keystroke::parse(key).expect("keystroke");
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    cx.run_until_parked();
}

fn room_dialog_open(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    workspace.update(cx, |workspace, cx| {
        matches!(workspace.overlay, Some(super::Overlay::RoomDialog))
            && workspace.reactive_automations.read(cx).room_dialog_open()
    })
}

#[gpui::test]
fn rooms_sit_under_the_bruhs_in_the_rail(cx: &mut gpui::TestAppContext) {
    let (workspace, cx) = fixture(cx);
    cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(800.0)));
    show_rooms(
        &workspace,
        cx,
        vec![named("a", "Ada")],
        // Byte order would put "Beta" first; the rail ignores case.
        vec![room("Beta", &["a"]), room("alpha", &[])],
        CREW_PROTOCOL,
    );
    let ada = cx.debug_bounds("desktop-crew-row-a").expect("Ada");
    let alpha = cx.debug_bounds("desktop-crew-room-alpha").expect("alpha");
    let beta = cx.debug_bounds("desktop-crew-room-Beta").expect("Beta");
    assert!(ada.bottom() <= alpha.top(), "rooms come after the bruhs");
    assert!(alpha.bottom() <= beta.top(), "rooms go by name, not case");
    assert!(
        (f32::from(alpha.size.height) - f32::from(ada.size.height)).abs() < 0.5,
        "room {:?}, bruh {:?}",
        alpha.size.height,
        ada.size.height
    );
    // The icon takes a face's width, so the names line up.
    let icon = cx
        .debug_bounds("desktop-crew-room-icon-alpha")
        .expect("the room icon");
    assert_eq!(icon.size.width, gpui::px(RAIL_FACE_PX));
    let lists = cx
        .debug_bounds("desktop-crew-lists")
        .expect("one list region");
    assert!(lists.contains(&ada.center()) && lists.contains(&beta.center()));
    // Clicking a room opens it.
    click(cx, "desktop-crew-room-Beta");
    workspace.update(cx, |workspace, _| {
        assert_eq!(
            workspace.active_view,
            bruhs_models::AppView::Room {
                room_id: "Beta".into()
            }
        );
    });
}

/// Web `max-h-[40vh]` on the lists, not on the whole rail: a long
/// crew scrolls inside 40% of the window, under the header and Stop all.
#[gpui::test]
fn a_long_crew_scrolls_inside_the_sidebar(cx: &mut gpui::TestAppContext) {
    let (workspace, cx) = fixture(cx);
    cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(800.0)));
    let names: Vec<String> = (0..30).map(|ix| format!("Bruh{ix:02}")).collect();
    let crew = names.iter().map(|name| named(name, name)).collect();
    show_rooms(
        &workspace,
        cx,
        crew,
        vec![room("Launch", &["Bruh00"]), room("Busy", &["Bruh01"])],
        CREW_PROTOCOL,
    );
    let lists = cx
        .debug_bounds("desktop-crew-lists")
        .expect("one list region");
    let footer = cx
        .debug_bounds("desktop-sidebar-apps-trigger")
        .expect("the app switcher");
    assert!(
        lists.bottom() <= footer.top(),
        "the list {lists:?} stops above the switcher {footer:?}"
    );
    let scroll = workspace.read_with(cx, |workspace, _| workspace.crew_scroll.clone());
    assert!(scroll.max_offset().y > gpui::px(0.0), "the rest scrolls");
}

#[gpui::test]
fn new_room_creates_a_room_with_members_and_lead(cx: &mut gpui::TestAppContext) {
    let (workspace, cx) = fixture(cx);
    cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(800.0)));
    let crew = vec![named("a", "Ada"), named("b", "Bo")];
    show_rooms(&workspace, cx, crew.clone(), Vec::new(), CREW_PROTOCOL);
    click(cx, "desktop-crew-new-room");
    assert!(room_dialog_open(&workspace, cx));
    // Web `max-w-xl`.
    let dialog = cx.debug_bounds("desktop-modal-dialog").expect("dialog");
    assert_eq!(dialog.size.width, gpui::px(576.0));
    click(cx, "desktop-room-name");
    cx.simulate_input("Launch");
    click(cx, "desktop-room-member-a");
    click(cx, "desktop-room-lead");
    click(cx, "desktop-room-lead-option-a");
    assert!(
        cx.debug_bounds("desktop-room-lead-list").is_none(),
        "picking closes the list"
    );
    click(cx, "desktop-room-name");
    press(cx, "enter");
    let sent = sent(&workspace, cx);
    let [ReactiveCommand::CreateRoom { room }] = sent.as_slice() else {
        panic!("one CreateRoom, got {sent:?}");
    };
    assert_eq!(room.name, "Launch");
    assert_eq!(room.members, ["a"]);
    assert_eq!(room.lead.as_deref(), Some("a"));
    let made = RoomState {
        room: room.clone(),
        last_seq: 0,
        working: Vec::new(),
    };
    answer(&workspace, cx, snapshot(CREW_PROTOCOL, crew, vec![made]));
    assert!(!room_dialog_open(&workspace, cx));
    workspace.update(cx, |workspace, _| {
        assert_eq!(
            workspace.active_view,
            bruhs_models::AppView::Room {
                room_id: room.id.clone()
            }
        );
    });
    cx.run_until_parked();
    // The new room's composer, not the New room button, has focus.
    workspace.update_in(cx, |workspace, window, cx| {
        let panel = workspace.reactive_automations.read(cx);
        assert!(panel.room_composer_focused_for_test(window, cx));
    });
}

#[gpui::test]
fn a_refused_room_keeps_the_dialog_open_to_try_again(cx: &mut gpui::TestAppContext) {
    let (workspace, cx) = fixture(cx);
    cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(800.0)));
    show_rooms(
        &workspace,
        cx,
        vec![named("a", "Ada")],
        Vec::new(),
        CREW_PROTOCOL,
    );
    click(cx, "desktop-crew-new-room");
    click(cx, "desktop-room-name");
    cx.simulate_input("Launch");
    click(cx, "desktop-room-member-a");
    click(cx, "desktop-room-submit");
    assert_eq!(sent(&workspace, cx).len(), 1);
    workspace.update(cx, |workspace, cx| {
        assert!(
            workspace
                .reactive_automations
                .read(cx)
                .room_dialog_disabled(),
            "one save at a time"
        );
    });
    workspace.update_in(cx, |workspace, _, cx| {
        workspace.reactive_automations.update(cx, |panel, cx| {
            panel.refuse_room_for_test("A room needs a name.", cx);
        });
    });
    cx.run_until_parked();
    assert!(room_dialog_open(&workspace, cx), "the dialog stays");
    assert!(
        cx.debug_bounds("desktop-room-error").is_some(),
        "with the reason"
    );
    workspace.update(cx, |workspace, cx| {
        assert!(!workspace
            .reactive_automations
            .read(cx)
            .room_dialog_disabled());
    });
    // Create works again, and the reason goes with the next try.
    click(cx, "desktop-room-submit");
    let sent = sent(&workspace, cx);
    assert_eq!(sent.len(), 2);
    assert!(matches!(sent[1], ReactiveCommand::CreateRoom { .. }));
    assert!(cx.debug_bounds("desktop-room-error").is_none());
}

#[gpui::test]
fn the_lead_list_closes_on_escape_and_the_dialog_stays(cx: &mut gpui::TestAppContext) {
    let (workspace, cx) = fixture(cx);
    cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(800.0)));
    show_rooms(
        &workspace,
        cx,
        vec![named("a", "Ada")],
        Vec::new(),
        CREW_PROTOCOL,
    );
    click(cx, "desktop-crew-new-room");
    click(cx, "desktop-room-member-a");
    click(cx, "desktop-room-lead");
    assert!(cx.debug_bounds("desktop-room-lead-list").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("desktop-room-lead-list").is_none());
    assert!(room_dialog_open(&workspace, cx), "only the list closed");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(
        !room_dialog_open(&workspace, cx),
        "a second Escape closes it"
    );
}

/// Like the web Dialog, New room and Room settings open with focus
/// on Name, the first field, not on the close button.
#[gpui::test]
fn the_room_dialog_opens_with_focus_on_name(cx: &mut gpui::TestAppContext) {
    let (workspace, cx) = fixture(cx);
    cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(800.0)));
    show_rooms(
        &workspace,
        cx,
        vec![named("a", "Ada")],
        vec![room("r", &["a"])],
        CREW_PROTOCOL,
    );
    let name_focused = |workspace: &Entity<Workspace>, cx: &mut VisualTestContext| {
        workspace.update_in(cx, |workspace, window, cx| {
            workspace
                .reactive_automations
                .read(cx)
                .room_name_focused_for_test(window, cx)
        })
    };
    click(cx, "desktop-crew-new-room");
    assert!(room_dialog_open(&workspace, cx));
    assert!(name_focused(&workspace, cx), "New room starts on Name");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.open_room_dialog(Some("r".into()), window, cx);
    });
    cx.run_until_parked();
    assert!(name_focused(&workspace, cx), "Room settings starts on Name");
}

#[gpui::test]
fn an_older_service_keeps_new_room_off_with_the_reason(cx: &mut gpui::TestAppContext) {
    let (workspace, cx) = fixture(cx);
    cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(800.0)));
    // Before the service answers, New room is off with its plain title.
    workspace.update(cx, |workspace, cx| {
        assert_eq!(workspace.new_room_block(cx), Some(NEW_ROOM));
    });
    show_rooms(
        &workspace,
        cx,
        vec![bruh("amy", BruhStatus::Asleep)],
        Vec::new(),
        1,
    );
    workspace.update(cx, |workspace, cx| {
        assert_eq!(
            workspace.new_room_block(cx),
            Some(ServiceNotice::ServingOld.message())
        );
    });
    click(cx, "desktop-crew-new-room");
    assert!(!room_dialog_open(&workspace, cx));
    // Stop all still works on the older service.
    click(cx, "desktop-crew-stop-all");
    assert_eq!(sent(&workspace, cx), [ReactiveCommand::StopAll]);
    // A current service with nobody in the crew asks for a bruh first.
    show_rooms(&workspace, cx, Vec::new(), Vec::new(), CREW_PROTOCOL);
    workspace.update(cx, |workspace, cx| {
        assert_eq!(workspace.new_room_block(cx), Some(ADD_A_BRUH_FIRST));
    });
}

#[gpui::test]
fn room_settings_delete_asks_first(cx: &mut gpui::TestAppContext) {
    let (workspace, cx) = fixture(cx);
    cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(800.0)));
    let crew = vec![named("a", "Ada")];
    show_rooms(
        &workspace,
        cx,
        crew.clone(),
        vec![room("r", &["a"])],
        CREW_PROTOCOL,
    );
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.open_room_dialog(Some("r".into()), window, cx);
    });
    cx.run_until_parked();
    assert!(room_dialog_open(&workspace, cx));
    assert!(cx.debug_bounds("desktop-room-delete-confirm").is_none());
    click(cx, "desktop-room-delete");
    assert!(
        cx.debug_bounds("desktop-room-delete-confirm").is_some(),
        "{DELETE_ROOM_CONFIRM}"
    );
    assert!(cx.debug_bounds("desktop-room-delete").is_none());
    assert!(sent(&workspace, cx).is_empty(), "nothing yet");
    let focus = |workspace: &Entity<Workspace>, cx: &mut VisualTestContext| {
        workspace.update_in(cx, |workspace, window, cx| {
            let (delete, keep) = workspace
                .reactive_automations
                .read(cx)
                .room_focus_for_test()
                .expect("the dialog is open");
            (delete.is_focused(window), keep.is_focused(window))
        })
    };
    assert_eq!(focus(&workspace, cx), (false, true), "focus is on Keep");
    click(cx, "desktop-room-delete-keep");
    assert!(cx.debug_bounds("desktop-room-delete-confirm").is_none());
    assert_eq!(focus(&workspace, cx), (true, false), "back on Delete room");
    assert!(sent(&workspace, cx).is_empty());
    click(cx, "desktop-room-delete");
    click(cx, "desktop-room-delete-yes");
    assert_eq!(
        sent(&workspace, cx),
        [ReactiveCommand::DeleteRoom { id: "r".into() }]
    );
    answer(&workspace, cx, snapshot(CREW_PROTOCOL, crew, Vec::new()));
    assert!(!room_dialog_open(&workspace, cx), "it closes once deleted");
}

/// A room opens its own page, not Automations; Room settings there
/// opens the room dialog, and deleting the room leaves a notice with
/// focus on it.
#[gpui::test]
fn a_room_row_opens_the_room_page_and_its_settings(cx: &mut gpui::TestAppContext) {
    let (workspace, cx) = fixture(cx);
    cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(800.0)));
    let crew = vec![named("a", "Ada")];
    show_rooms(
        &workspace,
        cx,
        crew.clone(),
        vec![room("Beta", &["a"])],
        CREW_PROTOCOL,
    );
    click(cx, "desktop-crew-room-Beta");
    workspace.update(cx, |workspace, cx| {
        assert_eq!(
            workspace.active_view,
            bruhs_models::AppView::Room {
                room_id: "Beta".into()
            }
        );
        let panel = workspace.reactive_automations.read(cx);
        assert_eq!(panel.room_page_id(), Some("Beta"));
        assert_eq!(panel.bruh_page_agent(), None);
    });
    assert!(
        cx.debug_bounds("desktop-room-page").is_some(),
        "its page shows"
    );
    assert!(cx.debug_bounds("reactive-introduction").is_none());
    click(cx, "desktop-room-settings");
    assert!(room_dialog_open(&workspace, cx));
    workspace.update(cx, |workspace, cx| {
        assert!(workspace
            .reactive_automations
            .read(cx)
            .room_dialog_editing());
    });
    click(cx, "desktop-room-delete");
    click(cx, "desktop-room-delete-yes");
    answer(&workspace, cx, snapshot(CREW_PROTOCOL, crew, Vec::new()));
    assert!(!room_dialog_open(&workspace, cx));
    assert!(cx.debug_bounds("desktop-room-gone").is_some());
    assert!(cx.debug_bounds("desktop-room-settings").is_none());
    assert!(cx.debug_bounds("desktop-room-composer").is_none());
    workspace.update_in(cx, |workspace, window, cx| {
        assert!(workspace
            .reactive_automations
            .read(cx)
            .room_gone_focused_for_test(window));
    });
    // Leaving the room closes its page; Automations draws the panel again.
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.activate_sidebar_view(bruhs_models::AppView::Automations, window, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("desktop-room-page").is_none());
    workspace.update(cx, |workspace, cx| {
        assert_eq!(workspace.reactive_automations.read(cx).room_page_id(), None);
    });
}

#[test]
fn rows_put_whoever_needs_you_first_and_say_when_a_sleeper_wakes() {
    let rows = rail_rows(&[
        bruh("Off", BruhStatus::Off),
        bruh("Zed", BruhStatus::Asleep),
        bruh("Ann", BruhStatus::NeedsYou),
        bruh("Bo", BruhStatus::Paused),
    ]);
    let names: Vec<&str> = rows.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(names, ["Ann", "Zed", "Bo", "Off"]);
    let mut sleeper = bruh("Zed", BruhStatus::Asleep);
    assert_eq!(row_status(&sleeper), "Asleep");
    sleeper.next_wake_ms = Some(EpochMs::saturating_from_i64(1_000));
    assert!(row_status(&sleeper).starts_with("Wakes "));
}

#[test]
fn the_unread_pill_caps_at_ninety_nine() {
    assert_eq!(unread_text(3), "3");
    assert_eq!(unread_text(99), "99");
    assert_eq!(unread_text(100), "99+");
}
