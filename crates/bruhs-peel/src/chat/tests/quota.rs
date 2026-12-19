use super::*;
use crate::chat::quota::{QuotaHost, QuotaPreferences, RESUME_PROMPT};
use bruhs_models::agent::PermissionMode;
use std::{
    cell::Cell,
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};

struct Host {
    prefs: QuotaPreferences,
    reset: Option<i64>,
    resets: Arc<AtomicUsize>,
}

impl QuotaHost for Host {
    fn preferences(&self, _: &Path) -> QuotaPreferences {
        self.prefs
    }

    fn reset(&self, _: AgentProvider) -> Option<i64> {
        self.resets.fetch_add(1, Ordering::SeqCst);
        self.reset
    }
}

const SNOOZE: QuotaPreferences = QuotaPreferences {
    snooze: true,
    resume: false,
};
const RESUME: QuotaPreferences = QuotaPreferences {
    snooze: false,
    resume: true,
};

struct Clock(Rc<Cell<i64>>);

impl Clock {
    fn attach(
        model: &mut Sidebar,
        prefs: QuotaPreferences,
        reset: Option<i64>,
    ) -> (Self, Arc<AtomicUsize>) {
        let now = Rc::new(Cell::new(EpochMs::now().as_millis()));
        let resets = Arc::new(AtomicUsize::new(0));
        let live = model.live.as_mut().unwrap();
        live.quota.host = Some(Arc::new(Host {
            prefs,
            reset,
            resets: resets.clone(),
        }));
        let read = now.clone();
        live.quota.clock = Some(Rc::new(move || read.get()));
        (Self(now), resets)
    }

    fn at(&self, offset: i64) -> i64 {
        self.0.get() + offset
    }

    fn advance(&self, ms: i64) {
        self.0.set(self.0.get() + ms);
    }
}

#[derive(Default)]
struct Jobs(Vec<peel::Request<Action>>);

impl Jobs {
    fn take(
        &mut self,
        ui: &mut Session<impl App<Action = Action>>,
        key: &str,
    ) -> Option<peel::Request<Action>> {
        self.0.extend(ui.take_requests());
        let index = self.0.iter().rposition(|r| r.key() == Some(key))?;
        let job = self.0.remove(index);
        self.0.retain(|r| r.key() != Some(key));
        Some(job)
    }

    fn run(&mut self, ui: &mut Session<impl App<Action = Action>>, key: &str) -> bool {
        let job = self.take(ui, key).unwrap_or_else(|| panic!("no {key} job"));
        ui.complete(job.run().expect("live job"))
    }
}

fn deliver(ui: &mut Session<impl App>, log: &Log, turn: usize, events: Vec<Event>) {
    for event in events {
        log.borrow()[turn].borrow_mut().send(event);
        ui.poll_local(|| {});
    }
}

fn limited(reset: Option<i64>) -> Vec<Event> {
    vec![
        Event::Session(Some("session-1".into())),
        Event::Text("Partial work".into()),
        Event::Limited(reset),
        Event::Failed("You've hit your usage limit.".into()),
    ]
}

fn limit_row(ui: &mut Session<impl App>) -> Option<String> {
    if ui.node("detail-environment").is_none() {
        assert!(ui.input("details-toggle", Input::Activate));
    }
    if ui.node("detail-activity").is_some() && ui.node("detail-turn-limit").is_none() {
        assert!(ui.input("detail-activity", Input::Activate));
    }
    let row = ui
        .node("detail-turn-limit")
        .map(|node| node.control.name().to_owned());
    ui.dismiss_dialog();
    row
}

fn snoozed_until(ui: &Session<Sidebar>) -> Option<i64> {
    let model = ui.model();
    model.threads[&model.current].shelf.snoozed_until_ms
}

