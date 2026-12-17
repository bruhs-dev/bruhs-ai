use super::{commands::submit, *};
use bruhs_mobile_client::{
    transport::{WireRequest, WireResponse},
    vault::SecretStore,
    ClientResult,
};
use bruhs_models::{mobile::*, Uuid};
use bruhs_peel::companion::commands::Outcome;
use std::{collections::BTreeMap, sync::Mutex};

#[derive(Clone, Default)]
pub(super) struct Memory {
    values: Arc<Mutex<BTreeMap<String, Vec<u8>>>>,
    pub(super) fail_remove: Arc<std::sync::atomic::AtomicBool>,
}

impl SecretStore for Memory {
    fn get(&self, key: &str) -> ClientResult<Option<Vec<u8>>> {
        Ok(self.values.lock().unwrap().get(key).cloned())
    }
    fn set(&self, key: &str, value: &[u8]) -> ClientResult<()> {
        self.values
            .lock()
            .unwrap()
            .insert(key.into(), value.to_vec());
        Ok(())
    }
    fn remove(&self, key: &str) -> ClientResult<()> {
        if self
            .fail_remove
            .swap(false, std::sync::atomic::Ordering::Relaxed)
        {
            return Err(bruhs_mobile_client::Failure::new(
                FailureKind::Storage,
                "storage unavailable",
            ));
        }
        self.values.lock().unwrap().remove(key);
        Ok(())
    }
}

struct Wire {
    vault: Memory,
    scope: Option<MobileScope>,
    permission: Option<MobilePermission>,
    question: Option<MobileQuestion>,
    lose_reply: bool,
    after_post: Option<fn(&mut MobileSessionInfo)>,
    uploads: Option<Arc<Mutex<Vec<WireRequest>>>>,
    posts: Arc<Mutex<Vec<MobileCommand>>>,
}

impl Wire {
    fn session(&self) -> MobileSessionInfo {
        let mut session = MobileSessionInfo {
            device: MobileDevice {
                id: Uuid::from_u128(42),
                name: "Local".into(),
                scopes: std::iter::once(MobileScope::Read)
                    .chain(self.scope)
                    .collect(),
                revoked: false,
                expires_at_ms: i64::MAX,
                last_seen_ms: None,
            },
            next_sequence: 3,
            last_command: None,
        };
        if let (Some(update), Some(sent)) = (self.after_post, self.posts.lock().unwrap().last()) {
            session.next_sequence = sent.sequence + 1;
            session.last_command = Some(MobileCommandReceipt {
                id: sent.id,
                sequence: sent.sequence,
                outcome: MobileCommandOutcome::Accepted { queued: false },
            });
            update(&mut session);
        }
        session
    }
}

impl Transport for Wire {
    async fn send(&self, request: WireRequest) -> ClientResult<WireResponse> {
        assert_eq!(request.url.host_str(), Some("computer.invalid"));
        let body = match request.url.path() {
            "/api/mobile/session" => {
                assert_eq!(request.method.as_str(), "GET");
                serde_json::to_vec(&self.session())
            },
            "/api/mobile/thread" => {
                assert_eq!(self.scope, Some(if self.question.is_some() {MobileScope::Prompt} else {MobileScope::Approve}));
                let page = serde_json::from_value(serde_json::json!({
                    "thread":{"id":"thread","title":"Local","project":"test","state":"needs_approval","updated_at_ms":1},
                    "messages":[],"queued_prompts":0,"laptop_action_required":false,"permission":self.permission,"question":self.question
                })).unwrap();
                serde_json::to_vec(&MobileReadReply::Thread(page))
            }
            "/api/mobile/question-file" => {
                self.uploads.as_ref().expect("unexpected upload").lock().unwrap().push(request);
                serde_json::to_vec(&serde_json::json!({"ok":true}))
            }
            "/api/mobile/command" => {
                assert_eq!(request.method.as_str(), "POST");
                let command: MobileCommand =
                    serde_json::from_slice(&request.body.unwrap()).unwrap();
                let stored = Vault::new(self.vault.clone(), false)
                    .pending(&host())
                    .unwrap();
                assert_eq!(stored.as_ref(), Some(&command));
                self.posts.lock().unwrap().push(command.clone());
                if self.lose_reply {
                    return Err(bruhs_mobile_client::Failure::new(
                        FailureKind::Network,
                        "reply lost",
                    ));
                }
                serde_json::to_vec(&MobileCommandReceipt {
                    id: command.id,
                    sequence: command.sequence,
                    outcome: MobileCommandOutcome::Accepted { queued: false },
                })
            }
            _ => panic!("unexpected endpoint"),
        }
        .unwrap();
        Ok(WireResponse {
            status: 200u16.try_into().unwrap(),
            body,
        })
    }
}

