use super::*;
use crate::model_picker::Access;
use bruhs_models::{
    agent::PermissionMode,
    delivery::generation::OptionKind,
    roles::{Role, RoleBook, RoleOverride},
    thread_link::{ThreadAccess, ThreadOperation, ThreadReply},
};
use std::sync::{Arc, Mutex};

fn writer() -> Role {
    Role {
        id: "role-writer".into(),
        name: "Writer".into(),
        use_for: "Drafts prose".into(),
        model: Some("claude/sonnet".into()),
        effort: Some("high".into()),
        access: Some(PermissionMode::Plan),
        instructions: "Write plainly.".into(),
    }
}

fn reviewer() -> Role {
    Role {
        id: "role-reviewer".into(),
        name: "Reviewer".into(),
        instructions: "Be brief.".into(),
        ..Role::default()
    }
}

fn roles_window() -> (Session<Sidebar>, Log) {
    let (mut model, log) = test_model(None);
    let live = model.live.as_mut().unwrap();
    live.roles.book = RoleBook {
        roles: vec![writer(), reviewer()],
        by_project: Default::default(),
    };
    (Session::new(model, 1280., 740.), log)
}

fn notice(ui: &Session<Sidebar>) -> String {
    ui.node("notice").unwrap().control.name().to_owned()
}

struct Sent {
    model: String,
    model_options: bruhs_models::delivery::generation::GenerationOptions,
    instructions: Option<String>,
    effort: Option<String>,
    autocompact: Option<String>,
    permission_mode: PermissionMode,
    thread_access: ThreadAccess,
    fresh_session: bool,
    session: Option<String>,
    prompt: String,
}

fn request(log: &Log, index: usize) -> Sent {
    let producer = log.borrow()[index].clone();
    let producer = producer.borrow();
    let r = &producer.request;
    Sent {
        model: r.model.clone(),
        model_options: r.model_options.clone(),
        instructions: r.instructions.clone(),
        effort: r.effort.clone(),
        autocompact: r.autocompact.clone(),
        permission_mode: r.permission_mode,
        thread_access: r.thread_access,
        fresh_session: r.fresh_session,
        session: r.session.clone(),
        prompt: r.prompt.clone(),
    }
}

fn run(ui: &mut Session<Sidebar>, log: &Log, index: usize, events: Vec<Event>) {
    for event in events {
        log.borrow()[index].borrow_mut().send(event);
        ui.poll_local(|| {});
    }
}

fn type_command(ui: &mut Session<Sidebar>, text: &str) {
    assert!(ui.input("draft", Input::Edit(text.into())));
    assert!(ui.input("send", Input::Activate));
}

fn current(ui: &Session<Sidebar>) -> &Thread {
    &ui.model().threads[&ui.model().current]
}

#[test]
fn role_lists_and_explains_when_no_role_exists_and_is_never_a_turn() {
    let (mut ui, log) = session_without_roles();
    type_command(&mut ui, "/role");
    assert!(log.borrow().is_empty());
    assert_eq!(notice(&ui), "No roles yet. Add one in Settings → General.");
    assert_eq!(
        ui.take_announcements(),
        ["No roles yet. Add one in Settings → General."]
    );
    assert_eq!(current(&ui).draft, "");
    type_command(&mut ui, "/role Writer");
    assert!(log.borrow().is_empty());
    assert_eq!(
        notice(&ui),
        "No role named “Writer”. Add one in Settings → General."
    );
}

fn session_without_roles() -> (Session<Sidebar>, Log) {
    let (model, log) = test_model(None);
    (Session::new(model, 1280., 740.), log)
}