#[test]
fn quota_limit_without_a_host_releases_the_queue_like_disabled_settings() {
    let (mut ui, log) = window();
    send(&mut ui, "First");
    send(&mut ui, "Queued");
    let reset = EpochMs::now().as_millis() + 3_600_000;
    deliver(&mut ui, &log, 0, limited(Some(reset)));
    assert_eq!(log.borrow().len(), 2, "the queue drains at once");
    assert_eq!(log.borrow()[1].borrow().request.prompt, "Queued");
}

#[test]
fn quota_limit_holds_the_queue_until_the_settings_say_to_wait() {
    let (mut model, log) = test_model(None);
    let (clock, resets) = Clock::attach(&mut model, QuotaPreferences::default(), None);
    let mut ui = Session::new(model, 1280., 740.);
    let mut jobs = Jobs::default();
    send(&mut ui, "First");
    send(&mut ui, "Queued");
    deliver(&mut ui, &log, 0, limited(Some(clock.at(3_600_000))));
    assert_eq!(log.borrow().len(), 1, "no drain before the settings answer");
    assert!(jobs.run(&mut ui, "quota-lookup"));
    assert_eq!(log.borrow().len(), 2, "disabled settings release the queue");
    assert_eq!(resets.load(Ordering::SeqCst), 0);
    assert_eq!(snoozed_until(&ui), None);

    let (mut model, log) = test_model(None);
    let (clock, _) = Clock::attach(&mut model, SNOOZE, None);
    let mut ui = Session::new(model, 1280., 740.);
    let mut jobs = Jobs::default();
    send(&mut ui, "First");
    send(&mut ui, "Queued");
    let reset = clock.at(3_600_000);
    deliver(&mut ui, &log, 0, limited(Some(reset)));
    assert!(jobs.run(&mut ui, "quota-lookup"));
    assert_eq!(log.borrow().len(), 1, "a waiting folder keeps the queue");
    assert_eq!(snoozed_until(&ui), Some(reset));
    assert!(
        jobs.take(&mut ui, "quota-resume").is_none(),
        "snooze alone arms no resume"
    );
    let row = limit_row(&mut ui).expect("limit row");
    assert!(row.starts_with("Usage limit resets "), "{row}");
    send(&mut ui, "Next");
    assert_eq!(log.borrow().len(), 2);
    assert_eq!(limit_row(&mut ui), None, "a newer turn hides the old limit");
}

#[test]
fn quota_limit_folds_repeated_reports_and_looks_up_a_missing_reset() {
    let (mut model, log) = test_model(None);
    let now = EpochMs::now().as_millis();
    let (clock, resets) = Clock::attach(&mut model, SNOOZE, Some(now + 7_200_000));
    let mut ui = Session::new(model, 1280., 740.);
    let mut jobs = Jobs::default();
    send(&mut ui, "First");
    deliver(
        &mut ui,
        &log,
        0,
        vec![Event::Limited(Some(clock.at(60_000)))],
    );
    deliver(&mut ui, &log, 0, vec![Event::Limited(None)]);
    deliver(&mut ui, &log, 0, limited(Some(clock.at(120_000))));
    assert!(jobs.run(&mut ui, "quota-lookup"));
    assert_eq!(
        resets.load(Ordering::SeqCst),
        0,
        "a reported reset needs no lookup"
    );
    assert_eq!(snoozed_until(&ui), Some(clock.at(120_000)));

    send(&mut ui, "Again");
    deliver(&mut ui, &log, 1, limited(None));
    assert_eq!(limit_row(&mut ui).as_deref(), Some("Usage limit reached"));
    assert!(jobs.run(&mut ui, "quota-lookup"));
    assert_eq!(resets.load(Ordering::SeqCst), 0, "settings come first");
    assert!(jobs.run(&mut ui, "quota-reset"));
    assert_eq!(resets.load(Ordering::SeqCst), 1);
    assert_eq!(snoozed_until(&ui), Some(now + 7_200_000));
}

