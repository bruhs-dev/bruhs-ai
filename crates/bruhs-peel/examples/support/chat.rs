#[cfg(any(windows, target_os = "linux"))]
pub fn incomplete_login(root: &std::path::Path) -> std::io::Result<impl peel::App> {
    use bruhs_models::logic::cli_login::CliSetupStep;
    use bruhs_peel::chat::{
        desktop_with_files, Account, AccountOperation, AccountStatus, FileStore,
    };
    let account = Account::new(|_, op| {
        std::future::ready(match op {
            AccountOperation::Login => AccountStatus::Ready,
            _ => AccountStatus::Needs(CliSetupStep::SignInIncomplete),
        })
    });
    desktop_with_files(
        None,
        Some(root),
        "codex/fixture".into(),
        |_| panic!("catalog"),
        Some(account),
        bruhs_peel::chat::DesktopServices::new(
            FileStore::new(
                |name, bytes| {
                    if name != "orange.txt" || bytes != b"synthetic attachment" {
                        return Err("unexpected file");
                    }
                    Ok(bruhs_models::logic::attachments::UploadedFile {
                        name: name.into(),
                        path: "fixture-copy".into(),
                    })
                },
                |path| path == "fixture-copy",
            ),
            dictation(),
        )
        .with_shortcuts(voice_shortcuts())
        .with_voice(hold_to_talk()),
        |_| panic!("unexpected submission"),
    )
}

pub fn fixture(with_activity: bool) -> impl peel::App {
    use bruhs_peel::chat::{desktop, Event, Turn};
    use std::task::{Context, Poll};
    struct Answer(std::vec::IntoIter<Event>);
    impl Turn for Answer {
        fn poll_event(&mut self, _: &mut Context<'_>) -> Poll<Event> {
            Poll::Ready(self.0.next().expect("no polling after completion"))
        }
    }
    desktop("Fixture".into(), "codex/fixture".into(), move |request| {
        assert_eq!(request.prompt, "Hi 🍊");
        let mut events = Vec::new();
        if with_activity {
            events.push(Event::Tool(bruhs_models::logic::transcript::ToolCall {
                id: "fixture".into(),
                tool: "Bash".into(),
                input: serde_json::json!({"command":"echo output"}),
                output: Some("expanded 🍊".into()),
                is_error: false,
                text_offset: None,
            }));
        }
        events.extend([Event::Text("**local reply**".into()), Event::Done]);
        Box::new(Answer(events.into_iter()))
    })
}