fn host() -> Host {
    Host {
        id: Uuid::from_u128(42),
        name: "Laptop".into(),
        origin: "https://computer.invalid".into(),
        authority: Authority::Desktop,
        token: "fixture".into(),
        pin: None,
        peer: None,
        addresses: vec![],
        expires_at_ms: None,
    }
}

#[tokio::test]
async fn command_reserves_once_and_retains_ambiguous_delivery_for_the_shipping_client() {
    for (allowed, lose_reply) in [(false, false), (true, true), (true, false)] {
        let memory = Memory::default();
        let posts = Arc::new(Mutex::new(Vec::new()));
        let mut vault = Vault::new(memory.clone(), false);
        vault.save_host(&host()).unwrap();
        let client = HostClient::new(
            host(),
            Wire {
                vault: memory,
                scope: allowed.then_some(MobileScope::Prompt),
                question: None,
                permission: None,
                lose_reply,
                after_post: None,
                uploads: None,
                posts: posts.clone(),
            },
            false,
        )
        .unwrap();
        let action = MobileAction::Prompt {
            thread_id: "thread".into(),
            text: "local test".into(),
        };
        let result = submit(&client, &mut vault, &|_| Ok(()), action.clone()).await;
        if !allowed {
            assert_eq!(result, Err(Failure::Access));
            assert!(posts.lock().unwrap().is_empty());
            assert!(vault.pending(&host()).unwrap().is_none());
            continue;
        }
        if lose_reply {
            assert_eq!(result, Ok(Outcome::Review));
            let pending = vault.pending(&host()).unwrap().unwrap();
            assert_eq!(pending.sequence, 3);
            assert_eq!(
                submit(&client, &mut vault, &|_| Ok(()), action).await,
                Ok(Outcome::Review)
            );
            assert_eq!(vault.pending(&host()).unwrap(), Some(pending));
        } else {
            assert_eq!(result, Ok(Outcome::Accepted));
            assert!(vault.pending(&host()).unwrap().is_none());
        }
        assert_eq!(posts.lock().unwrap().len(), 1);
    }
}

#[tokio::test]
async fn approval_rechecks_scope_identity_and_completeness_before_reserving() {
    let approve = MobileScope::Approve;
    let allow = MobileDecision::Allow;
    let deny = MobileDecision::Deny;
    for (scope, generation, complete, decision, expected) in [
        (MobileScope::Prompt, 7, true, allow, Err(Failure::Access)),
        (approve, 8, true, allow, Ok(Outcome::Rejected)),
        (approve, 7, false, allow, Ok(Outcome::Rejected)),
        (approve, 7, false, deny, Ok(Outcome::Accepted)),
        (approve, 7, true, allow, Ok(Outcome::Accepted)),
    ] {
        let memory = Memory::default();
        let mut vault = Vault::new(memory.clone(), false);
        vault.save_host(&host()).unwrap();
        let posts = Arc::new(Mutex::new(Vec::new()));
        let client = HostClient::new(
            host(),
            Wire {
                vault: memory,
                scope: Some(scope),
                question: None,
                permission: Some(MobilePermission {
                    turn_generation: generation,
                    request_id: "test".into(),
                    review_hash: "a".repeat(64),
                    tool: "Review".into(),
                    input: "data".into(),
                    can_allow: complete,
                }),
                lose_reply: false,
                after_post: None,
                uploads: None,
                posts: posts.clone(),
            },
            false,
        )
        .unwrap();
        let action = MobileAction::Permission {
            thread_id: "thread".into(),
            turn_generation: 7,
            request_id: "test".into(),
            review_hash: "a".repeat(64),
            decision,
        };
        assert_eq!(
            submit(&client, &mut vault, &|_| Ok(()), action.clone()).await,
            expected
        );
        assert!(vault.pending(&host()).unwrap().is_none());
        let sent = posts.lock().unwrap();
        if expected == Ok(Outcome::Accepted) {
            assert_eq!(sent.len(), 1);
            assert_eq!(sent[0].action, action);
        } else {
            assert!(sent.is_empty());
        }
        drop(sent);
    }
}

