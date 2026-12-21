use super::{
    creation::{capture, replace, row_name, type_field},
    mac::{
        control, draft, enter, find_control, press, schedule_driver, send_key, shortcut,
        test_window,
    },
};
use bruhs_models::local_tools::{ComputerInput, ComputerRequest, ComputerState, Control as Driver};
use bruhs_models::{
    delivery::writer_catalog::WriterCatalog,
    reactive::{ReactiveCommand, ReactiveRun, ReactiveSnapshot},
};
use bruhs_peel::{
    chat::{desktop_with_files, DesktopServices, FileStore},
    AutomationHost, ComputerFeed, FeedConnector, ScreenUpdate,
};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{
    NSAccessibility, NSEventModifierFlags as Mod, NSTableView, NSTextField, NSTextView,
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const DRAFT: &str = "Preserve this chat";
const MESSAGE: &str = "When should we pick the apples?";
fn fixture() -> ReactiveSnapshot {
    let mut s = ReactiveSnapshot {
        protocol: bruhs_models::crew::CREW_PROTOCOL,
        ..Default::default()
    };
    for (id, name, job) in [
        (
            "ada",
            "Ada",
            "Summarize field notes and suggest next steps.",
        ),
        ("sol", "Sol", "Track the harvest calendar."),
    ] {
        s.agents.push(bruhs_models::reactive::ReactiveAgent {
            id: id.into(),
            name: name.into(),
            instructions: job.into(),
            model: bruhs_models::agent::AgentProvider::Claude
                .default_model()
                .expect("Claude model")
                .into(),
            project_path: String::new(),
            enabled: true,
            memory: "Talk to the orchard manager before setting dates.".into(),
        });
        s.bruhs.push(serde_json::from_value(serde_json::json!({"agent_id":id,"name":name,"look":{},"access":{"level":"ask"},"status":"asleep"})).expect("synthetic bruh"));
    }
    s.bruhs[0].unread = 137;
    s.bruhs[0].next_wake_ms = Some(bruhs_models::EpochMs::saturating_from_i64(
        1_800_000_000_000,
    ));
    s.bruhs[1].status = bruhs_models::crew::BruhStatus::Paused;
    s.rooms.push(serde_json::from_value(serde_json::json!({"room":{"id":"orchard","name":"Harvest","members":["ada","sol"],"lead":"ada"}})).expect("synthetic room"));
    s.proposals.push(serde_json::from_value(serde_json::json!({"id":"field-note","created_at":1,"status":"pending","change":{"type":"set_memory","agent_id":"ada","memory":"Check the weather before harvesting."}})).expect("synthetic proposal"));
    s
}
#[derive(Default)]
struct Page {
    sent: Mutex<Vec<ComputerInput>>,
    received: Mutex<usize>,
}
struct Stream {
    page: Arc<Page>,
    frame: Mutex<Option<Arc<[u8]>>>,
}
impl ComputerFeed for Stream {
    fn next(
        &self,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ScreenUpdate> + Send + '_>> {
        match self.frame.lock().expect("fixture").take() {
            Some(bytes) => Box::pin(std::future::ready(ScreenUpdate::Frame(bytes))),
            None => Box::pin(std::future::pending()),
        }
    }
    fn ack(&self) {
        *self.page.received.lock().expect("ack") += 1;
    }
    fn send(&self, input: ComputerInput) {
        self.page.sent.lock().expect("send").push(input);
    }
}

#[derive(Clone)]
struct Host {
    page: Arc<Page>,
    frame: PathBuf,
    root: PathBuf,
    saved: Arc<Mutex<ReactiveSnapshot>>,
    browser: Arc<Mutex<ComputerState>>,
    commands: Arc<Mutex<Vec<ComputerRequest>>>,
}
#[path = "crew/grants.rs"]
mod grants;
impl AutomationHost for Host {
    fn crew_plugins(
        &self,
        change: Option<(&str, &bruhs_models::crew::AppGrant, bool)>,
    ) -> Result<bruhs_models::apps::AppsListing, String> {
        Ok(grants::plugins(self, change))
    }
    fn crew_vault(&self) -> Result<bruhs_models::vault::VaultListing, String> {
        Ok(grants::orchard_vault())
    }
    fn feed_connector(&self) -> Option<FeedConnector> {
        let page = self.page.clone();
        let file = self.frame.clone();
        Some(Arc::new(move |id| {
            assert_eq!(id, "orchard-session");
            Some(Arc::new(Stream {
                page: page.clone(),
                frame: Mutex::new(Some(fs::read(&file).expect("synthetic rail").into())),
            }))
        }))
    }
    fn computer(
        &self,
        id: &str,
        request: Option<ComputerRequest>,
    ) -> Result<ComputerState, String> {
        assert_eq!(id, "ada");
        let mut state = self.browser.lock().expect("fixture browser");
        if let Some(request) = request {
            self.commands
                .lock()
                .expect("fixture browser commands")
                .push(request);
            match request {
                ComputerRequest::Open => state.session_id = Some("orchard-session".into()),
                ComputerRequest::Close => state.session_id = None,
                ComputerRequest::TakeControl => state.control = Driver::Owner,
                ComputerRequest::OpenWindow => state.headed = true,
                ComputerRequest::HandBack => {
                    state.control = Driver::Bruh;
                    state.headed = false;
                }
            }
        }
        Ok(state.clone())
    }
    fn trusted(&self, project: &str) -> bool {
        self.root == Path::new(project)
    }
    fn models(&self, project: &str) -> Result<WriterCatalog, String> {
        assert!(project.is_empty() || self.trusted(project));
        Ok(WriterCatalog::saved_model_metadata())
    }
    fn runs(&self, _agent: &str) -> Result<Vec<ReactiveRun>, String> {
        Ok(vec![])
    }
    fn snapshot(&self) -> Result<ReactiveSnapshot, String> {
        Ok(self.saved.lock().expect("synthetic store lock").clone())
    }
    fn change(&self, command: ReactiveCommand) -> Result<ReactiveSnapshot, String> {
        if let ReactiveCommand::CreateBruh {
            agent,
            look,
            access,
            ..
        } = command
        {
            let mut saved = self.saved.lock().expect("creation");
            assert!(saved.agents.is_empty() && saved.bruhs.is_empty());
            assert_eq!(agent.name, "Scout");
            assert_eq!(agent.instructions, "Review the orchard notes.");
            assert!(agent.project_path.is_empty());
            assert_eq!(access, bruhs_models::crew::BruhAccess::default());
            assert_eq!(look.look, bruhs_models::crew::Look::Right);
            assert_eq!(look.face, bruhs_models::crew::BruhColor::ALL[2]);
            assert_eq!(look.mouth, bruhs_models::crew::MouthColor::ALL[3]);
            saved.bruhs.push(serde_json::from_value(serde_json::json!({"agent_id":agent.id,"name":agent.name,"look":look,"access":access,"status":"asleep"})).expect("created bruh"));
            saved.agents.push(agent);
            return Ok(saved.clone());
        }
        let ReactiveCommand::SaveScheduledTask {
            automation,
            enabled: false,
            signing_secret: None,
            destination: None,
        } = command
        else {
            panic!("unexpected service change")
        };
        let mut saved = self.saved.lock().expect("synthetic store lock");
        assert_eq!(automation.agent, saved.agents[0]);
        assert_eq!(automation.subscription.agent_id, "ada");
        assert!(!automation.subscription.enabled && !automation.subscription.auto_run);
        assert_eq!(automation.subscription.instructions, "Check for frost.");
        assert!(saved.subscriptions.is_empty());
        saved.subscriptions.push(automation.subscription);
        saved.sources.push(automation.source);
        Ok(saved.clone())
    }
    fn room_messages(
        &self,
        room: &str,
        _: Option<&str>,
    ) -> Result<Vec<bruhs_models::crew::room::RoomMessage>, String> {
        assert_eq!(room, "orchard");
        Ok(vec![serde_json::from_value(serde_json::json!({"id":"note","room_id":"orchard","seq":1,"author":{"type":"bruh","agent_id":"sol"},"text":"The first harvest is scheduled for Friday.","created_at":1})).expect("room note")])
    }
}

#[derive(Debug, Clone, Copy)]
enum Step {
    Chat,
    Narrow,
    Restore,
    Crew,
    Settings,
    SettingsNarrow,
    ProfileReview,
    Plugin,
    PluginSaved,
    PluginNarrow,
    PluginRestore,
    Room,
    Workflows,
    Returned,
    Routines,
    Editor,
    Saved,
    Reloaded,
    Browser(usize),
    NarrowBrowser,
    WideBrowser,
    Empty,
    EmptyNarrow,
    EmptyRestored,
    Create,
    CreateNarrow,
    CreateRestore,
    Compact,
    ConfirmCreate,
    Created,
}
fn advance(step: Step, directory: &Path, host: &Host) -> Option<Step> {
    let window = test_window();
    let window = &*window;
    let ready = match step {
        Step::Chat => "draft",
        Step::Settings
        | Step::SettingsNarrow
        | Step::ProfileReview
        | Step::Plugin
        | Step::PluginSaved
        | Step::PluginNarrow
        | Step::PluginRestore => "crew-effort",
        Step::Empty | Step::EmptyNarrow | Step::EmptyRestored => "crew-empty",
        Step::Create
        | Step::CreateNarrow
        | Step::CreateRestore
        | Step::Compact
        | Step::ConfirmCreate => "crew-folder",
        Step::Created => "crew-write",
        Step::Browser(_) | Step::NarrowBrowser | Step::WideBrowser => "crew-computer-status",
        Step::Workflows => "automation-reload",
        Step::Routines => "automation-new",
        Step::Editor => "automation-model",
        Step::Saved => "automation-detail",
        _ => "crew-write",
    };
    if find_control(window, ready).is_none() || find_control(window, "crew-loading").is_some() {
        return Some(step);
    }
    let field = |key| {
        control(window, key)
            .downcast::<NSTextView>()
            .expect("Crew text")
    };
    let measure_press = |key: &'static str| {
        let start = Instant::now();
        press(window, key);
        window
            .contentView()
            .expect("Crew content")
            .displayIfNeeded();
        eprintln!(
            "Crew input through display {key} {} us",
            start.elapsed().as_micros()
        );
    };
    let esc = || send_key(window, "\u{1b}", 53, Mod::empty());
    match step {
        Step::Chat => {
            let chat = draft(window);
            assert!(window.makeFirstResponder(Some(&chat)));
            replace(&chat, DRAFT);
            assert!(shortcut(window, "b", 11, true));
            Some(Step::Narrow)
        }
        Step::Narrow => {
            window.setContentSize(objc2_foundation::NSSize::new(680., 720.));
            Some(Step::Restore)
        }
        Step::Restore => {
            capture(window, directory, "narrow");
            let job = control(window, "crew-job-line")
                .downcast::<NSTextField>()
                .expect("Crew instructions");
            assert_eq!(
                job.lineBreakMode(),
                objc2_app_kit::NSLineBreakMode::ByTruncatingTail
            );
            assert!(job.stringValue().to_string().ends_with("steps."));
            for (key, minimum) in [
                ("crew-edit", 78.),
                ("crew-memory", 95.),
                ("crew-routines", 80.),
            ] {
                let tab = control(window, key);
                assert!(
                    tab.bounds().size.width >= minimum,
                    "{key} clipped at {:?}",
                    tab.bounds()
                );
            }
            let message = field("crew-write");
            let scroll = message.enclosingScrollView().expect("message scroller");
            let editor = scroll.convertRect_toView(scroll.bounds(), None);
            let send = control(window, "crew-send");
            let send = send.convertRect_toView(send.bounds(), None);
            assert!((send.origin.y - editor.origin.y).abs() < 1.);
            assert!(send.origin.x >= editor.origin.x + editor.size.width);
            assert!(send.origin.x + send.size.width <= 680.);
            window.setContentSize(objc2_foundation::NSSize::new(1280., 820.));
            Some(Step::Crew)
        }
        Step::Crew => {
            let list = control(window, "crew-list")
                .downcast::<NSTableView>()
                .expect("Crew list");
            assert!(
                window.firstResponder().as_deref() == Some(&*list),
                "Crew shortcut should focus the list"
            );
            assert_eq!(list.selectedRow(), 0);
            let ada = row_name(&list, 0);
            let sol = row_name(&list, 1);
            assert!(
                ada.contains("Ada") && ada.contains("Wakes") && ada.contains("137 unread"),
                "{ada}"
            );
            assert!(sol.contains("Sol") && sol.contains("Paused"), "{sol}");
            let step = list.rectOfRow(1).origin.y - list.rectOfRow(0).origin.y;
            eprintln!("Crew row spacing {step}, labels {ada} / {sol}");
            assert!((step - 34.).abs() < 0.5);
            let face = control(window, "crew-face")
                .downcast::<objc2_app_kit::NSImageView>()
                .expect("Crew portrait");
            assert_eq!(face.image().expect("a rendered portrait").size().width, 48.);
            assert!(NSAccessibility::accessibilityLabel(&*face)
                .expect("accessible portrait")
                .to_string()
                .contains("Ada"));
            let message = field("crew-write");
            let scroll = message.enclosingScrollView().expect("message scroller");
            let editor = scroll.convertRect_toView(scroll.bounds(), None);
            let send = control(window, "crew-send");
            let send = send.convertRect_toView(send.bounds(), None);
            eprintln!("Crew message {editor:?} send {send:?}");
            capture(window, directory, "rail");
            assert_eq!(editor.size.height, 56.);
            assert!((send.origin.x + send.size.width - editor.origin.x - 720.).abs() < 1.);
            assert!((send.origin.y - editor.origin.y).abs() < 1.);
            assert!(row_name(&list, 2).contains("Harvest"));
            for index in 0..3 {
                let cell = list
                    .viewAtColumn_row_makeIfNecessary(0, index, true)
                    .expect("visible Crew row");
                for view in cell.subviews().iter() {
                    if let Some(label) = view.downcast_ref::<NSTextField>() {
                        let actual = label.frame().size.width;
                        let needed = label.intrinsicContentSize().width;
                        eprintln!(
                            "Crew text {} available {actual} needed {needed}",
                            label.stringValue()
                        );
                        assert!(
                            actual >= needed - 1.,
                            "truncated Crew row {}",
                            label.stringValue()
                        );
                    }
                }
            }
            let editor = field("crew-write");
            assert_eq!(
                NSAccessibility::accessibilityLabel(&*editor)
                    .expect("accessible composer")
                    .to_string(),
                "Message this bruh"
            );
            assert!(window.makeFirstResponder(Some(&editor)));
            replace(&editor, MESSAGE);
            capture(window, directory, "bruh");
            measure_press("crew-edit");
            Some(Step::Settings)
        }
        Step::Settings => {
            let name = control(window, "crew-name");
            assert!(find_control(window, "crew-write").is_none());
            assert!(name.visibleRect().size.height >= 30.);
            assert!(control(window, "crew-edit").visibleRect().size.height >= 24.);
            capture(window, directory, "settings");
            assert!(find_control(window, "crew-folder").is_none());
            let effort = control(window, "crew-effort");
            assert_eq!(
                NSAccessibility::accessibilityLabel(&*effort)
                    .expect("accessible effort")
                    .to_string(),
                "Effort, Default"
            );
            window.setContentSize(objc2_foundation::NSSize::new(680., 720.));
            Some(Step::SettingsNarrow)
        }
        Step::SettingsNarrow => {
            capture(window, directory, "settings-narrow");
            measure_press("crew-model");
            let models = control(window, "crew-model-list")
                .downcast::<NSTableView>()
                .expect("model list");
            assert!(models.numberOfRows() > 1);
            assert!(window.firstResponder().as_deref() == Some(&*models));
            capture(window, directory, "settings-models");
            esc();
            assert!(find_control(window, "crew-model-list").is_none());
            measure_press("crew-effort");
            let list = control(window, "crew-effort-list")
                .downcast::<NSTableView>()
                .expect("effort list");
            assert_eq!(list.numberOfRows(), 6);
            assert!(window.firstResponder().as_deref() == Some(&*list));
            capture(window, directory, "settings-effort");
            assert_eq!(list.selectedRow(), 0);
            for _ in 0..3 {
                send_key(window, "\u{f701}", 125, Mod::empty());
            }
            assert_eq!(list.selectedRow(), 3);
            enter(window);
            assert!(find_control(window, "crew-effort-list").is_none());
            measure_press("crew-effort");
            let reopened = control(window, "crew-effort-list")
                .downcast::<NSTableView>()
                .expect("current effort");
            assert_eq!(reopened.selectedRow(), 3);
            esc();
            assert!(find_control(window, "crew-effort-list").is_none());
            window.setContentSize(objc2_foundation::NSSize::new(1280., 820.));
            Some(Step::ProfileReview)
        }
        Step::ProfileReview => {
            let computer = control(window, "crew-profile-computer");
            computer.scrollRectToVisible(computer.bounds());
            assert!(computer.visibleRect().size.height >= 18.);
            capture(window, directory, "settings-access");
            let Some(vault) = find_control(window, "crew-vault") else {
                return Some(step);
            };
            let list = vault.downcast::<NSTableView>().expect("Vault switches");
            grants::review(window, directory, &list);
            Some(Step::Plugin)
        }
        Step::Plugin => {
            let Some(list) = find_control(window, "crew-plugins") else {
                return Some(step);
            };
            grants::toggle_plugin(
                window,
                directory,
                &list.downcast::<NSTableView>().expect("accounts"),
            );
            Some(Step::PluginSaved)
        }
        Step::PluginSaved => {
            if find_control(window, "crew-plugins-pending").is_some() {
                return Some(step);
            }
            grants::assert_plugin(window, directory, host);
            window.setContentSize(objc2_foundation::NSSize::new(680., 720.));
            Some(Step::PluginNarrow)
        }
        Step::PluginNarrow => {
            grants::compact(window, directory);
            window.setContentSize(objc2_foundation::NSSize::new(1280., 820.));
            Some(Step::PluginRestore)
        }
        Step::PluginRestore => {
            let review = control(window, "crew-review");
            review.scrollRectToVisible(review.bounds());
            assert!(review.visibleRect().size.height >= 30.);
            let swatch = control(window, "crew-color-2");
            assert!(swatch.visibleRect().size.height >= 26.);
            measure_press("crew-color-2");
            capture(window, directory, "settings-face");
            measure_press("crew-review");
            let text = field("crew-review-text").string().to_string();
            assert!(text.contains(bruhs_models::crew::BruhColor::ALL[2].label()));
            assert!(text.contains("Effort · high"));
            assert!(text.contains("Grant · Deploy") && !text.contains("Hidden"));
            capture(window, directory, "settings-review");
            esc();
            esc();
            press(window, "crew-discard");
            assert_eq!(field("crew-write").string().to_string(), MESSAGE);
            press(window, "crew-resume-all");
            let review = field("crew-review-text").string().to_string();
            assert!(review.contains("Sol") && !review.contains("Ada"));
            capture(window, directory, "resume-review");
            esc();
            assert_eq!(field("crew-write").string().to_string(), MESSAGE);
            press(window, "crew-send");
            assert!(field("crew-review-text")
                .string()
                .to_string()
                .contains(MESSAGE));
            esc();
            assert_eq!(field("crew-write").string().to_string(), MESSAGE);
            press(window, "crew-memory");
            assert!(field("crew-transcript")
                .string()
                .to_string()
                .contains(bruhs_models::imports::MEMORY_CHANGED));
            capture(window, directory, "memory");
            press(window, "crew-approve");
            capture(window, directory, "decision");
            esc();
            press(window, "crew-access");
            assert!(field("crew-transcript")
                .string()
                .to_string()
                .contains("Ask first"));
            capture(window, directory, "access");
            press(window, "crew-full");
            assert!(field("crew-review-text")
                .string()
                .to_string()
                .contains("Full access"));
            assert!(window.firstResponder().as_deref() == Some(&*control(window, "crew-cancel")));
            capture(window, directory, "access-review");
            esc();
            assert!(window.firstResponder().as_deref() == Some(&*control(window, "crew-access")));
            press(window, "crew-computer");
            assert!(field("crew-review-text")
                .string()
                .to_string()
                .contains("Computer · On"));
            capture(window, directory, "computer-review");
            esc();
            press(window, "crew-conversation");
            assert_eq!(field("crew-write").string().to_string(), MESSAGE);
            let list = control(window, "crew-list")
                .downcast::<NSTableView>()
                .expect("Crew list");
            assert!(window.makeFirstResponder(Some(&list)));
            for _ in 0..2 {
                send_key(window, "\u{f701}", 125, Mod::empty());
            }
            enter(window);
            Some(Step::Room)
        }
        Step::Room => {
            let transcript = field("crew-transcript").string().to_string();
            assert!(transcript.contains("scheduled for Friday"), "{transcript}");
            let editor = field("crew-write");
            assert!(window.makeFirstResponder(Some(&editor)));
            replace(&editor, "@");
            let mentions = control(window, "crew-mentions")
                .downcast::<NSTableView>()
                .expect("room members");
            assert!(row_name(&mentions, 1).contains("Sol"));
            capture(window, directory, "mentions");
            send_key(window, "\u{f701}", 125, Mod::empty());
            assert!(window.firstResponder().as_deref() == Some(&*editor));
            enter(window);
            let editor = field("crew-write");
            assert_eq!(editor.string().to_string(), "@Sol ");
            assert!(window.firstResponder().as_deref() == Some(&*editor));
            replace(&editor, "@Sol Please check the forecast.");
            capture(window, directory, "room");
            press(window, "crew-send");
            let summary = field("crew-review-text").string().to_string();
            assert!(summary.contains("Hand work to Sol"), "{summary}");
            esc();
            measure_press("crew-edit");
            capture(window, directory, "room-settings");
            press(window, "crew-delete-room");
            assert!(field("crew-review-text")
                .string()
                .to_string()
                .contains("unsent draft"));
            capture(window, directory, "delete-room");
            esc();
            assert!(
                window.firstResponder().as_deref() == Some(&*control(window, "crew-delete-room"))
            );
            esc();
            assert_eq!(
                field("crew-write").string().to_string(),
                "@Sol Please check the forecast."
            );
            assert!(shortcut(window, "b", 11, true));
            let rail = control(window, "crew-list")
                .downcast::<NSTableView>()
                .expect("room rail");
            assert!(window.firstResponder().as_deref() == Some(&*rail));
            assert_eq!(rail.selectedRow(), 0);
            assert!(field("crew-transcript")
                .string()
                .to_string()
                .contains("scheduled for Friday"));
            capture(window, directory, "room-focus");
            press(window, "agents-workflows");
            Some(Step::Workflows)
        }
        Step::Workflows => {
            if find_control(window, "automation-loading").is_some() {
                return Some(step);
            }
            capture(window, directory, "workflows");
            press(window, "agents-crew");
            Some(Step::Returned)
        }
        Step::Returned => {
            assert_eq!(field("crew-write").string().to_string(), MESSAGE);
            capture(window, directory, "returned");
            press(window, "crew-routines");
            Some(Step::Routines)
        }
        Step::Routines => {
            capture(window, directory, "routines");
            press(window, "automation-new");
            Some(Step::Editor)
        }
        Step::Editor => {
            type_field(window, "automation-title", "Task title", "Orchard check");
            let prompt = field("automation-prompt");
            assert!(window.makeFirstResponder(Some(&prompt)));
            replace(&prompt, "Check for frost.");
            capture(window, directory, "routine-editor");
            press(window, "automation-review");
            let review = field("automation-review-detail").string().to_string();
            assert!(review.contains("Check for frost.") && review.contains("Orchard check"));
            capture(window, directory, "routine-review");
            press(window, "automation-confirm");
            Some(Step::Saved)
        }
        Step::Saved => {
            assert!(field("automation-detail")
                .string()
                .to_string()
                .contains("Check for frost."));
            capture(window, directory, "routine-saved");
            press(window, "crew-conversation");
            assert_eq!(field("crew-write").string().to_string(), MESSAGE);
            press(window, "crew-computer-tab");
            assert!(find_control(window, "crew-computer-open").is_none());
            capture(window, directory, "computer-off");
            press(window, "crew-conversation");
            host.saved.lock().expect("crew fixture").bruhs[0].computer = true;
            press(window, "crew-refresh");
            Some(Step::Reloaded)
        }
        Step::Reloaded => {
            assert_eq!(field("crew-write").string().to_string(), MESSAGE);
            press(window, "crew-computer-tab");
            Some(Step::Browser(0))
        }
        Step::NarrowBrowser => {
            capture(window, directory, "computer-narrow");
            for key in [
                "crew-computer-view",
                "crew-computer-hint",
                "crew-computer-take",
                "crew-computer-close",
            ] {
                let control = control(window, key);
                assert!(
                    control.visibleRect().size.height >= control.bounds().size.height - 1.,
                    "{key} clipped at 680 points"
                );
            }
            window.setContentSize(objc2_foundation::NSSize::new(1280., 820.));
            Some(Step::WideBrowser)
        }
        Step::WideBrowser => {
            press(window, "crew-computer-take");
            Some(Step::Browser(2))
        }
        Step::Browser(i) => {
            let steps = [
                (
                    "crew-computer-open",
                    "computer-closed",
                    ComputerRequest::Open,
                ),
                (
                    "crew-computer-take",
                    "computer-running",
                    ComputerRequest::TakeControl,
                ),
                (
                    "crew-computer-window",
                    "computer-owner",
                    ComputerRequest::OpenWindow,
                ),
                (
                    "crew-computer-return",
                    "computer-window",
                    ComputerRequest::HandBack,
                ),
                (
                    "crew-computer-close",
                    "computer-returned",
                    ComputerRequest::Close,
                ),
            ];
            let check = control(window, "crew-computer-refresh");
            if !check
                .downcast_ref::<objc2_app_kit::NSButton>()
                .expect("check browser status")
                .isEnabled()
            {
                return Some(step);
            }
            let live = find_control(window, "crew-computer-view");
            if matches!(i, 1 | 2 | 4) && live.is_none() {
                return Some(step);
            }
            assert_eq!(live.is_some(), matches!(i, 1 | 2 | 4));
            assert_eq!(find_control(window, "crew-page-go").is_some(), i == 2);
            if let Some(view) = live {
                assert_eq!(
                    *host.page.received.lock().expect("acks"),
                    if i == 4 { 2 } else { 1 }
                );
                assert!(window.makeFirstResponder(Some(&view)));
                send_key(window, "a", 0, Mod::empty());
                if i == 2 {
                    send_key(window, "\u{f709}", 97, Mod::empty());
                    assert!(
                        control(window, "crew-computer-address")
                            .downcast_ref::<NSTextField>()
                            .expect("address")
                            .currentEditor()
                            .is_some(),
                        "F6 leaves the live view"
                    );
                    press(window, "crew-page-reload");
                    assert!(
                        window.makeFirstResponder(Some(&control(window, "crew-computer-address")))
                    );
                    type_field(
                        window,
                        "crew-computer-address",
                        "Address",
                        "https://orchard.test",
                    );
                    press(window, "crew-page-go");
                }
                let events = host.page.sent.lock().expect("input").clone();
                assert_eq!(events.len(), if i == 1 { 0 } else { 4 }, "{events:?}");
                if i > 1 {
                    assert!(matches!(&events[0],ComputerInput::Key{key,..} if key=="a"));
                    assert!(
                        matches!(&events[3],ComputerInput::Navigate{url} if url=="https://orchard.test")
                    );
                }
            }
            let commands = host.commands.lock().expect("fixture commands").clone();
            assert_eq!(commands, steps[..i].iter().map(|v| v.2).collect::<Vec<_>>());
            if let Some(&(key, image, _)) = steps.get(i) {
                let button = control(window, key);
                assert!(NSAccessibility::accessibilityLabel(&*button)
                    .is_some_and(|name| name.length() > 0));
                capture(window, directory, image);
                if matches!(i, 1..=4) {
                    let hint = control(window, "crew-computer-hint");
                    assert!(
                        hint.visibleRect().size.height >= hint.bounds().size.height - 1.,
                        "clipped hint for {image}"
                    );
                }
                if i == 1 {
                    window.setContentSize(objc2_foundation::NSSize::new(680., 720.));
                    return Some(Step::NarrowBrowser);
                }
                press(window, key);
                return Some(Step::Browser(i + 1));
            }
            assert!(find_control(window, "crew-computer-open").is_some());
            assert!(find_control(window, "crew-computer-close").is_none());
            press(window, "crew-conversation");
            assert_eq!(field("crew-write").string().to_string(), MESSAGE);
            press(window, "crew-chat");
            assert_eq!(draft(window).string().to_string(), DRAFT);
            *host.saved.lock().expect("reset synthetic Crew") = ReactiveSnapshot {
                protocol: bruhs_models::crew::CREW_PROTOCOL,
                ..Default::default()
            };
            assert!(shortcut(window, "b", 11, true));
            Some(Step::Empty)
        }
        Step::Empty => {
            capture(window, directory, "empty");
            for (key, enabled) in [("crew-welcome-bruh", true), ("crew-welcome-room", false)] {
                let button = control(window, key)
                    .downcast::<objc2_app_kit::NSButton>()
                    .expect("welcome button");
                assert_eq!(button.isEnabled(), enabled);
                assert!(
                    button.bounds().size.width >= 85. && button.visibleRect().size.height >= 30.
                );
                assert!(
                    NSAccessibility::accessibilityLabel(&*button)
                        .expect("welcome action label")
                        .length()
                        > 0
                );
            }
            window.setContentSize(objc2_foundation::NSSize::new(680., 720.));
            Some(Step::EmptyNarrow)
        }
        Step::EmptyNarrow => {
            capture(window, directory, "empty-narrow");
            window.setContentSize(objc2_foundation::NSSize::new(1280., 820.));
            Some(Step::EmptyRestored)
        }
        Step::EmptyRestored => {
            measure_press("crew-welcome-bruh");
            Some(Step::Create)
        }
        Step::Create => {
            if !control(window, "crew-review")
                .downcast_ref::<objc2_app_kit::NSButton>()
                .expect("review")
                .isEnabled()
            {
                return Some(step);
            }
            let folder = control(window, "crew-folder")
                .downcast::<NSTextField>()
                .expect("working folder");
            assert!(folder.stringValue().length() == 0);
            assert_eq!(
                NSAccessibility::accessibilityLabel(&*folder)
                    .expect("folder label")
                    .to_string(),
                "Working folder"
            );
            capture(window, directory, "create");
            let palette = |prefix: &str, i: usize, rgb: u32| {
                let [_, r, g, b] = rgb.to_be_bytes();
                super::appearance::check_swatch(window, &format!("{prefix}-{i}"), [r, g, b]);
            };
            for (i, color) in bruhs_models::crew::BruhColor::ALL.into_iter().enumerate() {
                palette("crew-color", i, color.rgb());
            }
            for (i, color) in bruhs_models::crew::MouthColor::ALL.into_iter().enumerate() {
                palette("crew-mouth", i, color.rgb());
            }
            window.setContentSize(objc2_foundation::NSSize::new(680., 720.));
            Some(Step::CreateNarrow)
        }
        Step::CreateNarrow => {
            capture(window, directory, "create-narrow");
            window.setContentSize(objc2_foundation::NSSize::new(1280., 820.));
            Some(Step::CreateRestore)
        }
        Step::CreateRestore => {
            type_field(window, "crew-name", "Name", "Scout");
            let job = field("crew-job");
            assert!(window.makeFirstResponder(Some(&job)));
            replace(&job, "Review the orchard notes.");
            press(window, "crew-role");
            capture(window, directory, "role");
            esc();
            assert!(find_control(window, "crew-role-list").is_none());
            for key in ["crew-look-right", "crew-color-2", "crew-mouth-3"] {
                let swatch = control(window, key);
                assert!(NSAccessibility::accessibilityLabel(&*swatch)
                    .is_some_and(|label| label.length() > 0));
                press(window, key);
            }
            capture(window, directory, "create-ready");
            window.setContentSize(objc2_foundation::NSSize::new(680., 420.));
            Some(Step::Compact)
        }
        Step::Compact => {
            for key in ["crew-review", "crew-cancel"] {
                let btn = control(window, key);
                assert!(btn.visibleRect().size.height >= btn.bounds().size.height - 1.);
            }
            capture(window, directory, "create-short");
            window.setContentSize(objc2_foundation::NSSize::new(1280., 820.));
            Some(Step::ConfirmCreate)
        }
        Step::ConfirmCreate => {
            measure_press("crew-review");
            let text = field("crew-review-text").string().to_string();
            assert!(text.contains("Private folder") && text.contains("Read only"));
            capture(window, directory, "create-review");
            assert!(host.saved.lock().expect("fixture").agents.is_empty());
            press(window, "crew-confirm");
            Some(Step::Created)
        }
        Step::Created => {
            capture(window, directory, "created");
            assert_eq!(host.saved.lock().expect("fixture").agents.len(), 1);
            press(window, "crew-chat");
            assert_eq!(draft(window).string().to_string(), DRAFT);
            None
        }
    }
}
fn drive(
    root: bruhs_os::temp::TempDir,
    directory: PathBuf,
    host: Host,
    step: Step,
    deadline: Instant,
) {
    let result = std::panic::catch_unwind(|| {
        assert!(Instant::now() < deadline, "Crew check stalled at {step:?}");
        advance(step, &directory, &host)
    });
    if let Ok(Some(next)) = result {
        let delay = DispatchTime::try_from(Duration::from_millis(80)).expect("driver delay");
        DispatchQueue::main()
            .after(delay, move || drive(root, directory, host, next, deadline))
            .expect("schedule check");
        return;
    }
    drop(root);
    if result.is_ok() {
        println!("AppKit Crew and Rooms passed");
    }
    std::process::exit(i32::from(result.is_err()));
}

pub(super) fn run(directory: PathBuf) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let project = root.path().join("Orchard");
    fs::create_dir(&project)?;
    fs::create_dir_all(&directory)?;
    let mut state = fixture();
    state.agents[0].project_path = project.canonicalize()?.display().to_string();
    let host = Host {
        page: Arc::default(),
        frame: directory.join("rail.png"),
        root: project.canonicalize()?,
        saved: Arc::new(Mutex::new(state)),
        browser: Arc::new(Mutex::new(ComputerState {
            agent_id: "ada".into(),
            ..Default::default()
        })),
        commands: Arc::default(),
    };
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_desktop_workspace(root.path().join("desktop.json"))
        .with_automations(host.clone());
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
            host,
            Step::Chat,
            Instant::now() + Duration::from_secs(20),
        )
    });
    peel::run("Peel checks", 1280, 820, model)
}