type Choices = std::sync::Arc<std::sync::Mutex<Vec<(&'static str, bool)>>>;

/// Identical titles and arguments force hosts to use request identity.
pub fn reviews() -> (impl peel::App, Choices) {
    use bruhs_peel::chat::{desktop, Event, Permission, Turn};
    use std::sync::{Arc, Mutex};
    use std::task::Poll;
    struct Pending(std::vec::IntoIter<Event>);
    impl Turn for Pending {
        fn poll_event(&mut self, _: &mut std::task::Context<'_>) -> Poll<Event> {
            self.0.next().map_or(Poll::Pending, Poll::Ready)
        }
    }
    let choices = Arc::new(Mutex::new(Vec::new()));
    let log = choices.clone();
    let model = desktop("Fixture".into(), "claude/fixture".into(), move |_| {
        let requests = ["first", "second"].map(|id| {
            let log = log.clone();
            Event::Permission(Permission::new(
                id.into(),
                "Read",
                &serde_json::json!({"file_path":"fixture.txt","limit":42}),
                move |allow| {
                    log.lock().expect("log").push((id, allow));
                    std::future::ready(true)
                },
            ))
        });
        Box::new(Pending(Vec::from(requests).into_iter()))
    });
    (model, choices)
}

pub type Replies =
    std::sync::Arc<std::sync::Mutex<Vec<bruhs_models::logic::user_question::QuestionReply>>>;

pub fn questions() -> (impl peel::App, Replies) {
    use bruhs_peel::chat::{desktop, Event, Permission, Turn};
    use std::task::Poll;
    struct Waiting(Option<Event>);
    impl Turn for Waiting {
        fn poll_event(&mut self, _: &mut std::task::Context<'_>) -> Poll<Event> {
            self.0.take().map_or(Poll::Pending, Poll::Ready)
        }
    }
    let replies = Replies::default();
    let log = replies.clone();
    let model = desktop("Fixture".into(), "claude/fixture".into(), move |_| {
        let log = log.clone();
        let input = serde_json::json!({"questions":[
            {"header":"Release","question":"Which build should I check?",
             "options":[{"label":"Stable","description":"Current release"},{"label":"Preview"}]},
            {"header":"Coverage","question":"What should I verify?", "allowCustom":false,
             "multiSelect":true,"options":[{"label":"Drafts"},{"label":"Selection"}]}
        ]});
        let ask = Permission::question("first".into(), input, move |reply| {
            log.lock().expect("log").push(reply);
            std::future::ready(true)
        })
        .expect("fixture question")
        .with_question_files(
            bruhs_models::ids::ThreadId::try_from("00000000-0000-4000-8000-000000000001")
                .expect("fixture thread"),
            |_, _| std::future::ready(Err("Unexpected file request".into())),
        );
        Box::new(Waiting(Some(Event::Permission(ask))))
    });
    (model, replies)
}

pub fn verify_answers(replies: &Replies) {
    use bruhs_models::logic::user_question::{QuestionAnswer, QuestionReply};
    assert_eq!(
        *replies.lock().expect("log"),
        [QuestionReply::Answer {
            answers: vec![
                QuestionAnswer {
                    selected: vec![0],
                    text: "Build 🍊".into(),
                    attachments: vec![]
                },
                QuestionAnswer {
                    selected: vec![0, 1],
                    ..Default::default()
                }
            ]
        }]
    );
}

pub fn voice_shortcuts() -> Vec<bruhs_models::logic::keybindings::Keybinding> {
    use bruhs_models::logic::keybindings::{default_keybindings, Keybinding};
    let mut rules = default_keybindings();
    rules.push(Keybinding {
        command: "voice.dictate".into(),
        key: "mod+alt+v".into(),
        when: Some("composerFocus".into()),
    });
    rules
}

/// A deterministic microphone with no access to system permission or sound.
pub fn dictation() -> bruhs_peel::chat::Dictation {
    use bruhs_peel::chat::{Dictation, Recording, Speech};
    use std::task::{Context, Poll, Waker};
    #[derive(Default)]
    struct Mic {
        started: bool,
        stopped: bool,
        previewed: bool,
        cleaning: bool,
        skipped: bool,
        next: Option<Waker>,
    }
    impl Recording for Mic {
        fn stop(&mut self) {
            assert!(self.started && !self.stopped);
            self.stopped = true;
            if let Some(next) = self.next.take() {
                next.wake();
            }
        }
        fn skip_cleanup(&mut self) {
            assert!(self.cleaning && !self.skipped);
            self.skipped = true;
            if let Some(next) = self.next.take() {
                next.wake();
            }
        }
        fn poll(&mut self, cx: &mut Context<'_>) -> Poll<Speech> {
            if self.stopped && (!cfg!(target_os = "macos") || self.skipped) {
                return Poll::Ready(Speech::Text("spoken pear".into()));
            }
            if !self.started {
                self.started = true;
                return Poll::Ready(Speech::Recording);
            }
            if self.stopped && !self.cleaning {
                self.cleaning = true;
                return Poll::Ready(Speech::Cleaning);
            }
            if cfg!(target_os = "macos") && !self.stopped && !self.previewed {
                self.previewed = true;
                return Poll::Ready(Speech::Preview("partial 🍐".into()));
            }
            self.next = Some(cx.waker().clone());
            Poll::Pending
        }
    }
    Dictation::local(|_| Box::<Mic>::default())
}

/// The dictation checks release the shortcut to stop, however briefly it was held.
pub fn hold_to_talk() -> bruhs_peel::chat::VoiceSettings {
    bruhs_peel::chat::VoiceSettings {
        shortcut_mode: bruhs_peel::chat::ShortcutMode::Hold,
        ..Default::default()
    }
}

/// Echo decoded events without launching the user's shell or touching the clipboard.
pub fn terminal(root: &std::path::Path) -> std::io::Result<impl peel::App> {
    use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore};
    let files = FileStore::new(|_, _| panic!("unexpected upload"), |_| false);
    desktop_with_files(
        None,
        Some(root),
        "codex/fixture".into(),
        |_| panic!("catalog"),
        None,
        with_tools(DesktopServices::from(files)),
        |_| panic!("typing in a terminal must not submit"),
    )
}

