use super::super::command_tests::Memory;
use super::*;
use bruhs_mobile_client::{
    transport::{WireRequest, WireResponse},
    ClientResult,
};
use bruhs_models::mobile::{
    MobileAction, MobileCommand, MobileCommandOutcome, MobileCommandReceipt, MobileQueuedPrompt,
    MobileSessionInfo,
};
use std::sync::atomic::{AtomicUsize, Ordering};

const DEVICE: Uuid = Uuid::from_u128(123);
const SESSION: Uuid = Uuid::from_u128(456);

struct ReadOnly(Memory);

impl SecretStore for ReadOnly {
    fn get(&self, key: &str) -> ClientResult<Option<Vec<u8>>> {
        self.0.get(key)
    }

    fn set(&self, _: &str, _: &[u8]) -> ClientResult<()> {
        panic!("terminal input must never reach storage")
    }

    fn remove(&self, _: &str) -> ClientResult<()> {
        panic!("terminal input must never clear stored work")
    }
}

#[derive(Clone)]
struct Wire {
    host: Host,
    info: MobileSessionInfo,
    input: TerminalInput,
    response: &'static str,
    requests: Arc<AtomicUsize>,
    memory: Memory,
}

impl Wire {
    fn new() -> Self {
        let host = Host {
            id: DEVICE,
            name: "Desktop".into(),
            origin: "https://console.invalid".into(),
            authority: Authority::Desktop,
            token: "fixture".into(),
            expires_at_ms: None,
            pin: None,
            peer: None,
            addresses: vec![],
        };
        let memory = Memory::default();
        Vault::new(memory.clone(), false).save_host(&host).unwrap();
        Self {
            host,
            info: MobileSessionInfo {
                device: MobileDevice {
                    id: DEVICE,
                    name: "Phone".into(),
                    scopes: [
                        MobileScope::Read,
                        MobileScope::Terminal,
                        MobileScope::TerminalInput,
                    ]
                    .into(),
                    expires_at_ms: i64::MAX,
                    last_seen_ms: None,
                    revoked: false,
                },
                next_sequence: 8,
                last_command: Some(MobileCommandReceipt {
                    id: Uuid::from_u128(7),
                    sequence: 7,
                    outcome: MobileCommandOutcome::Accepted { queued: false },
                }),
            },
            response: "accepted",
            input: TerminalInput::Text("  苹🍎 ".into()),
            requests: Arc::default(),
            memory,
        }
    }

    async fn dispatch(&self, session: Uuid) -> Result<Outcome, Failure> {
        let client = HostClient::new(self.host.clone(), self.clone(), false).unwrap();
        let vault = Vault::new(ReadOnly(self.memory.clone()), false);
        send(
            &client,
            &vault,
            &|_| Ok(()),
            DEVICE,
            session,
            self.input.clone(),
        )
        .await
    }

    fn count(&self) -> usize {
        self.requests.load(Ordering::SeqCst)
    }
}

impl Transport for Wire {
    async fn send(&self, request: WireRequest) -> ClientResult<WireResponse> {
        assert_eq!(request.url.host_str(), Some("console.invalid"));
        assert_eq!(request.token.as_deref(), Some("fixture"));
        let index = self.requests.fetch_add(1, Ordering::SeqCst);
        let mut code = 200u16;
        let body = match index {
            0 => {
                assert_eq!(request.method.as_str(), "GET");
                assert_eq!(request.url.path(), "/api/mobile/session");
                assert!(request.body.is_none());
                serde_json::to_vec(&self.info).unwrap()
            }
            1 => {
                assert_eq!(request.method.as_str(), "POST");
                assert_eq!(request.url.path(), "/api/mobile/command");
                let command: MobileCommand =
                    serde_json::from_slice(&request.body.unwrap()).unwrap();
                assert!(!command.id.is_nil());
                assert_eq!(command.sequence, self.info.next_sequence);
                assert!(
                    matches!(command.action,MobileAction::TerminalInput {session: SESSION, input} if input == self.input)
                );
                let mut reply = MobileCommandReceipt {
                    id: command.id,
                    sequence: command.sequence,
                    outcome: MobileCommandOutcome::Accepted { queued: true },
                };
                match self.response {
                    "lost" => {
                        return Err(bruhs_mobile_client::Failure::new(
                            FailureKind::Network,
                            "lost response",
                        ))
                    }
                    "wrong id" => reply.id = Uuid::new_v4(),
                    "wrong sequence" => reply.sequence += 1,
                    "pending" => reply.outcome = MobileCommandOutcome::Pending,
                    "unconfirmed" => reply.outcome = MobileCommandOutcome::Unconfirmed,
                    "rejected" => {
                        reply.outcome = MobileCommandOutcome::Rejected {
                            reason: "not active".into(),
                        }
                    }
                    "forbidden" => code = 403,
                    "conflict" => code = 409,
                    "accepted" => {}
                    _ => unreachable!(),
                }
                serde_json::to_vec(&reply).unwrap()
            }
            _ => panic!("terminal input must never retry or poll for a receipt"),
        };
        Ok(WireResponse {
            status: code.try_into().unwrap(),
            body,
        })
    }
}

