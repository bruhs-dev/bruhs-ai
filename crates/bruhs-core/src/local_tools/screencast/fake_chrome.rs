//! A page target that answers every command and sends the events a test
//! gives it, logging what each connection sent.

use std::{
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::{net::TcpListener, sync::mpsc, time::Instant};
use tokio_tungstenite::tungstenite::Message;

const CLOSED: &str = "<closed>";

#[derive(Debug, Clone)]
pub struct Call {
    pub at: Instant,
    pub connection: usize,
    pub method: String,
    pub params: Value,
}

enum Command {
    Event(Value),
    HangUp,
}

type Connections = Arc<Mutex<Vec<mpsc::UnboundedSender<Command>>>>;

pub struct FakeChrome {
    pub url: String,
    log: Vec<Call>,
    calls: mpsc::UnboundedReceiver<Call>,
    connections: Connections,
    server: tokio::task::JoinHandle<()>,
}

impl Drop for FakeChrome {
    fn drop(&mut self) {
        self.server.abort();
    }
}

impl FakeChrome {
    pub async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let (record, calls) = mpsc::unbounded_channel();
        let connections = Connections::default();
        let server = tokio::spawn(serve(listener, record, Arc::clone(&connections)));
        Self {
            url,
            log: Vec::new(),
            calls,
            connections,
            server,
        }
    }

    /// Read calls until `check` holds, failing after five seconds.
    pub async fn wait_for(&mut self, what: &str, check: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !check(self) {
            match tokio::time::timeout_at(deadline, self.calls.recv()).await {
                Ok(Some(call)) => self.log.push(call),
                _ => panic!("never saw {what}: {:#?}", self.log),
            }
        }
    }

    /// Wait `time`, then take in every call so far.
    pub async fn settle(&mut self, time: Duration) {
        tokio::time::sleep(time).await;
        while let Ok(call) = self.calls.try_recv() {
            self.log.push(call);
        }
    }

    pub fn calls(&self, method: &str) -> Vec<Call> {
        self.log
            .iter()
            .filter(|call| call.method == method)
            .cloned()
            .collect()
    }

    pub fn count(&self, method: &str) -> usize {
        self.calls(method).len()
    }

    /// Calls of `method` on the `connection`th connection.
    pub fn count_on(&self, connection: usize, method: &str) -> usize {
        self.log
            .iter()
            .filter(|call| call.connection == connection && call.method == method)
            .count()
    }

    /// Whether the client closed the `connection`th connection.
    pub fn closed(&self, connection: usize) -> bool {
        self.count_on(connection, CLOSED) > 0
    }

    /// Send `event` on the latest connection.
    pub fn send(&self, event: Value) {
        self.latest(Command::Event(event));
    }

    /// Close the latest connection, as when the page goes.
    pub fn hang_up(&self) {
        self.latest(Command::HangUp);
    }

    fn latest(&self, command: Command) {
        let connections = self
            .connections
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let latest = connections.last().expect("a connection").clone();
        drop(connections);
        let _ = latest.send(command);
    }
}

async fn serve(
    listener: TcpListener,
    record: mpsc::UnboundedSender<Call>,
    connections: Connections,
) {
    // Dropped with the server, which ends every connection.
    let mut tasks = tokio::task::JoinSet::new();
    for connection in 0.. {
        let Ok((stream, _)) = listener.accept().await else {
            return;
        };
        let (commands, received) = mpsc::unbounded_channel();
        connections
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(commands);
        tasks.spawn(answer(stream, connection, record.clone(), received));
    }
}

async fn answer(
    stream: tokio::net::TcpStream,
    connection: usize,
    record: mpsc::UnboundedSender<Call>,
    mut commands: mpsc::UnboundedReceiver<Command>,
) {
    let Ok(mut socket) = tokio_tungstenite::accept_async(stream).await else {
        return;
    };
    loop {
        tokio::select! {
            message = socket.next() => {
                let Some(Ok(Message::Text(text))) = message else {
                    break;
                };
                let request: Value = serde_json::from_str(&text).unwrap();
                let _ = record.send(Call {
                    at: Instant::now(),
                    connection,
                    method: request["method"].as_str().unwrap_or_default().into(),
                    params: request["params"].clone(),
                });
                let reply = json!({"id": request["id"], "result": {}});
                if socket.send(Message::Text(reply.to_string().into())).await.is_err() {
                    break;
                }
            }
            command = commands.recv() => match command {
                Some(Command::Event(event)) => {
                    if socket.send(Message::Text(event.to_string().into())).await.is_err() {
                        break;
                    }
                }
                Some(Command::HangUp) | None => {
                    let _ = socket.close(None).await;
                    break;
                }
            },
        }
    }
    let _ = record.send(Call {
        at: Instant::now(),
        connection,
        method: CLOSED.into(),
        params: Value::Null,
    });
}