static EDIT: std::sync::Mutex<Option<std::task::Waker>> = std::sync::Mutex::new(None);
pub const SELECTED_CODE: &str = "keep = 42";
pub fn pending_edit() -> Option<std::task::Waker> {
    EDIT.lock().expect("edit gate").take()
}

/// Same successful historical edit and unrelated working tree on each host.
pub fn turn_diff(root: &std::path::Path) -> std::io::Result<impl peel::App> {
    turn_diff_with(root, std::convert::identity)
}

pub fn turn_diff_with(
    root: &std::path::Path,
    configure: impl FnOnce(bruhs_peel::chat::DesktopServices) -> bruhs_peel::chat::DesktopServices,
) -> std::io::Result<impl peel::App> {
    use bruhs_models::logic::transcript::ToolCall;
    use bruhs_peel::chat::{desktop_with_files, DesktopServices, Event, FileStore, Turn};
    use std::task::{Context, Poll};
    struct Reply(std::vec::IntoIter<Event>, bool);
    impl Turn for Reply {
        fn poll_event(&mut self, cx: &mut Context<'_>) -> Poll<Event> {
            if self.1 && matches!(self.0.as_slice().first(), Some(Event::Output { .. })) {
                self.1 = false;
                *EDIT.lock().expect("edit gate") = Some(cx.waker().clone());
                return Poll::Pending;
            }
            Poll::Ready(self.0.next().expect("no polling after completion"))
        }
    }
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false));
    desktop_with_files(
        None,
        Some(root),
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        with_tools(configure(services)),
        |request| {
            assert_eq!(request.prompt, "Review");
            let input = serde_json::json!({
                "file_path":"demo.rs","old_string":"old","new_string":"historical 🍊"
            });
            let tool = ToolCall {
                id: "a".into(),
                tool: "Edit".into(),
                input,
                output: None,
                text_offset: None,
                is_error: false,
            };
            let events = vec![
                Event::Text("Review 🍊\n\n```rust\nlet keep = 42;\n```\n\nTail".into()),
                Event::Tool(tool),
                Event::Output {
                    id: "a".into(),
                    text: "ok".into(),
                    error: false,
                },
                Event::Text(" Done".into()),
                Event::Done,
            ];
            Box::new(Reply(events.into_iter(), true))
        },
    )
}

pub fn git_patch() -> String {
    include_str!("../../../bruhs-ui/fixtures/review.patch").to_owned()
}

pub fn check_git_review(text: &str) {
    assert_eq!(text, format!(
        "-fn original() {{}}\n+fn changed() {{ /* 🍊 {}THE_LINE_END */ }}\n12 unmodified lines\n fn next() {{\n-    return;\n+    run();\n+    finish();\n }}\n",
        "long_value ".repeat(26)
    ));
}