#[test]
fn quota_limit_on_a_finished_turn_asks_no_provider_for_its_reset() {
    let (mut model, log) = test_model(None);
    let (_, resets) = Clock::attach(&mut model, SNOOZE, Some(i64::MAX));
    let mut ui = Session::new(model, 1280., 740.);
    let mut jobs = Jobs::default();
    send(&mut ui, "First");
    send(&mut ui, "Queued");
    deliver(
        &mut ui,
        &log,
        0,
        vec![
            Event::Session(Some("session-1".into())),
            Event::Text("Done anyway".into()),
            Event::Limited(None),
            Event::Done,
        ],
    );
    assert!(jobs.run(&mut ui, "quota-lookup"));
    assert!(jobs.take(&mut ui, "quota-reset").is_none());
    assert_eq!(resets.load(Ordering::SeqCst), 0);
    assert_eq!(snoozed_until(&ui), None);
}

#[test]
fn quota_settings_answers_never_wait_behind_a_provider_reset_lookup() {
    let (mut model, log) = test_model(None);
    let (clock, resets) = Clock::attach(&mut model, SNOOZE, Some(i64::MAX));
    let mut ui = Session::new(model, 1280., 740.);
    let mut jobs = Jobs::default();
    send(&mut ui, "First");
    deliver(&mut ui, &log, 0, limited(None));
    assert!(jobs.run(&mut ui, "quota-lookup"));
    let lookup = jobs.take(&mut ui, "quota-reset").expect("provider lookup");
    send(&mut ui, "Again");
    let reset = clock.at(600_000);
    deliver(&mut ui, &log, 1, limited(Some(reset)));
    assert!(jobs.run(&mut ui, "quota-lookup"));
    assert_eq!(snoozed_until(&ui), Some(reset));
    assert_eq!(resets.load(Ordering::SeqCst), 0);
    assert!(ui.complete(lookup.run().unwrap()));
    assert_eq!(resets.load(Ordering::SeqCst), 1);
    assert_eq!(snoozed_until(&ui), Some(reset), "a stale reset is ignored");
}

fn foreground(ui: &Session<impl App>, key: &str) -> Option<peel::Rgb> {
    match &ui.node(key)?.control {
        Control::Label {
            style: Some(style), ..
        }
        | Control::Button {
            style: Some(style), ..
        } => style.text.foreground,
        _ => None,
    }
}

#[test]
fn quota_limit_row_uses_the_muted_detail_tones() {
    let (mut model, log) = test_model(None);
    let (clock, _) = Clock::attach(&mut model, SNOOZE, None);
    let mut ui = Session::new(model, 1280., 740.);
    let mut jobs = Jobs::default();
    send(&mut ui, "First");
    deliver(&mut ui, &log, 0, limited(Some(clock.at(3_600_000))));
    assert!(jobs.run(&mut ui, "quota-lookup"));
    assert!(ui.input("details-toggle", Input::Activate));
    assert!(ui.input("detail-activity", Input::Activate));
    let text = crate::appearance::prose().palette.text;
    let activity = foreground(&ui, "detail-activity");
    assert_eq!(activity, Some(peel::Rgb::from_hex(text[3])));
    assert_eq!(foreground(&ui, "detail-turn-limit"), activity);
    assert_eq!(
        foreground(&ui, "detail-turn-limit-icon"),
        Some(peel::Rgb::from_hex(text[4]))
    );
}