#[tokio::test]
async fn command_recovers_a_lost_reply_only_from_the_matching_receipt_without_reposting() {
    async fn check(update: fn(&mut MobileSessionInfo), expected: Result<Outcome, Failure>) {
        let memory = Memory::default();
        let mut vault = Vault::new(memory.clone(), false);
        vault.save_host(&host()).unwrap();
        let posts = Arc::new(Mutex::new(Vec::new()));
        let client = HostClient::new(
            host(),
            Wire {
                vault: memory,
                scope: Some(MobileScope::Prompt),
                question: None,
                permission: None,
                lose_reply: true,
                after_post: Some(update),
                uploads: None,
                posts: posts.clone(),
            },
            false,
        )
        .unwrap();
        let action = MobileAction::Prompt {
            thread_id: "thread".into(),
            text: "local".into(),
        };
        assert_eq!(
            submit(&client, &mut vault, &|_| Ok(()), action).await,
            expected
        );
        let sent = posts.lock().unwrap().clone();
        assert_eq!(sent.len(), 1);
        let pending = vault.pending(&host()).unwrap();
        if matches!(expected, Ok(Outcome::Accepted | Outcome::Rejected)) {
            assert_eq!(pending, None);
        } else {
            assert_eq!(pending.as_ref(), sent.first());
        }
    }
    check(|_| {}, Ok(Outcome::Accepted)).await;
    check(
        |s| s.last_command.as_mut().unwrap().id = Uuid::new_v4(),
        Ok(Outcome::Review),
    )
    .await;
    check(
        |s| s.last_command.as_mut().unwrap().sequence -= 1,
        Ok(Outcome::Review),
    )
    .await;
    check(
        |s| s.last_command.as_mut().unwrap().outcome = MobileCommandOutcome::Pending,
        Ok(Outcome::Review),
    )
    .await;
    check(
        |s| s.last_command.as_mut().unwrap().outcome = MobileCommandOutcome::Unconfirmed,
        Ok(Outcome::Review),
    )
    .await;
    check(
        |s| {
            s.last_command.as_mut().unwrap().outcome = MobileCommandOutcome::Rejected {
                reason: "Rejected".into(),
            }
        },
        Ok(Outcome::Rejected),
    )
    .await;
    check(|s| s.device.revoked = true, Err(Failure::Access)).await;
    check(
        |s| {
            s.device.scopes.remove(&MobileScope::Prompt);
        },
        Err(Failure::Access),
    )
    .await;
}