pub fn with_tools(
    services: bruhs_peel::chat::DesktopServices,
) -> bruhs_peel::chat::DesktopServices {
    use bruhs_peel::terminal::{Shell, Status};
    use peel::DocumentKey;
    use std::task::{Context, Poll};
    struct Echo(peel::TextBuffer);
    impl Shell for Echo {
        fn title(&self) -> String {
            "Echo".into()
        }
        fn screen(&self) -> peel::TextSnapshot {
            self.0.snapshot()
        }
        fn input(&mut self, key: DocumentKey) -> Result<(), String> {
            match key {
                DocumentKey::Text(text) => self.0.push(&text),
                DocumentKey::Key {
                    name,
                    control,
                    shift,
                    alt,
                } => {
                    assert!(!shift && !alt);
                    if control {
                        self.0.push("^");
                    }
                    self.0.push(&format!("<{name}>"));
                }
                DocumentKey::Paste(_) => panic!("unexpected paste"),
            }
            Ok(())
        }
        fn resize(&mut self, cols: u16, rows: u16) -> Result<(), String> {
            assert!(cols > 0 && rows > 0);
            Ok(())
        }
        fn poll(&mut self, _: &mut Context<'_>) -> Poll<Result<Status, String>> {
            Poll::Pending
        }
    }
    struct Tools;
    impl bruhs_peel::panel::Backend for Tools {
        fn editors(&self) -> Vec<&'static bruhs_models::logic::editor::EditorDefinition> {
            vec![bruhs_models::logic::editor::editor_by_id("zed").expect("fixture editor")]
        }
        fn open_editor(
            &self,
            root: &str,
            path: &str,
            line: Option<u32>,
            id: &str,
        ) -> Result<&'static str, String> {
            assert!(!root.is_empty());
            assert_eq!((path, id), ("demo.rs", "zed"));
            Ok(match line {
                None => "fixture turn",
                Some(1) => "fixture Git",
                _ => panic!("wrong editor line {line:?}"),
            })
        }
        fn mentions(&self, _: &str, query: &str) -> Result<Vec<bruhs_peel::panel::Entry>, String> {
            Ok(["src/bin/", "src/café.rs", "src/main.rs"]
                .into_iter()
                .filter(|path| path.starts_with(query))
                .map(|path| bruhs_peel::panel::Entry {
                    name: path.trim_start_matches("src/").into(),
                    path: path.into(),
                    directory: path.ends_with('/'),
                })
                .collect())
        }
        fn read(
            &self,
            _: &str,
            request: bruhs_peel::panel::Read,
        ) -> Result<bruhs_peel::panel::Page, String> {
            use bruhs_peel::panel::{Entry, Page, Read};
            Ok(match request {
                Read::Folder(path) if path.is_empty() => Page::Folder(vec![Entry {
                    name: "demo.rs".into(),
                    path: "demo.rs".into(),
                    directory: false,
                }]),
                Read::File(path) if path == "demo.rs" => Page::Source {
                    body: "fn changed() { /* 🍊 */ }\n".into(),
                    note: String::new(),
                },
                Read::Upload(path) if path == "/fixture/sent.txt" => Page::Source {
                    body: "This is the sent file. 🍊".into(),
                    note: String::new(),
                },
                Read::Upload(path) if path == "/fixture/question.png" => {
                    Page::Image(bruhs_peel::panel::Image {
                        bytes: include_bytes!("../../assets/camera@3x.png")
                            .as_slice()
                            .into(),
                        width: 48,
                        height: 48,
                    })
                }
                Read::Diff { .. } => Page::Diff {
                    body: git_patch(),
                    files: 1,
                    truncated: false,
                },
                _ => panic!("unexpected project read"),
            })
        }
        fn tasks(
            &self,
            after: Option<u64>,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = bruhs_peel::panel::Snapshot>>>
        {
            Box::pin(async move {
                if after.is_some() {
                    std::future::pending::<()>().await;
                }
                bruhs_peel::panel::Snapshot {
                    version: 1,
                    tasks: Vec::new(),
                }
            })
        }
        fn stop(&self, _: &str) -> Result<(), String> {
            panic!("unexpected stop")
        }
        fn dismiss(&self, _: &str) -> Result<(), String> {
            panic!("unexpected dismiss")
        }
    }
    services
        .with_panel(Tools)
        .with_terminal(|_| Box::new(Echo(peel::TextBuffer::default())))
}