#[test]
fn quota_resume_continues_the_same_session_once_after_the_reset() {
    let (mut model, log) = test_model(None);
    let (clock, _) = Clock::attach(&mut model, RESUME, None);
    let mut ui = Session::new(model, 1280., 740.);
    let mut jobs = Jobs::default();
    send(&mut ui, "Long task");
    let reset = clock.at(150_000);
    deliver(&mut ui, &log, 0, limited(Some(reset)));
    assert!(jobs.run(&mut ui, "quota-lookup"));
    assert_eq!(snoozed_until(&ui), None, "resume alone does not snooze");
    let timer = jobs.take(&mut ui, "quota-resume").expect("armed resume");
    assert_eq!(timer.delay(), Some(Duration::from_secs(60)));
    clock.advance(60_000);
    assert!(ui.complete(timer.run().unwrap()));
    assert!(jobs.take(&mut ui, "quota-lookup").is_none(), "not due yet");
    let timer = jobs.take(&mut ui, "quota-resume").expect("rechecked clock");
    assert_eq!(timer.delay(), Some(Duration::from_secs(60)));
    clock.advance(95_000);
    assert!(ui.complete(timer.run().unwrap()));
    assert_eq!(
        log.borrow().len(),
        1,
        "claimed only after the settings answer"
    );
    assert!(jobs.run(&mut ui, "quota-lookup"));
    assert_eq!(log.borrow().len(), 2);
    {
        let turn = log.borrow()[1].clone();
        let request = &turn.borrow().request;
        assert_eq!(request.prompt, RESUME_PROMPT);
        assert_eq!(request.session.as_deref(), Some("session-1"));
        assert!(!request.fresh_session);
    }
    assert!(jobs.take(&mut ui, "quota-resume").is_none());
    deliver(&mut ui, &log, 1, vec![Event::Done]);
    assert_eq!(log.borrow().len(), 2, "one resume");
}

#[test]
fn quota_resume_is_cancelled_by_a_newer_turn_or_an_unsafe_composer() {
    let (mut model, log) = test_model(None);
    let (clock, _) = Clock::attach(&mut model, RESUME, None);
    let mut ui = Session::new(model, 1280., 740.);
    let mut jobs = Jobs::default();
    send(&mut ui, "Long task");
    deliver(&mut ui, &log, 0, limited(Some(clock.at(30_000))));
    assert!(jobs.run(&mut ui, "quota-lookup"));
    let timer = jobs.take(&mut ui, "quota-resume").expect("armed");
    send(&mut ui, "Something else");
    deliver(&mut ui, &log, 1, vec![Event::Done]);
    clock.advance(31_000);
    assert!(ui.complete(timer.run().unwrap()));
    assert!(jobs.take(&mut ui, "quota-lookup").is_none());
    assert_eq!(log.borrow().len(), 2, "the newer turn cancelled the resume");

    let (mut model, log) = test_model(None);
    let (clock, _) = Clock::attach(&mut model, RESUME, None);
    let mut ui = Session::new(model, 1280., 740.);
    let mut jobs = Jobs::default();
    send(&mut ui, "Long task");
    deliver(&mut ui, &log, 0, limited(Some(clock.at(30_000))));
    assert!(jobs.run(&mut ui, "quota-lookup"));
    assert!(ui.input("draft", Input::Edit("half typed".into())));
    clock.advance(31_000);
    assert!(jobs.run(&mut ui, "quota-resume"));
    assert!(jobs.run(&mut ui, "quota-lookup"));
    assert_eq!(log.borrow().len(), 1, "a draft blocks the resume");
    assert!(jobs.take(&mut ui, "quota-resume").is_none());
}

#[test]
fn quota_resume_needs_an_owned_claude_or_codex_session_and_enabled_resume() {
    for (model, events, prefs) in [
        ("cursor/default", limited(Some(0)), RESUME),
        (
            "codex/test",
            vec![
                Event::Limited(Some(0)),
                Event::Failed("You've hit your usage limit.".into()),
            ],
            RESUME,
        ),
        ("codex/test", limited(Some(0)), SNOOZE),
    ] {
        let (mut sidebar, log) = test_model(None);
        let current = sidebar.current.clone();
        sidebar.threads.get_mut(&current).unwrap().model =
            crate::model_picker::Selection::new(model.into());
        let (clock, _) = Clock::attach(&mut sidebar, prefs, None);
        let mut ui = Session::new(sidebar, 1280., 740.);
        let mut jobs = Jobs::default();
        send(&mut ui, "Task");
        let mut events = events;
        for event in &mut events {
            if let Event::Limited(reset) = event {
                *reset = Some(clock.at(30_000));
            }
        }
        deliver(&mut ui, &log, 0, events);
        assert!(jobs.run(&mut ui, "quota-lookup"));
        assert!(
            jobs.take(&mut ui, "quota-resume").is_none(),
            "{model} {prefs:?}"
        );
    }
}

