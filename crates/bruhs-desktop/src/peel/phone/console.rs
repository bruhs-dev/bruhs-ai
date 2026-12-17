use super::*;
use bruhs_mobile_client::client::{FeedError, TerminalDisplay};
use bruhs_models::mobile::{MobileConsole, MobileScopes, TerminalInput};
use bruhs_peel::terminal::{Shell, Status as ShellStatus};
use peel::{DocumentKey, TextBuffer, TextSnapshot};
use std::sync::Arc;

type Client = Arc<HostClient<HttpsTransport>>;
type Feed = mpsc::Receiver<Result<Option<TerminalDisplay>, FeedError>>;

pub(super) struct Synthetic {
    pub(super) console: MobileConsole,
    pub(super) lines: mpsc::UnboundedReceiver<String>,
    pub(super) received: Rc<RefCell<Vec<(Uuid, TerminalInput)>>>,
}

impl Shell for Synthetic {
    fn poll(&mut self, cx: &mut Context<'_>) -> Poll<Result<ShellStatus, String>> {
        match ready!(self.lines.poll_recv(cx)) {
            Some(line) => {
                self.console.text = line;
                Poll::Ready(Ok(ShellStatus::Live))
            }
            None => Poll::Ready(Ok(ShellStatus::Ended)),
        }
    }

    fn input(&mut self, _: DocumentKey) -> Result<(), String> {
        panic!("phone input bypassed session checks")
    }

    fn resize(&mut self, _: u16, _: u16) -> Result<(), String> {
        Ok(())
    }

    fn title(&self) -> String {
        "Private local tab title".into()
    }

    fn screen(&self) -> TextSnapshot {
        let mut buffer = TextBuffer::default();
        buffer.push("Private local scrollback");
        buffer.snapshot()
    }

    fn phone_console(&self) -> Option<MobileConsole> {
        Some(self.console.clone())
    }

    fn phone_input(&mut self, session: Uuid, input: &TerminalInput) -> Result<(), String> {
        if self.console.session != session || !input.valid() {
            return Err("Session changed or input invalid".into());
        }
        self.received.borrow_mut().push((session, input.clone()));
        Ok(())
    }
}

async fn pair(ui: &mut Session<impl App>, name: &str, terminal: bool, control: bool) -> Client {
    let clipboard = Rc::new(RefCell::new(String::new()));
    ui.set_clipboard_writer({
        let clipboard = clipboard.clone();
        move |value| {
            value.clone_into(&mut clipboard.borrow_mut());
            true
        }
    });
    wait(ui, |ui| ui.node("sharing-pair").is_some()).await;
    let mut scopes = MobileScopes::from([MobileScope::Read]);
    if terminal {
        scopes.insert(MobileScope::Terminal);
        assert!(ui.input("sharing-pair-terminal", Input::Activate));
        assert!(ui.node("sharing-copy").is_none());
        if control {
            scopes.insert(MobileScope::TerminalInput);
            assert!(ui.input("sharing-terminal-input", Input::Activate));
        }
        assert!(ui.input("sharing-terminal-confirm", Input::Activate));
    } else {
        assert!(ui.input("sharing-pair", Input::Activate));
    }
    assert!(ui.input("sharing-copy", Input::Activate));
    let pairing = parse_pairing(&clipboard.borrow(), false).unwrap();
    assert!(pairing.pin.is_some());
    let client = HttpsTransport::new().unwrap();
    let issued = pair_desktop(&client, &pairing, name, false).await.unwrap();
    assert_eq!(issued.device.scopes, scopes);
    wait(ui, |ui| ui.node("sharing-copy").is_none()).await;
    Arc::new(HostClient::new(paired_host(&pairing, issued).unwrap(), client, false).unwrap())
}

fn watch(phone: &Client, control: bool) -> (Feed, JoinHandle<()>) {
    let phone = phone.clone();
    let (tx, rx) = mpsc::channel(4);
    let task = tokio::spawn(async move { phone.watch_terminal(control, tx).await });
    (rx, task)
}

async fn denied(ui: &mut Session<impl App>, phone: &Client, control: bool) {
    let (mut feed, task) = watch(phone, control);
    assert!(matches!(
        request(ui, feed.recv()).await,
        Some(Err(FeedError::Revoked))
    ));
    request(ui, task).await.unwrap();
}

async fn observed(ui: &mut Session<impl App>, monitor: &mut Feed, text: &str) {
    let Some(Ok(Some(TerminalDisplay::Observer(view)))) = request(ui, monitor.recv()).await else {
        panic!("expected only terminal text");
    };
    assert_eq!(view, text);
}

async fn screen(
    ui: &mut Session<impl App>,
    monitor: &mut Feed,
    controller: &mut Feed,
    session: Uuid,
    text: &str,
) {
    observed(ui, monitor, text).await;
    let Some(Ok(Some(TerminalDisplay::Controller(view)))) = request(ui, controller.recv()).await
    else {
        panic!("expected the active console");
    };
    assert_eq!(view.session, session);
    assert_eq!(view.text, text);
}