#[tokio::test]
async fn question_validates_the_current_review_and_answers_before_reservation() {
    for (scope, generation, responding, selected, expected) in [
        (
            MobileScope::Approve,
            7,
            false,
            vec![0],
            Err(Failure::Access),
        ),
        (
            MobileScope::Prompt,
            8,
            false,
            vec![0],
            Ok(Outcome::Rejected),
        ),
        (MobileScope::Prompt, 7, true, vec![0], Ok(Outcome::Rejected)),
        (MobileScope::Prompt, 7, false, vec![], Ok(Outcome::Rejected)),
        (
            MobileScope::Prompt,
            7,
            false,
            vec![1],
            Ok(Outcome::Rejected),
        ),
        (
            MobileScope::Prompt,
            7,
            false,
            vec![0, 0],
            Ok(Outcome::Rejected),
        ),
        (
            MobileScope::Prompt,
            7,
            false,
            vec![0],
            Ok(Outcome::Accepted),
        ),
    ] {
        let memory = Memory::default();
        let mut vault = Vault::new(memory.clone(), false);
        vault.save_host(&host()).unwrap();
        let posts = Arc::new(Mutex::new(Vec::new()));
        let question = serde_json::from_value(serde_json::json!({
            "request_id":"ask","turn_generation":generation,"review_hash":"a".repeat(64),
            "responding":responding,"questions":[{"question":"Check?","options":[{"label":"Yes"}]}]
        }))
        .unwrap();
        let client = HostClient::new(
            host(),
            Wire {
                vault: memory,
                scope: Some(scope),
                permission: None,
                question: Some(question),
                lose_reply: false,
                after_post: None,
                uploads: None,
                posts: posts.clone(),
            },
            false,
        )
        .unwrap();
        let action = MobileAction::AnswerQuestion {
            thread_id: "thread".into(),
            turn_generation: 7,
            request_id: "ask".into(),
            review_hash: "a".repeat(64),
            reply: MobileQuestionReply::Answer {
                answers: vec![MobileQuestionAnswer {
                    selected,
                    text: String::new(),
                    attachments: vec![],
                }],
            },
        };
        assert_eq!(
            submit(&client, &mut vault, &|_| Ok(()), action.clone()).await,
            expected
        );
        assert!(vault.pending(&host()).unwrap().is_none());
        let sent = posts.lock().unwrap();
        if expected == Ok(Outcome::Accepted) {
            assert_eq!(sent.len(), 1);
            assert_eq!(sent[0].action, action);
        } else {
            assert!(sent.is_empty());
        }
        drop(sent);
    }
}

#[tokio::test]
async fn question_file_rechecks_prompt_scope_and_review_and_preserves_removal_identity() {
    use bruhs_peel::companion::question::files::{File, Transfer};
    let review: MobileQuestion = serde_json::from_value(serde_json::json!({
        "request_id":"file","review_hash":"d".repeat(64),"turn_generation":5,
        "can_attach":true,"responding":false,"questions":[{"question":"Upload?"}]
    }))
    .unwrap();
    let id = Uuid::from_u128(99);
    for (scope, stale) in [
        (MobileScope::Approve, false),
        (MobileScope::Prompt, true),
        (MobileScope::Prompt, false),
    ] {
        let mut current = review.clone();
        current.turn_generation += u64::from(stale);
        let uploads = Arc::new(Mutex::new(vec![]));
        let client = HostClient::new(
            host(),
            Wire {
                vault: Memory::default(),
                scope: Some(scope),
                permission: None,
                question: Some(current),
                lose_reply: false,
                after_post: None,
                posts: Default::default(),
                uploads: Some(uploads.clone()),
            },
            false,
        )
        .unwrap();
        let file = File {
            name: "test.txt".into(),
            bytes: b"test".to_vec(),
        };
        for data in [Some(file), None] {
            let result = files::transfer(
                &client,
                &|_| Ok(()),
                Transfer {
                    thread: "thread".into(),
                    review: review.clone(),
                    index: 0,
                    id,
                    file: data,
                },
            )
            .await;
            if scope != MobileScope::Prompt {
                assert_eq!(result, Err(Failure::Access));
            } else if stale {
                assert_eq!(result, Err(Failure::Unavailable));
            } else {
                assert!(result.is_ok());
            }
        }
        let sent = std::mem::take(&mut *uploads.lock().unwrap());
        if scope != MobileScope::Prompt || stale {
            assert!(sent.is_empty());
            continue;
        }
        let [upload, remove] = sent.as_slice() else {
            panic!()
        };
        assert_eq!(upload.method.as_str(), "POST");
        assert_eq!(upload.body.as_deref(), Some(b"test".as_slice()));
        assert_eq!(remove.method.as_str(), "DELETE");
        assert!(remove.body.is_none());
        for request in &sent {
            let query = request.url.query_pairs().collect::<BTreeMap<_, _>>();
            assert_eq!(query["thread_id"], "thread");
            assert_eq!(query["question"], "0");
            assert_eq!(query["upload_id"], id.to_string());
            assert_eq!(query["review_hash"], review.review_hash);
        }
    }
}