#[test]
fn role_sets_the_model_chip_instructions_effort_and_narrowed_access() {
    let (mut model, log) = test_model(None);
    let live = model.live.as_mut().unwrap();
    live.roles.book = RoleBook {
        roles: vec![writer(), reviewer()],
        by_project: Default::default(),
    };
    live.access = Access::from_mode(PermissionMode::AcceptEdits);
    let mut ui = Session::new(model, 1280., 740.);
    assert!(ui.node("role-chip").is_none());
    type_command(&mut ui, "/role");
    assert_eq!(
        notice(&ui),
        "No role. Set one with /role <name>: Writer, Reviewer."
    );
    type_command(&mut ui, "/role writer");
    assert!(log.borrow().is_empty());
    assert_eq!(current(&ui).model.id, "claude/sonnet");
    assert!(notice(&ui).starts_with("Role: Writer. Model: "));
    let chip = ui.node("role-chip").expect("role chip");
    assert_eq!(chip.control.name(), "Writer");
    assert_eq!(
        chip.control.accessibility_label(),
        Some("Role: Writer. /role changes it.")
    );
    let title = ui.node("title").unwrap().bounds;
    let chip = ui.node("role-chip").unwrap().bounds;
    let gap = chip.x - (title.x + title.width);
    assert!((7.0..=9.0).contains(&gap), "chip follows the title: {gap}");
    let offset = (title.y + title.height / 2.) - (chip.y + chip.height / 2.);
    assert!(offset.abs() <= 1., "{title:?} {chip:?}");
    assert!(chip.width <= 128.);
    send(&mut ui, "Draft the note");
    let sent = request(&log, 0);
    assert_eq!(sent.model, "claude/sonnet");
    assert_eq!(sent.instructions.as_deref(), Some("Write plainly."));
    assert_eq!(sent.effort.as_deref(), Some("high"));
    assert_eq!(sent.permission_mode, PermissionMode::Plan);
    assert!(ui
        .node("access-mode")
        .is_some_and(|n| n.control.name() == "Accept edits"));
}

#[test]
fn a_role_effort_replaces_the_models_effort_option() {
    let (mut model, log) = test_model(None);
    let id = model.current.clone();
    let option = bruhs_models::delivery::writer_catalog::WriterOption {
        kind: OptionKind::Effort,
        default: "low".into(),
        choices: vec![bruhs_models::delivery::writer_catalog::WriterChoice::new(
            "low", "Low",
        )],
    };
    assert!(model
        .threads
        .get_mut(&id)
        .unwrap()
        .model
        .options
        .set_choice(&option, "low"));
    let live = model.live.as_mut().unwrap();
    live.roles.book = RoleBook {
        roles: vec![Role {
            effort: Some("max".into()),
            ..reviewer()
        }],
        by_project: Default::default(),
    };
    let mut ui = Session::new(model, 1280., 740.);
    send(&mut ui, "Plain");
    assert_eq!(request(&log, 0).effort.as_deref(), Some("low"));
    assert_eq!(
        request(&log, 0)
            .model_options
            .configured(OptionKind::Effort),
        Some("low")
    );
    run(&mut ui, &log, 0, vec![Event::Done]);
    type_command(&mut ui, "/role Reviewer");
    assert_eq!(current(&ui).model.id, "codex/test");
    send(&mut ui, "With role");
    assert_eq!(request(&log, 1).effort.as_deref(), Some("max"));
    assert_eq!(
        request(&log, 1)
            .model_options
            .configured(OptionKind::Effort),
        None
    );
}

#[test]
fn role_removal_keeps_the_model_and_an_unknown_name_lists_the_roles() {
    let (mut ui, log) = roles_window();
    type_command(&mut ui, "/role none");
    assert_eq!(notice(&ui), "No role is set.");
    type_command(&mut ui, "/role Editor");
    assert_eq!(
        notice(&ui),
        "No role named “Editor”. Roles: Writer, Reviewer."
    );
    type_command(&mut ui, "/role Writer");
    type_command(&mut ui, "/role");
    assert!(notice(&ui).starts_with("Role: Writer ("), "{}", notice(&ui));
    type_command(&mut ui, "/role off");
    assert_eq!(notice(&ui), "Role removed.");
    assert!(ui.node("role-chip").is_none());
    assert_eq!(current(&ui).model.id, "claude/sonnet");
    send(&mut ui, "Plain turn");
    let sent = request(&log, 0);
    assert_eq!(sent.instructions, None);
    assert_eq!(sent.effort, None);
    assert_eq!(sent.permission_mode, PermissionMode::Default);
}