#[derive(Default)]
struct MailSignal {
    saved: std::cell::Cell<bool>,
    received: std::cell::Cell<bool>,
    waiter: std::cell::RefCell<Option<std::task::Waker>>,
}

impl MailSignal {
    fn reconnect(&self) {
        self.saved.set(true);
        if let Some(waker) = self.waiter.take() {
            waker.wake();
        }
    }

    async fn next(self: std::rc::Rc<Self>) -> Option<Vec<bruhs_peel::chat::mail::Update>> {
        use bruhs_models::mail::MailStreamEvent;
        use bruhs_peel::chat::mail::Update;
        std::future::poll_fn(move |cx| {
            if self.saved.get() && !self.received.replace(true) {
                return std::task::Poll::Ready(Some(vec![
                    Update::Disconnected,
                    Update::Event(MailStreamEvent::StreamOpened),
                ]));
            }
            self.waiter.replace(Some(cx.waker().clone()));
            std::task::Poll::Pending
        })
        .await
    }
}

#[path = "mail_interruption.rs"]
mod mail_interruption;

pub fn inbox() -> std::io::Result<impl peel::App> {
    use bruhs_models::{
        apps::{AppMailbox, AppsBruh, AppsListing},
        connections::{ConnectionState, ServiceConnection, ServiceProvider},
        crew::CREW_PROTOCOL,
        Calendar, GoogleCalendarSyncState,
    };
    use bruhs_peel::chat::{
        desktop_with_files, DesktopServices, FileStore, InboxData, InboxRequest, InboxService,
    };
    let missed = std::cell::Cell::new(true);
    let failed = std::cell::Cell::new(false);
    let signal = std::rc::Rc::new(MailSignal::default());
    let events = signal.clone();
    let service = InboxService::new(move |request| {
        if let InboxRequest::Compose(r) = &request {
            if let Some(result) = mail_interruption::interrupted_save(&r.operation, &failed) {
                assert_eq!(r.scope.host, "host-a");
                assert_eq!(r.scope.mailbox, "box-a");
                assert_eq!(r.scope.provider, ServiceProvider::Gmail);
                return std::future::ready(result);
            }
            if matches!(&r.operation, bruhs_peel::chat::mail::Operation::Save { .. }) {
                signal.reconnect();
            }
        }
        if let Some(saved) = saved_mail(&request, signal.received.get()) {
            return std::future::ready(saved);
        }
        let mut apps = AppsListing {
            protocol: CREW_PROTOCOL,
            bruhs: ["ash", "cody"]
                .map(|name| AppsBruh {
                    name: name.into(),
                    agent_id: name.into(),
                    look: Default::default(),
                    apps: vec![],
                    mail: vec![],
                    unavailable: None,
                })
                .to_vec(),
            ..Default::default()
        };
        let mut mail = Vec::new();
        if let InboxRequest::SetMailboxAccess {
            mailbox_id,
            agent_id,
            granted,
        } = &request
        {
            assert_eq!(agent_id, "ash");
            assert!(*granted);
            apps.bruhs[0].mail.push(mailbox_id.clone());
            apps.bruhs.reverse();
        }
        let mut accounts = vec![];
        let mut calendars = vec![];
        for id in ["a", "b"] {
            let provider = ServiceProvider::Gmail;
            let address = format!("{id}@example.test");
            let mailbox_id = format!("box-{id}");
            apps.mailboxes.push(AppMailbox {
                provider,
                account: address.clone(),
                mailbox_id: mailbox_id.clone(),
            });
            mail.push(ServiceConnection {
                id: Some(id.into()),
                provider,
                account: Some(address),
                configured: true,
                scopes: vec![],
                state: ConnectionState::Connected,
                mailbox_id: Some(mailbox_id),
            });
            let mut account =
                GoogleCalendarSyncState::connected(Some(format!("{id}@example.test")))
                    .with_account(id);
            match &request {
                InboxRequest::List | InboxRequest::SetMailboxAccess { .. } => {}
                InboxRequest::Pause {
                    account: owner,
                    paused,
                } => {
                    assert_eq!(owner, "b");
                    account.paused = owner == id && *paused;
                }
                _ => panic!("unexpected request"),
            }
            accounts.push(account);
            let mut c = Calendar::new_google(id, id, true);
            c.account = Some(id.into());
            calendars.push(c);
        }
        std::future::ready(InboxData {
            apps: Some(apps),
            mail: Some(mail),
            google: Some((accounts, calendars)),
            ..Default::default()
        })
    })
    .with_mail_events(move || {
        let events = events.clone();
        move || events.clone().next()
    })
    .with_events(move || {
        std::future::ready(missed.take().then(|| bruhs_peel::chat::CalendarUpdates {
            events: Vec::new(),
            unreadable: true,
        }))
    });
    let services =
        DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false)).with_inbox(service);
    desktop_with_files(
        None,
        None,
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        services,
        |_| panic!("unexpected submission"),
    )
}