fn recovered_window(dir: &Path, log: &Log, prefs: QuotaPreferences) -> (Session<Sidebar>, Clock) {
    recovered_with(dir, log, prefs, |_| {})
}

fn recovered_with(
    dir: &Path,
    log: &Log,
    prefs: QuotaPreferences,
    edit: impl FnOnce(&mut Sidebar),
) -> (Session<Sidebar>, Clock) {
    let calls = log.clone();
    let initial = with_setup(
        Some(dir),
        "codex/test".into(),
        |_| unreachable!(),
        None,
        move |request| {
            let producer = Rc::new(RefCell::new(Producer {
                request,
                events: VecDeque::new(),
                waker: None,
                dropped: false,
            }));
            calls.borrow_mut().push(producer.clone());
            Box::new(Stream(producer))
        },
    )
    .unwrap();
    let mut sidebar = recovery::open(initial, dir).unwrap();
    edit(&mut sidebar);
    let (clock, _) = Clock::attach(&mut sidebar, prefs, None);
    (Session::new(sidebar, 1280., 740.), clock)
}

fn saved_file(dir: &Path) -> PathBuf {
    fs::read_dir(dir.join("peel"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|x| x == "json"))
        .unwrap()
}

fn save(ui: &mut Session<Sidebar>, jobs: &mut Jobs) {
    assert!(jobs.run(ui, "save-live-chat"));
    assert!(jobs.run(ui, "save-live-chat"));
}

#[test]
fn quota_resume_survives_a_relaunch_and_starts_only_after_its_claim_is_saved() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let log = Log::default();
    let mut jobs = Jobs::default();
    let reset;
    {
        let (mut ui, clock) = recovered_window(&root, &log, RESUME);
        send(&mut ui, "Long task");
        reset = clock.at(90_000);
        deliver(&mut ui, &log, 0, limited(Some(reset)));
        assert!(jobs.run(&mut ui, "quota-lookup"));
        save(&mut ui, &mut jobs);
        let saved = fs::read_to_string(saved_file(&root)).unwrap();
        let saved: serde_json::Value = serde_json::from_str(&saved).unwrap();
        let entry = &saved["quota_recoveries"][&ui.model().current];
        assert_eq!(entry["reset_at"], reset);
        assert_eq!(entry["session"], "session-1");
        assert_eq!(entry["model"], "codex/test");
        assert!(entry.get("generation").is_none());
    }
    let mut jobs = Jobs::default();
    let (mut ui, clock) = recovered_window(&root, &log, RESUME);
    assert!(limit_row(&mut ui).is_some_and(|row| row.starts_with("Usage limit resets ")));
    let timer = jobs
        .take(&mut ui, "quota-resume")
        .expect("re-armed at launch");
    clock.0.set(reset + 1);
    assert!(ui.complete(timer.run().unwrap()));
    assert!(jobs.run(&mut ui, "quota-lookup"));
    assert_eq!(
        log.borrow().len(),
        1,
        "the claim is saved before the provider runs"
    );
    save(&mut ui, &mut jobs);
    assert_eq!(log.borrow().len(), 2);
    assert_eq!(log.borrow()[1].borrow().request.prompt, RESUME_PROMPT);
    assert_eq!(
        log.borrow()[1].borrow().request.session.as_deref(),
        Some("session-1")
    );
    let saved = fs::read_to_string(saved_file(&root)).unwrap();
    assert!(
        !saved.contains("quota_recoveries"),
        "the claim left the file"
    );
}