#[test]
fn changed_instructions_start_a_new_session_that_carries_the_conversation() {
    let (mut ui, log) = roles_window();
    send(&mut ui, "First question");
    run(
        &mut ui,
        &log,
        0,
        vec![
            Event::Session(Some("session-1".into())),
            Event::Text("First answer".into()),
            Event::Done,
        ],
    );
    send(&mut ui, "Second question");
    assert_eq!(request(&log, 1).session.as_deref(), Some("session-1"));
    run(&mut ui, &log, 1, vec![Event::Done]);
    type_command(&mut ui, "/role Reviewer");
    send(&mut ui, "Review it");
    {
        let sent = request(&log, 2);
        assert!(sent.fresh_session);
        assert_eq!(sent.session, None);
        assert_eq!(sent.instructions.as_deref(), Some("Be brief."));
        assert!(sent.prompt.contains("First answer"), "{}", sent.prompt);
        assert!(sent.prompt.ends_with("Review it"), "{}", sent.prompt);
    }
    run(
        &mut ui,
        &log,
        2,
        vec![Event::Session(Some("session-2".into())), Event::Done],
    );
    type_command(&mut ui, "/role reviewer");
    send(&mut ui, "Again");
    {
        let sent = request(&log, 3);
        assert!(!sent.fresh_session);
        assert_eq!(sent.session.as_deref(), Some("session-2"));
        assert_eq!(sent.prompt, "Again");
    }
    run(&mut ui, &log, 3, vec![Event::Done]);
    type_command(&mut ui, "/role none");
    send(&mut ui, "Without a role");
    let sent = request(&log, 4);
    assert!(sent.fresh_session);
    assert_eq!(sent.session, None);
    assert_eq!(sent.instructions, None);
}

#[test]
fn role_is_set_while_a_turn_runs_and_the_running_turn_keeps_its_request() {
    let (mut ui, log) = roles_window();
    send(&mut ui, "Long task");
    type_command(&mut ui, "/role Reviewer");
    assert_eq!(log.borrow().len(), 1);
    assert!(!log.borrow()[0].borrow().dropped);
    assert_eq!(request(&log, 0).instructions, None);
    assert_eq!(notice(&ui), "Role: Reviewer.");
    run(&mut ui, &log, 0, vec![Event::Done]);
    send(&mut ui, "Next");
    assert_eq!(request(&log, 1).instructions.as_deref(), Some("Be brief."));
}

fn chip_beside(title: &str) -> (peel::Rect, peel::Rect) {
    let (mut model, _log) = test_model(None);
    let id = model.current.clone();
    model.threads.get_mut(&id).unwrap().title = title.into();
    let live = model.live.as_mut().unwrap();
    live.roles.book = RoleBook {
        roles: vec![writer()],
        by_project: Default::default(),
    };
    let mut ui = Session::new(model, 1280., 740.);
    type_command(&mut ui, "/role Writer");
    (
        ui.node("title").unwrap().bounds,
        ui.node("role-chip").unwrap().bounds,
    )
}

#[test]
fn a_long_title_shrinks_and_the_role_chip_keeps_its_width() {
    let (_, short) = chip_beside("Release notes");
    let (title, chip) = chip_beside(&"Release notes for the quarter ".repeat(4));
    assert_eq!(chip.width, short.width, "{chip:?} {short:?}");
    let gap = chip.x - (title.x + title.width);
    assert!((7.0..=9.0).contains(&gap), "chip follows the title: {gap}");
    assert!(title.width > 0., "{title:?}");
}

fn em_advance(face: &[u8]) -> f64 {
    let word = |at: usize| f64::from(u16::from_be_bytes([face[at], face[at + 1]]));
    let tables = usize::from(u16::from_be_bytes([face[4], face[5]]));
    let table = |tag: &[u8]| {
        let record = (0..tables)
            .map(|i| 12 + 16 * i)
            .find(|&at| &face[at..at + 4] == tag)
            .expect("font table");
        let offset = u32::from_be_bytes(face[record + 8..record + 12].try_into().unwrap());
        usize::try_from(offset).unwrap()
    };
    word(table(b"hhea") + 10) / word(table(b"head") + 18)
}

#[test]
fn the_header_title_is_as_wide_as_its_face_draws_it() {
    let body = crate::appearance::theme().body;
    let peel::Font::Embedded(face) = body.font else {
        panic!("embedded body face")
    };
    let name = "Release notes";
    let chars = u32::try_from(name.chars().count()).unwrap();
    let drawn = f64::from(chars) * f64::from(body.size) * em_advance(face);
    let (beside_chip, _) = chip_beside(name);
    assert!(beside_chip.width >= drawn, "{beside_chip:?} < {drawn}");
    let (mut model, _log) = test_model(None);
    let id = model.current.clone();
    model.threads.get_mut(&id).unwrap().title = name.into();
    let ui = Session::new(model, 1280., 740.);
    let alone = ui.node("title").unwrap().bounds;
    assert!(alone.width >= drawn, "{alone:?} < {drawn}");
}