fn key(sequence: u64, session: Uuid, text: &str) -> MobileCommand {
    command(
        sequence,
        MobileAction::TerminalInput {
            session,
            input: TerminalInput::Text(text.into()),
        },
    )
}

#[tokio::test]
async fn peel_phone_terminal_grants_follow_only_the_active_session_and_replay_input_once() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let received = Rc::new(RefCell::new(Vec::new()));
    let tabs = Rc::new(RefCell::new(Vec::new()));
    let services = local_services().with_terminal({
        let tabs = tabs.clone();
        let received = received.clone();
        move |_| {
            let session = Uuid::new_v4();
            let (tx, lines) = mpsc::unbounded_channel();
            let mut tabs = tabs.borrow_mut();
            tx.send(format!("Tab {}", tabs.len() + 1)).unwrap();
            tabs.push((session, tx));
            Box::new(Synthetic {
                console: MobileConsole {
                    session,
                    text: String::new(),
                },
                lines,
                received: received.clone(),
            })
        }
    });
    let app = chat::desktop_with_files(
        Some(dir.path()),
        Some(dir.path()),
        "codex/test".into(),
        models,
        None,
        services,
        |_| panic!("terminal input started a prompt"),
    )
    .unwrap();
    let mut ui = Session::new(app, 1180., 820.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-sharing", Input::Activate));
    assert!(ui.input("sharing-start", Input::Activate));
    let reader = pair(&mut ui, "Read", false, false).await;
    let monitor = pair(&mut ui, "Monitor", true, false).await;
    let writer = pair(&mut ui, "Writer", true, true).await;
    assert!(ui.dismiss_dialog());
    assert!(tabs.borrow().is_empty());
    assert!(ui.input("terminal-toggle", Input::Activate));
    ui.poll_local(|| {});
    let (first, one) = tabs.borrow()[0].clone();

    denied(&mut ui, &reader, false).await;
    denied(&mut ui, &reader, true).await;
    denied(&mut ui, &monitor, true).await;
    let (mut observer, observing) = watch(&monitor, false);
    let (mut controller, controlling) = watch(&writer, true);
    screen(&mut ui, &mut observer, &mut controller, first, "Tab 1").await;

    for client in [&reader, &monitor] {
        let sequence = client.session().await.unwrap().next_sequence;
        assert!(
            request(&mut ui, client.command(&key(sequence, first, "forbidden")))
                .await
                .is_err()
        );
    }
    let seq = writer.session().await.unwrap().next_sequence;
    assert!(request(&mut ui, writer.command(&key(seq, first, "bad\n")))
        .await
        .is_err());
    assert!(received.borrow().is_empty());
    let valid = key(seq, first, "hello 🍊");
    let receipt = request(&mut ui, writer.command(&valid)).await.unwrap();
    assert_eq!(
        receipt.outcome,
        MobileCommandOutcome::Accepted { queued: true }
    );
    assert_eq!(
        request(&mut ui, writer.command(&valid)).await.unwrap(),
        receipt
    );
    assert_eq!(
        *received.borrow(),
        [(first, TerminalInput::Text("hello 🍊".into()))]
    );

    assert!(ui.input("terminal-new", Input::Activate));
    ui.poll_local(|| {});
    let (second, two) = tabs.borrow()[1].clone();
    screen(&mut ui, &mut observer, &mut controller, second, "Tab 2").await;
    one.send("Only on first".into()).unwrap();
    two.send("Only on second".into()).unwrap();
    screen(
        &mut ui,
        &mut observer,
        &mut controller,
        second,
        "Only on second",
    )
    .await;
    let stale = key(seq + 1, first, "stale");
    let rejection = request(&mut ui, writer.command(&stale)).await.unwrap();
    assert!(matches!(
        rejection.outcome,
        MobileCommandOutcome::Rejected { .. }
    ));
    assert_eq!(received.borrow().len(), 1);

    writer.disconnect().await.unwrap();
    assert!(matches!(
        request(&mut ui, controller.recv()).await,
        Some(Err(FeedError::Revoked))
    ));
    request(&mut ui, controlling).await.unwrap();
    assert!(
        request(&mut ui, writer.command(&key(seq + 2, second, "revoked")))
            .await
            .is_err()
    );
    assert_eq!(received.borrow().len(), 1);
    assert!(ui.input("terminal-before", Input::Activate));
    observed(&mut ui, &mut observer, "Only on first").await;
    assert!(ui.input("terminal-close", Input::Activate));
    observed(&mut ui, &mut observer, "Only on second").await;
    assert!(ui.input("terminal-close", Input::Activate));
    assert!(matches!(
        request(&mut ui, observer.recv()).await,
        Some(Ok(None))
    ));
    drop(observer);
    request(&mut ui, observing).await.unwrap();
}