#[test]
fn quota_recoveries_from_the_desktop_shape_load_and_mismatched_ones_are_dropped() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let log = Log::default();
    let mut jobs = Jobs::default();
    let (id, mode);
    {
        let (mut ui, _) = recovered_window(&root, &log, RESUME);
        send(&mut ui, "Long task");
        deliver(&mut ui, &log, 0, limited(None));
        id = ui.model().current.clone();
        mode = ui.model().live.as_ref().unwrap().access.mode();
        assert!(jobs.run(&mut ui, "quota-lookup"));
    }
    let path = saved_file(&root);
    let mut saved: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert!(saved.get("quota_recoveries").is_none());
    let message = &saved["threads"][0]["messages"][1];
    let (started, completed) = (
        message["started_at_ms"].clone(),
        message["completed_at_ms"].clone(),
    );
    let entry = |session: &str| {
        serde_json::json!({
            "request": Uuid::new_v4(),
            "reset_at": EpochMs::now().as_millis() + 600_000,
            "model": "codex/test",
            "session": session,
            "project": root.to_str().unwrap(),
            "worktree": null,
            "permission": mode,
            "effective_permission": mode,
            "message_count": 2,
            "started": started,
            "completed": completed,
        })
    };
    saved["quota_recoveries"] = serde_json::json!({ id.clone(): entry("other-session") });
    fs::write(&path, saved.to_string()).unwrap();
    let mut jobs = Jobs::default();
    let (mut ui, _) = recovered_window(&root, &log, RESUME);
    assert!(
        jobs.take(&mut ui, "quota-resume").is_none(),
        "a different session is dropped"
    );
    drop(ui);
    let mut broken = entry("session-1");
    broken["permission"] = "bogus".into();
    saved["quota_recoveries"] = serde_json::json!({ id: entry("session-1"), "gone": broken });
    fs::write(&path, saved.to_string()).unwrap();
    let (mut ui, _) = recovered_window(&root, &log, RESUME);
    assert!(
        jobs.take(&mut ui, "quota-resume").is_some(),
        "the desktop's entry re-arms"
    );
}

#[test]
fn quota_drain_after_disabled_settings_saves_the_started_turn() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let log = Log::default();
    let mut jobs = Jobs::default();
    let (mut ui, clock) = recovered_window(&root, &log, QuotaPreferences::default());
    send(&mut ui, "First");
    send(&mut ui, "Queued");
    deliver(&mut ui, &log, 0, limited(Some(clock.at(60_000))));
    save(&mut ui, &mut jobs);
    assert!(jobs.take(&mut ui, "save-live-chat").is_none());
    assert!(jobs.run(&mut ui, "quota-lookup"));
    assert_eq!(log.borrow().len(), 2);
    save(&mut ui, &mut jobs);
    let saved = fs::read_to_string(saved_file(&root)).unwrap();
    let saved: serde_json::Value = serde_json::from_str(&saved).unwrap();
    assert!(saved["threads"][0]["prompt_queue"]
        .as_array()
        .is_none_or(Vec::is_empty));
    assert_eq!(saved["threads"][0]["messages"][2]["content"], "Queued");
}

#[test]
fn quota_resume_records_and_restores_the_thread_own_access_mode() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let log = Log::default();
    let mut jobs = Jobs::default();
    {
        let (mut ui, clock) = recovered_with(&root, &log, RESUME, |sidebar| {
            let current = sidebar.current.clone();
            sidebar.threads.get_mut(&current).unwrap().access_override = Some(
                crate::model_picker::Access::from_mode(PermissionMode::AcceptEdits),
            );
        });
        send(&mut ui, "Long task");
        assert_eq!(
            log.borrow()[0].borrow().request.permission_mode,
            PermissionMode::AcceptEdits
        );
        deliver(&mut ui, &log, 0, limited(Some(clock.at(600_000))));
        assert!(jobs.run(&mut ui, "quota-lookup"));
        save(&mut ui, &mut jobs);
        let saved = fs::read_to_string(saved_file(&root)).unwrap();
        let saved: serde_json::Value = serde_json::from_str(&saved).unwrap();
        let entry = &saved["quota_recoveries"][&ui.model().current];
        let mode = serde_json::to_value(PermissionMode::AcceptEdits).unwrap();
        assert_eq!(entry["permission"], mode);
        assert_eq!(entry["effective_permission"], mode);
    }
    let mut jobs = Jobs::default();
    let (mut ui, _) = recovered_window(&root, &log, RESUME);
    assert!(
        jobs.take(&mut ui, "quota-resume").is_some(),
        "the thread's own mode re-arms at launch"
    );
}