#[tokio::test]
async fn outbox_rejects_stale_or_inconsistent_receipts_even_on_explicit_retry() {
    use bruhs_peel::companion::outbox::{Attempt, Edit, ResultKind};
    use std::sync::atomic::AtomicBool;

    for conflict in ["id", "sequence", "other pending", "unconfirmed", "rejected"] {
        let memory = Memory::default();
        let mut vault = Vault::new(memory.clone(), false);
        let host = host();
        vault.save_host(&host).unwrap();
        let item = MobileQueuedPrompt {
            id: Uuid::from_u128(27),
            thread_id: "thread".into(),
            text: "local".into(),
            issue: None,
        };
        outbox::edit(&mut vault, &host, Edit::Enqueue(&item)).unwrap();
        assert!(outbox::edit(&mut vault, &host, Edit::Enqueue(&item)).is_err());
        let cmd = MobileCommand {
            id: item.id,
            sequence: 3,
            action: item.action(),
        };
        vault.save_pending(&host, Some(&cmd)).unwrap();
        assert!(outbox::edit(&mut vault, &host, Edit::Remove(item.id)).is_err());
        let posts = Arc::new(Mutex::new(vec![cmd.clone()]));
        let client = HostClient::new(
            host.clone(),
            Wire {
                vault: memory,
                scope: Some(MobileScope::Prompt),
                permission: None,
                question: None,
                lose_reply: false,
                uploads: None,
                posts: posts.clone(),
                after_post: Some(match conflict {
                    "id" => |s| s.last_command.as_mut().unwrap().id = Uuid::from_u128(11),
                    "sequence" => |s| s.last_command.as_mut().unwrap().sequence += 1,
                    "other pending" => |s| {
                        s.next_sequence = 3;
                        let r = s.last_command.as_mut().unwrap();
                        r.id = Uuid::from_u128(11);
                        r.sequence = 2;
                        r.outcome = MobileCommandOutcome::Pending;
                    },
                    "unconfirmed" => |s| {
                        s.last_command.as_mut().unwrap().outcome = MobileCommandOutcome::Unconfirmed
                    },
                    _ => |s| {
                        s.last_command.as_mut().unwrap().outcome = MobileCommandOutcome::Rejected {
                            reason: "No longer active".into(),
                        }
                    },
                }),
            },
            false,
        )
        .unwrap();
        let result = outbox::attempt(
            &client,
            &mut vault,
            &|_| Ok(()),
            &Attempt::Retry(cmd.clone()),
            &AtomicBool::new(true),
        )
        .await
        .unwrap();
        assert_eq!(posts.lock().unwrap().len(), 1, "{conflict}");
        assert_eq!(vault.pending(&host).unwrap().as_ref(), Some(&cmd));
        if matches!(conflict, "unconfirmed" | "rejected") {
            let ResultKind::Receipt(_, receipt) = result else {
                panic!("lost terminal failure")
            };
            let mut wrong = receipt.clone();
            wrong.sequence += 1;
            assert!(outbox::edit(&mut vault, &host, Edit::Settle(&cmd, &wrong)).is_err());
            let state = outbox::edit(&mut vault, &host, Edit::Settle(&cmd, &receipt)).unwrap();
            assert!(state.pending.is_none());
            assert!(state.next().is_none());
            assert_eq!(state.items[0].text, item.text);
            assert_eq!(
                state.items[0].issue.as_deref(),
                bruhs_mobile_client::delivery::delivery_status(&receipt)
            );
            assert!(outbox::edit(&mut vault, &host, Edit::Remove(item.id))
                .unwrap()
                .items
                .is_empty());
        } else {
            assert!(matches!(result, ResultKind::Review));
        }
    }
}