#[test]
fn role_header_leaves_room_for_the_last_title_glyph_and_chip_padding() {
    let (mut ui, log) = roles_window();
    ui.resize(1600., 740.);
    type_command(&mut ui, "/role Writer");
    let title = ui.node("title").unwrap().bounds;
    assert!(ui.double_click_at(title.x + 4., title.y + title.height / 2.));
    assert!(ui.node("role-chip").is_none());
    let name = "Release notes";
    assert!(ui.input("title-rename", Input::Edit(name.into())));
    assert!(ui.input("title-rename", Input::Activate));

    let peel::Font::Embedded(face) = crate::appearance::small_label().font else {
        panic!("embedded tracked face")
    };
    let advance = em_advance(face);
    let tracked = |text: &str, size: f64| {
        (f64::from(u32::try_from(text.chars().count()).unwrap()) * size * advance).ceil()
    };
    let title = ui.node("title").unwrap();
    assert_eq!(title.control.name(), name);
    let title = title.bounds;
    let chip = ui.node("role-chip").unwrap();
    assert_eq!(chip.control.name(), "Writer");
    let chip = chip.bounds;
    assert!(
        title.width >= tracked(name, 13.),
        "role header clips the final title glyph: {title:?}"
    );
    assert!(
        chip.width >= tracked("Writer", 12.) + 12.,
        "role chip loses its side padding: {chip:?}"
    );
    assert_eq!(chip.x - (title.x + title.width), 8.);

    ui.resize(320., 740.);
    let compact = ui.node("title").unwrap().bounds;
    let role = ui.node("role-chip").unwrap().bounds;
    let pen = ui.node("rename-title").unwrap().bounds;
    assert_eq!(role.width, chip.width);
    assert!(
        compact.width >= tracked("R", 13.) && compact.x + compact.width <= role.x,
        "{compact:?} {role:?}"
    );
    assert!(
        role.x + role.width <= pen.x && pen.width >= 24. && pen.x + pen.width <= 320.,
        "{role:?} {pen:?}"
    );
    assert!(ui.input("rename-title", Input::Activate));
    assert!(ui.input("title-rename", Input::Cancel));
    type_command(&mut ui, "/role none");
    assert!(ui.node("role-chip").is_none());
    ui.resize(1600., 740.);
    assert_eq!(ui.node("title").unwrap().bounds.width, title.width);
    assert_eq!(current(&ui).title, name);
    assert!(log.borrow().is_empty());
}

#[test]
fn role_waits_while_chips_are_attached_or_a_message_is_being_edited() {
    let (source, _, chips) = bruhs_models::logic::context_chip::insert_chip(
        "/role Writer ",
        &[],
        "/role Writer ".len(),
        "notes",
        bruhs_models::logic::context_chip::ChipKind::File {
            path: "src/a.rs".into(),
        },
    );
    let (mut model, log) = test_model(None);
    model.live.as_mut().unwrap().roles.book = RoleBook {
        roles: vec![writer()],
        by_project: Default::default(),
    };
    let id = model.current.clone();
    let thread = model.threads.get_mut(&id).unwrap();
    thread.draft.clone_from(&source);
    thread.chips.clone_from(&chips);
    let mut ui = Session::new(model, 1280., 740.);
    ui.dispatch(Action::Submit);
    assert_eq!(notice(&ui), "Finish editing before using a command.");
    assert!(ui.node("role-chip").is_none());
    assert_eq!(current(&ui).draft, source);
    assert_eq!(current(&ui).chips, chips);
    assert!(log.borrow().is_empty());

    let (mut ui, log) = roles_window();
    send(&mut ui, "active");
    send(&mut ui, "queued");
    let Control::List { rows, .. } = &ui.node("queued").unwrap().control else {
        panic!("expected queued rows")
    };
    let queued = rows.items()[0].id;
    assert!(ui.input("queued", Input::Open(queued)));
    assert!(ui.input("draft", Input::Edit("/role Writer".into())));
    ui.dispatch(Action::Submit);
    assert_eq!(notice(&ui), "Finish editing before using a command.");
    assert!(ui.node("role-chip").is_none());
    assert_eq!(current(&ui).draft, "/role Writer");
    assert_eq!(log.borrow().len(), 1);
}