struct Armed {
    ui: Session<Sidebar>,
    log: Log,
    clock: Clock,
    jobs: Jobs,
}

impl Armed {
    fn new(prefs: QuotaPreferences) -> Self {
        let (mut model, log) = test_model(None);
        let (clock, _) = Clock::attach(&mut model, prefs, None);
        let mut ui = Session::new(model, 1280., 740.);
        let mut jobs = Jobs::default();
        send(&mut ui, "Long task");
        deliver(&mut ui, &log, 0, limited(Some(clock.at(150_000))));
        assert!(jobs.run(&mut ui, "quota-lookup"));
        jobs.0.extend(ui.take_requests());
        assert!(jobs.0.iter().any(|r| r.key() == Some("quota-resume")));
        Self {
            ui,
            log,
            clock,
            jobs,
        }
    }

    fn key(&self) -> u64 {
        let model = self.ui.model();
        model.threads[&model.current].key
    }

    fn resumes(mut self) -> bool {
        self.clock.advance(200_000);
        let timer = self.jobs.take(&mut self.ui, "quota-resume");
        if let Some(due) = timer.and_then(peel::Request::run) {
            self.ui.complete(due);
        }
        if let Some(claim) = self.jobs.take(&mut self.ui, "quota-lookup") {
            self.ui.complete(claim.run().unwrap());
        }
        let resumed = self.log.borrow().len() == 2;
        resumed
    }
}

#[test]
fn quota_resume_ends_when_the_thread_is_settled_snoozed_woken_or_pinned_by_drag_like_gpui() {
    use crate::shelf::Change;
    use bruhs_models::logic::sidebar::SidebarSection;
    let mut ui = Armed::new(RESUME);
    let key = ui.key();
    ui.ui.dispatch(Action::Shelf(key, Change::Pin));
    assert!(ui.resumes(), "pinning from the menu keeps the resume");

    let mut ui = Armed::new(RESUME);
    let key = ui.key();
    ui.ui.dispatch(Action::Shelf(key, Change::Settle));
    ui.ui.dispatch(Action::Shelf(key, Change::Settle));
    assert!(!ui.ui.model().threads[&ui.ui.model().current].shelf.settled);
    assert!(!ui.resumes(), "settling ends the resume");

    let mut ui = Armed::new(RESUME);
    let key = ui.key();
    let until = ui.clock.at(3_600_000);
    ui.ui.dispatch(Action::Shelf(key, Change::Snooze(until)));
    assert!(!ui.resumes(), "snoozing ends the resume");

    let mut ui = Armed::new(QuotaPreferences {
        snooze: true,
        resume: true,
    });
    let key = ui.key();
    assert!(snoozed_until(&ui.ui).is_some());
    ui.ui.dispatch(Action::Shelf(key, Change::Wake));
    assert!(!ui.resumes(), "waking ends the resume");

    let mut ui = Armed::new(RESUME);
    let key = ui.key();
    ui.ui
        .dispatch(Action::MoveThread(crate::thread_list::moves::Drop {
            key,
            section: SidebarSection::Pinned,
            index: 0,
        }));
    assert!(ui.ui.model().threads[&ui.ui.model().current].shelf.pinned);
    assert!(!ui.resumes(), "pinning by drag ends the resume");
}