#[tokio::test]
async fn console_posts_only_to_the_reviewed_terminal_and_never_persists_input() {
    for key in [
        TerminalInput::Text("  苹🍎 ".into()),
        TerminalInput::Enter,
        TerminalInput::Interrupt,
    ] {
        let mut wire = Wire::new();
        wire.input = key;
        assert_eq!(wire.dispatch(SESSION).await, Ok(Outcome::Accepted));
        assert_eq!(wire.count(), 2);
    }
}

#[tokio::test]
async fn console_refuses_invalid_input_and_stale_pairings_before_network_access() {
    for input in ["".to_owned(), "line\n".to_owned(), "🍎".repeat(1025)] {
        let mut wire = Wire::new();
        wire.input = TerminalInput::Text(input);
        assert_eq!(wire.dispatch(SESSION).await, Ok(Outcome::Rejected));
        assert_eq!(wire.count(), 0);
    }
    let wire = Wire::new();
    assert_eq!(wire.dispatch(Uuid::nil()).await, Ok(Outcome::Rejected));
    assert_eq!(wire.count(), 0);
    for case in ["expired", "wrong desktop", "tasks"] {
        let mut wire = Wire::new();
        match case {
            "expired" => wire.host.expires_at_ms = Some(1),
            "wrong desktop" => wire.host.id = Uuid::new_v4(),
            _ => wire.host.authority = Authority::Tasks,
        }
        assert_eq!(wire.dispatch(SESSION).await, Err(Failure::Access));
        assert_eq!(wire.count(), 0);
    }
}

#[tokio::test]
async fn console_requires_all_three_scopes_and_the_same_current_device() {
    for case in ["read", "terminal", "input", "expired", "revoked", "changed"] {
        let mut wire = Wire::new();
        let device = &mut wire.info.device;
        match case {
            "expired" => device.expires_at_ms = 0,
            "revoked" => device.revoked = true,
            "changed" => device.id = Uuid::new_v4(),
            _ => {
                device.scopes.remove(&match case {
                    "read" => MobileScope::Read,
                    "terminal" => MobileScope::Terminal,
                    _ => MobileScope::TerminalInput,
                });
            }
        }
        assert_eq!(wire.dispatch(SESSION).await, Err(Failure::Access), "{case}");
        assert_eq!(wire.count(), 1);
    }
}

#[tokio::test]
async fn console_cannot_pass_reserved_commands_or_queued_replies() {
    for case in ["receipt", "pending", "queued", "sequence"] {
        let mut wire = Wire::new();
        let mut vault = Vault::new(wire.memory.clone(), false);
        let reply = MobileQueuedPrompt {
            id: Uuid::new_v4(),
            thread_id: "conversation".into(),
            text: "Keep".into(),
            issue: None,
        };
        match case {
            "receipt" => {
                wire.info.last_command.as_mut().unwrap().outcome = MobileCommandOutcome::Pending
            }
            "sequence" => wire.info.next_sequence = 7,
            "pending" => vault
                .save_pending(
                    &wire.host,
                    Some(&MobileCommand {
                        id: reply.id,
                        sequence: 8,
                        action: reply.action(),
                    }),
                )
                .unwrap(),
            _ => {
                let mut workspace = vault.workspace(&wire.host).unwrap();
                workspace.outbox.push(reply);
                vault.save_workspace(&wire.host, &workspace).unwrap();
            }
        }
        assert_eq!(wire.dispatch(SESSION).await, Ok(Outcome::Review), "{case}");
        assert!(wire.count() <= 1);
    }
}

#[tokio::test]
async fn console_ambiguous_delivery_is_not_replayed_even_for_wrong_receipts() {
    for response in [
        "lost",
        "wrong id",
        "wrong sequence",
        "pending",
        "unconfirmed",
        "conflict",
        "forbidden",
        "rejected",
    ] {
        let mut wire = Wire::new();
        wire.response = response;
        let expected = match response {
            "forbidden" => Err(Failure::Access),
            "rejected" => Ok(Outcome::Rejected),
            _ => Ok(Outcome::Review),
        };
        assert_eq!(wire.dispatch(SESSION).await, expected, "{response}");
        assert_eq!(wire.count(), 2);
    }
}

#[tokio::test]
async fn console_rechecks_the_saved_host_after_both_network_operations() {
    for removed_at in 0..=2 {
        let wire = Wire::new();
        let client = HostClient::new(wire.host.clone(), wire.clone(), false).unwrap();
        let vault = Vault::new(ReadOnly(wire.memory.clone()), false);
        let current = |_: &Host| {
            if wire.count() >= removed_at {
                Err(Failure::Access)
            } else {
                Ok(())
            }
        };
        assert_eq!(
            send(
                &client,
                &vault,
                &current,
                DEVICE,
                SESSION,
                wire.input.clone()
            )
            .await,
            Err(Failure::Access)
        );
        assert_eq!(wire.count(), removed_at);
    }
}