#[test]
fn the_role_notice_expires_and_a_newer_notice_is_kept() {
    let (mut ui, _log) = roles_window();
    let timers = |ui: &mut Session<Sidebar>| {
        ui.take_requests()
            .into_iter()
            .filter(|r| r.key() == Some("chat-notice"))
            .map(|r| r.delay())
            .collect::<Vec<_>>()
    };
    type_command(&mut ui, "/role Reviewer");
    assert_eq!(timers(&mut ui), [Some(std::time::Duration::from_secs(8))]);
    type_command(&mut ui, "/role");
    assert_eq!(timers(&mut ui).len(), 1);
    ui.dispatch(Action::DismissNotice(1));
    assert!(notice(&ui).starts_with("Role: Reviewer. /role none"));
    ui.dispatch(Action::DismissNotice(2));
    assert!(!notice(&ui).starts_with("Role:"), "{}", notice(&ui));
}

#[test]
fn autocompact_goes_only_to_claude_and_the_window_effort_needs_a_model_that_takes_it() {
    let settings =
        || crate::chat::roles::Settings::read(None, Some("200000"), Some("medium"), None);
    let (mut model, log) = test_model(None);
    model.live.as_mut().unwrap().roles = settings();
    let mut ui = Session::new(model, 1280., 740.);
    send(&mut ui, "Codex turn");
    assert_eq!(request(&log, 0).autocompact, None);
    assert_eq!(request(&log, 0).effort, None);
    let (mut model, log) = test_model(None);
    model.live.as_mut().unwrap().roles = settings();
    let id = model.current.clone();
    let thread = model.threads.get_mut(&id).unwrap();
    thread.model = crate::model_picker::Selection::new("claude/opus".into());
    thread.model.metadata = Some(std::sync::Arc::new(
        bruhs_models::delivery::writer_catalog::WriterCliModel {
            id: "claude/opus".into(),
            label: "Opus".into(),
            provider: bruhs_models::agent::AgentProvider::Claude,
            is_legacy: false,
            options: vec![bruhs_models::delivery::writer_catalog::WriterOption {
                kind: OptionKind::Effort,
                default: "low".into(),
                choices: vec![bruhs_models::delivery::writer_catalog::WriterChoice::new(
                    "medium", "Medium",
                )],
            }],
        },
    ));
    let mut ui = Session::new(model, 1280., 740.);
    send(&mut ui, "Claude turn");
    assert_eq!(request(&log, 0).autocompact.as_deref(), Some("200000"));
    assert_eq!(request(&log, 0).effort.as_deref(), Some("medium"));
}

#[test]
fn a_new_project_thread_starts_with_the_projects_saved_permissions() {
    let (mut model, log) = test_model(None);
    model.projects[0].path = "/fixture/example".into();
    let live = model.live.as_mut().unwrap();
    live.roles
        .project_access
        .insert("/fixture/example".into(), PermissionMode::Plan);
    let mut ui = Session::new(model, 1280., 740.);
    ui.dispatch(Action::NewThread {
        inherit_project: true,
    });
    assert_eq!(
        current(&ui).access_override,
        Some(Access::from_mode(PermissionMode::Plan))
    );
    send(&mut ui, "Planned");
    assert_eq!(request(&log, 0).permission_mode, PermissionMode::Plan);
}

type Replies = Arc<Mutex<Vec<ThreadReply>>>;

fn ask(ui: &mut Session<Sidebar>, log: &Log, index: usize, operation: ThreadOperation) -> Replies {
    let replies = Replies::default();
    let sink = replies.clone();
    log.borrow()[index]
        .borrow_mut()
        .send(Event::Threads(ThreadCall::new(operation, move |reply| {
            sink.lock().unwrap().push(reply);
        })));
    ui.poll_local(|| {});
    replies
}

fn text(replies: &Replies) -> String {
    let replies = std::mem::take(&mut *replies.lock().unwrap());
    assert_eq!(replies.len(), 1);
    format!("{:?}", replies[0])
}

fn messaging_window() -> (Session<Sidebar>, Log) {
    let (mut model, log) = test_model(None);
    let live = model.live.as_mut().unwrap();
    let mut book = RoleBook {
        roles: vec![writer(), reviewer()],
        by_project: Default::default(),
    };
    book.by_project.insert(
        "Example".into(),
        vec![RoleOverride {
            role: "role-writer".into(),
            model: Some("codex/writer".into()),
            ..RoleOverride::default()
        }],
    );
    live.roles.book = book;
    model.projects[0].path = "/fixture/example".into();
    live.roles
        .project_access
        .insert("/fixture/example".into(), PermissionMode::Plan);
    let mut ui = Session::new(model, 1280., 740.);
    send(&mut ui, "Orchestrate");
    let key = current(&ui).key;
    assert!(ui.input("threads", Input::ContextMenu(key, "messaging-on")));
    (ui, log)
}