fn saved_mail(
    request: &bruhs_peel::chat::InboxRequest,
    updated: bool,
) -> Option<bruhs_peel::chat::InboxData> {
    use bruhs_models::{
        connections::{ConnectionState, ServiceConnection, ServiceProvider::Gmail},
        mail::*,
        InboxConversation, InboxMessage, InboxSource,
    };
    use bruhs_peel::chat::{InboxData, InboxRequest};
    use std::sync::Arc;

    let mut data = InboxData::default();
    let record = |id: &str| {
        let (sender, subject, latest) = if id == "first" {
            (
                "Ari",
                "Updated delivery date",
                "The new samples will arrive on Monday.",
            )
        } else {
            (
                "Zoë",
                "Native mail fixture",
                "Newest body <script>not HTML</script>",
            )
        };
        let sent = 1_797_771_600_000;
        let mut conversation = InboxConversation::new(InboxSource::Email, subject, vec![], sent);
        conversation.id = format!("canonical-{id}");
        conversation.receive(InboxMessage::incoming(sender, "Older saved body", sent));
        conversation.receive(InboxMessage::incoming(sender, latest, sent + 3_600_000));
        if updated && id == "second" {
            conversation.receive(InboxMessage::incoming(
                sender,
                "New mail after reconnect",
                sent + 7_200_000,
            ));
        }
        for (index, message) in conversation.messages.iter_mut().enumerate() {
            message.id = format!("saved-{id}-{index}");
        }
        let messages = conversation
            .messages
            .iter()
            .enumerate()
            .map(|(index, message)| MailMessageDetail {
                id: message.id.clone(),
                external_id: format!("{id}-{index}"),
                label_ids: vec!["INBOX".into()],
                envelope: MailEnvelope {
                    subject: subject.into(),
                    from: vec![MailAddress {
                        name: sender.into(),
                        address: format!("{id}@example.test"),
                    }],
                    to: vec![MailAddress {
                        name: String::new(),
                        address: "a@example.test".into(),
                    }],
                    ..Default::default()
                },
                attachments: vec![],
                body_from_html: false,
            })
            .collect();
        ConnectedMailThread {
            conversation,
            connected_mail: ConnectedMailMetadata {
                provider: Gmail,
                mailbox_id: "box-a".into(),
                external_thread_id: id.into(),
                messages,
            },
        }
    };
    match request {
        InboxRequest::Compose(request) => {
            use bruhs_peel::chat::mail as draft;
            assert_eq!(request.scope.host, "host-a");
            assert_eq!(request.scope.mailbox, "box-a");
            assert_eq!(request.scope.provider, Gmail);
            if let Some(recovery) = mail_recovery(&request.operation) {
                if matches!(&request.operation, draft::Operation::Open(id) if id == "interrupted") {
                    data.error = Some("Sending could not be confirmed. Check send status. Nothing will be resent.".into());
                }
                data.compose = Some(Box::new(recovery));
                return Some(data);
            }
            let expected = MailComposeContent {
                to: "second@example.test".into(),
                subject: "Native mail fixture".into(),
                body: "Tuesday works for me.".into(),
                ..Default::default()
            };
            let target = Some(MailReplyTarget {
                external_thread_id: "second".into(),
                message_id: "saved-second-0".into(),
            });
            let (client, review, revision) = match &request.operation {
                draft::Operation::Save {
                    client,
                    reply,
                    content,
                    local: None,
                } => {
                    assert_eq!(content, &expected);
                    assert_eq!(reply, &target);
                    (client, None, 1)
                }
                draft::Operation::Review {
                    client,
                    local: local @ (1 | 2),
                } => {
                    let review = MailSendReview {
                        host_id: "host-a".into(),
                        mailbox_id: "box-a".into(),
                        client_id: client.clone(),
                        draft_id: "draft".into(),
                        revision: local + 1,
                        connection_id: "new-connection".into(),
                        digest: "synthetic".into(),
                        from: MailAddress {
                            name: "Alex".into(),
                            address: "a@example.test".into(),
                        },
                        content: expected.clone(),
                        recipients: expected.validate_send().expect("valid fixture recipients"),
                        files: vec![],
                        message_id: "message".into(),
                        mime_size_bytes: 10,
                        mime_sha256: "synthetic".into(),
                    };
                    (client, Some(review), local + 1)
                }
                _ => panic!("This synthetic probe only saves and previews a reply"),
            };
            data.compose = Some(Box::new(draft::Result {
                draft: Some(draft::Draft {
                    client: client.clone(),
                    local: Some(revision),
                    revision,
                    reply: target,
                    content: expected,
                    dirty: false,
                    consumed: false,
                    pending: false,
                    latest: None,
                }),
                review,
                ..Default::default()
            }));
        }
        InboxRequest::ResolveMail {
            provider: Gmail,
            mailbox,
        } => {
            assert_eq!(mailbox.as_deref(), Some("box-a"));
            data.mail = Some(vec![ServiceConnection {
                id: Some("new-connection".into()),
                provider: Gmail,
                account: None,
                configured: true,
                scopes: vec![],
                state: ConnectionState::Connected,
                mailbox_id: mailbox.clone(),
            }]);
        }
        InboxRequest::SyncSaved {
            host,
            provider: Gmail,
            connection,
            mailbox,
            restart: false,
        } => {
            assert_eq!(host, "host-a");
            assert_eq!(connection, "new-connection");
            assert_eq!(mailbox.as_deref(), Some("box-a"));
            data.synced = Some(MailSyncResult {
                host_id: host.clone(),
                mailbox_id: "box-a".into(),
                revision: 2,
                threads_updated: 2,
                full_scan_complete: true,
                caught_up: true,
            });
        }
        InboxRequest::Mailboxes | InboxRequest::MailCounts => {
            data.mailboxes = Some(Arc::new(MailboxesSnapshot {
                host_id: "host-a".into(),
                mailboxes: vec![MailboxSummary {
                    mailbox_id: "box-a".into(),
                    provider: Gmail,
                    last_connection_id: "a".into(),
                    account_label: "a@example.test".into(),
                    revision: 1,
                    threads: 2,
                    drafts: 0,
                }],
            }));
        }
        InboxRequest::Browse {
            host,
            mailbox,
            page,
            ..
        } => {
            assert_eq!(host, "host-a");
            assert_eq!(mailbox, "box-a");
            assert_eq!(*page, 0);
            data.page = Some(Arc::new(MailThreadsPage {
                host_id: host.clone(),
                mailbox_id: mailbox.clone(),
                page: 0,
                revision: 1,
                total_matches: 2,
                rows: ["first", "second"]
                    .map(|id| {
                        let thread = record(id);
                        let card =
                            connected_mail_card(&thread.conversation, &thread.connected_mail);
                        MailThreadRow {
                            card,
                            external_id: id.into(),
                        }
                    })
                    .to_vec(),
            }));
        }
        InboxRequest::Thread {
            host,
            mailbox,
            external,
        } => {
            assert_eq!(host, "host-a");
            assert_eq!(mailbox, "box-a");
            assert_eq!(external, "second");
            data.thread = Some(Arc::new(record(external)));
        }
        _ => return None,
    }
    Some(data)
}

fn mail_recovery(op: &bruhs_peel::chat::mail::Operation) -> Option<bruhs_peel::chat::mail::Result> {
    use bruhs_models::mail::{MailComposeContent, MailDispatchState as State, MailSendStatus};
    use bruhs_peel::chat::mail::{
        Attachment, Draft, Listing, Operation, PageRow, Recovery, Result,
    };
    let mut outcome = Result::default();
    let (id, state) = match op {
        Operation::List { page: 0, .. } => {
            outcome.drafts = Some(Listing {
                page: 0,
                revision: Some(2),
                more: false,
                rows: ["queued", "uncertain", "interrupted", "attachments"]
                    .into_iter()
                    .map(|id| PageRow {
                        client: id.into(),
                        subject: format!("Delivery update ({id})"),
                        recipients: "second@example.test".into(),
                        pending: id != "attachments",
                        device: true,
                    })
                    .collect(),
            });
            return Some(outcome);
        }
        Operation::Open(client) => (
            client,
            match client.as_str() {
                "queued" => Some(State::Queued),
                "uncertain" => Some(State::Uncertain),
                "attachments" | "interrupted" => None,
                _ => panic!("Unexpected draft"),
            },
        ),
        Operation::Files {
            client,
            local: Some(1),
            change: bruhs_peel::chat::mail::FileChange::Remove(id),
            ..
        } if client == "attachments" => {
            assert_eq!(id, "waiting");
            (client, None)
        }
        Operation::Status { client, local: 1 } if client == "interrupted" => {
            (client, Some(State::Accepted))
        }
        Operation::Recovery {
            client,
            operation,
            kind,
            local: local_revision,
        } => {
            assert_eq!(*local_revision, 1);
            assert_eq!(operation, client);
            (
                client,
                Some(match kind {
                    Recovery::CancelSend if client == "queued" => State::Cancelled,
                    Recovery::CheckSent if client == "uncertain" => State::Accepted,
                    _ => panic!("Wrong recovery action"),
                }),
            )
        }
        _ => return None,
    };
    outcome.files = vec![Attachment {
        uploaded: true,
        id: "local".into(),
        name: "sample.txt".into(),
        size: 12,
    }];
    let waiting = id == "attachments" && matches!(op, Operation::Open(_));
    if waiting {
        outcome.files.push(Attachment {
            id: "waiting".into(),
            uploaded: false,
            size: 1,
            name: "Résumé and supporting notes for the Wednesday planning meeting.txt".into(),
        });
    }
    outcome.draft = Some(Draft {
        client: id.clone(),
        local: Some(if matches!(op, Operation::Files { .. }) {
            2
        } else {
            1
        }),
        revision: 2,
        reply: None,
        content: MailComposeContent {
            to: "second@example.test".into(),
            subject: "Delivery update".into(),
            body: "Tuesday works for me.".into(),
            attachments: vec!["server-file".into()],
            ..Default::default()
        },
        dirty: id == "interrupted" || waiting,
        pending: matches!(state, Some(State::Queued | State::Uncertain))
            || (id == "interrupted" && state.is_none()),
        consumed: state == Some(State::Accepted) && id != "interrupted",
        latest: state.map(|state| MailSendStatus {
            host_id: "host-a".into(),
            mailbox_id: "box-a".into(),
            operation_id: id.clone(),
            draft_id: "draft".into(),
            draft_revision: 2,
            state,
            provider_message_id: None,
            provider_thread_id: None,
            problem: None,
        }),
    });
    Some(outcome)
}