#[test]
fn an_agent_starts_a_thread_with_a_role_on_the_projects_model_and_window_access() {
    let (mut ui, log) = messaging_window();
    let replies = ask(
        &mut ui,
        &log,
        0,
        ThreadOperation::Message {
            thread_id: None,
            title: Some("Draft".into()),
            message: "Write the intro".into(),
            wait: false,
            role: Some("writer".into()),
        },
    );
    let reply = text(&replies);
    assert!(reply.contains("Writer"), "{reply}");
    let started = request(&log, 1);
    assert_eq!(started.model, "codex/writer");
    assert_eq!(started.instructions.as_deref(), Some("Write plainly."));
    assert_eq!(started.permission_mode, PermissionMode::Plan);
    assert_eq!(started.thread_access, ThreadAccess::Message);
    drop(started);
    let model = ui.model();
    let created = model
        .threads
        .values()
        .find(|t| t.title == "Draft")
        .expect("started thread");
    assert_eq!(created.access_override, None);
    assert_eq!(
        model.live.as_ref().unwrap().resolved_role_name(created.key),
        Some("Writer")
    );
    let listed = text(&ask(&mut ui, &log, 0, ThreadOperation::List));
    assert!(listed.contains("Writer"), "{listed}");
    assert!(listed.contains("Reviewer"), "{listed}");
}

#[test]
fn an_unknown_role_is_refused_with_the_roles_and_starts_nothing() {
    let (mut ui, log) = messaging_window();
    let threads = ui.model().threads.len();
    let replies = ask(
        &mut ui,
        &log,
        0,
        ThreadOperation::Message {
            thread_id: None,
            title: Some("Draft".into()),
            message: "Write".into(),
            wait: false,
            role: Some("Editor".into()),
        },
    );
    let reply = text(&replies);
    assert!(reply.contains("no role named"), "{reply}");
    assert!(reply.contains("Reviewer"), "{reply}");
    assert_eq!(ui.model().threads.len(), threads);
    assert_eq!(log.borrow().len(), 1);
}

#[test]
fn sidebar_cards_name_the_role_between_the_branch_and_the_model() {
    let (mut ui, _) = roles_window();
    let card = |ui: &Session<Sidebar>, key: u64| {
        let rows = &ui.model().rows;
        rows.items()[rows.position(key).unwrap()].clone()
    };
    let first = current(&ui).key;
    assert!(card(&ui, first).footer_tag.is_none());
    type_command(&mut ui, "/role writer");
    let tagged = card(&ui, first);
    let tag = tagged.footer_tag.as_deref().expect("role tag");
    assert_eq!(&*tag.text, "Writer");
    assert_eq!(tag.max, 96);
    assert_eq!(
        tag.ink,
        Some(peel::Rgb::from_hex(
            crate::appearance::prose().palette.text[3]
        ))
    );
    assert!(tagged.footer.is_some(), "the role keeps the meta line");
    ui.dispatch(Action::NewThread {
        inherit_project: true,
    });
    let left = card(&ui, first);
    assert!(
        left.footer.is_some() && left.footer_tag.is_some(),
        "a card with a role keeps its meta line when another thread is open"
    );
    assert!(left
        .secondary_text()
        .is_some_and(|text| text.contains("Writer")));
    ui.dispatch(Action::Open(first));
    type_command(&mut ui, "/role none");
    assert!(card(&ui, first).footer_tag.is_none());
}
mod settings;

#[test]
fn chat_feedback_is_scoped_and_dismissing_it_preserves_the_next_draft() {
    let (mut ui, log) = roles_window();
    type_command(&mut ui, "/role Reviewer");
    assert!(ui.node("dismiss-notice").is_some());
    assert!(ui.input("draft", Input::Edit("next question".into())));
    assert!(ui.input("dismiss-notice", Input::Activate));
    assert_eq!(current(&ui).draft, "next question");
    assert!(ui.node("dismiss-notice").is_none());
    type_command(&mut ui, "/role");
    assert!(ui.node("dismiss-notice").is_some());
    ui.dispatch(Action::NewThread {
        inherit_project: true,
    });
    assert!(ui.node("dismiss-notice").is_none());
    assert!(!notice(&ui).starts_with("Role:"));
    assert!(log.borrow().is_empty());
}
