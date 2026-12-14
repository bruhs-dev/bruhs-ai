//! Local simulator fixture using the desktop host's real TLS, pairing and command broker.
#[path = "mobile_companion_host/tasks.rs"]
mod tasks;
use bruhs_core::mobile::{
    authority::{MobileAuthority, MobileLaunch},
    MobileError, MobileHost, MobileHostConfig, MobileIdentity, MobilePending, MobileResult,
    MobileTransport,
};
use bruhs_models::{logic::context_meter::ContextReading, mobile::*, Uuid};
use sha2::{Digest as _, Sha256};
use std::{collections::HashSet, path::PathBuf, time::Duration};

const THREAD: &str = "96c949f3-499b-41df-980b-f17b7004505a";

fn models() -> Vec<bruhs_models::runtime_models::ModelChoice> {
    use bruhs_models::agent::AgentProvider;
    [
        ("gpt-5.4", "GPT-5.4", AgentProvider::Codex),
        ("gpt-5.4-mini", "GPT-5.4 mini", AgentProvider::Codex),
        ("claude-sonnet-4-6", "Sonnet 4.6", AgentProvider::Claude),
    ]
    .into_iter()
    .map(
        |(id, label, provider)| bruhs_models::runtime_models::ModelChoice {
            id: id.into(),
            label: label.into(),
            provider,
        },
    )
    .collect()
}

struct Desktop {
    snapshot: MobileThreadSnapshot,
    inbox: Vec<MobileThread>,
    conversation: bool,
    sent_at: Option<std::time::Instant>,
    links: HashSet<Uuid>,
    attachments: HashSet<Uuid>,
}

impl Desktop {
    fn new(include_multiselect: bool) -> Result<Self, serde_json::Error> {
        let mut snapshot: MobileThreadSnapshot = serde_json::from_value(serde_json::json!({
            "thread":{"id":THREAD, "title":"Review the companion", "project":"Fixture", "updated_at_ms":0, "state":"needs_approval", "needs_answer":true},
            "messages":[], "next_before":null, "queued_prompts":0, "laptop_action_required":false,
            "permission":{"request_id":"permission","turn_generation":1,"tool":"Review file","input":"notes.txt",
                "review_hash":format!("{:x}", Sha256::digest(b"Review file: notes.txt")),"can_allow":true},
            "question":{"request_id":"question","turn_generation":1,"review_hash":format!("{:x}", Sha256::digest(b"Which build did you verify? Simulator / Device")),"responding":false,"can_attach":true,
                "questions":[{"header":"Release check","question":"Which build did you verify?","options":[{"label":"Simulator"},{"label":"Device"}]}]}
        }))?;
        if let Some(question) = snapshot.question.as_mut().filter(|_| include_multiselect) {
            question.questions.push(serde_json::from_value(serde_json::json!({
                "header":"Appearance", "question":"Which appearances did you check?", "multiSelect":true,
                "options":[{"label":"Light mode"},{"label":"Dark mode"}]
            }))?);
            question.review_hash = format!(
                "{:x}",
                Sha256::digest(serde_json::to_vec(&question.questions)?)
            );
        }
        let conversation = std::env::args().any(|arg| arg == "--conversation");
        if conversation {
            snapshot.thread.title = "Check phone access".into();
            snapshot.thread.last_turn = Some(MobileTurn::Finished);
            snapshot.thread.project = "bruhs-ai".into();
            snapshot.thread.needs_answer = false;
            snapshot.thread.state = MobileThreadState::Idle;
            snapshot.model = "gpt-5.4".into();
            snapshot.thread.context = Some(ContextReading::new(32_000, &snapshot.model));
            snapshot.thread.model.clone_from(&snapshot.model);
            snapshot.thread.branch = "feature/phone-access".into();
            snapshot.thread.updated_at_ms = bruhs_models::EpochMs::now().as_millis() - 120000;
            snapshot.question = None;
            snapshot.permission = None;
            for (role, text) in [
                ("user", "Can I reply while my Mac is locked?"),
                ("assistant", "Yes, as long as Bruhs is running and your Mac stays awake. Keep both devices on the same Wi-Fi."),
                ("user", "Where do I change access?"),
                ("assistant", "1. Open **Settings** on your Mac.\n2. Select `Sharing & access` and pair again.\n\nTo check your agent, run this on your Mac.\n\n```sh\ncodex login status\n```"),
            ] {
                let index = snapshot.messages.len();
                snapshot.messages.push(MobileMessage {
                    at_ms: Some(bruhs_models::EpochMs::now().as_millis()),
                    duration_ms: (role=="assistant").then_some(8800),
                    index,
                    role: role.into(),
                    text: text.into(),
                    byte_offset: 0,
                    full_bytes: text.len(),
                    streaming: false,
                    notice: None,
                    reference: format!("message-{index}"),
                });
            }
        }
        let mut inbox = Vec::new();
        if conversation && std::env::args().any(|arg| arg == "--inbox") {
            for (id, title, project, branch, model, state, age) in [
                (
                    "build",
                    "Verify the release archive",
                    "bruhs-ai",
                    "main",
                    "claude-sonnet-4-6",
                    MobileThreadState::Running,
                    5,
                ),
                (
                    "layout",
                    "Review the navigation changes",
                    "Website",
                    "fix/sidebar",
                    "cursor/default",
                    MobileThreadState::Idle,
                    36,
                ),
                (
                    "tests",
                    "Add coverage for offline replies",
                    "bruhs-ai",
                    "test/outbox",
                    "gpt-5.4",
                    MobileThreadState::Idle,
                    82,
                ),
                (
                    "docs",
                    "Update the onboarding guide",
                    "Website",
                    "docs/quick-start",
                    "gpt-5.4",
                    MobileThreadState::Idle,
                    180,
                ),
            ] {
                let updated_at_ms = bruhs_models::EpochMs::now().as_millis() - age * 60000;
                inbox.push(MobileThread {
                    context: match id {
                        "build" => Some(ContextReading::new(156_000, model)),
                        "tests" => Some(ContextReading::new(92_000, model)),
                        "docs" => Some(ContextReading::new(14_000, model)),
                        _ => None,
                    },
                    last_turn: Some(if state == MobileThreadState::Running {
                        MobileTurn::Running {
                            started_at_ms: updated_at_ms,
                        }
                    } else {
                        MobileTurn::Finished
                    }),
                    id: id.into(),
                    title: title.into(),
                    project: project.into(),
                    branch: branch.into(),
                    model: model.into(),
                    state,
                    updated_at_ms,
                    needs_answer: false,
                });
            }
            if std::env::args().any(|arg| arg == "--long-inbox") {
                for index in 1_u16..=24 {
                    let mut sample = inbox[usize::from(index % 4)].clone();
                    sample.id = format!("sample-{index}");
                    sample.title = format!("{} #{index}", sample.title);
                    sample.updated_at_ms -= i64::from(index) * 60000;
                    inbox.push(sample);
                }
            }
        }
        Ok(Self {
            inbox,
            conversation,
            sent_at: None,
            snapshot,
            links: HashSet::new(),
            attachments: HashSet::new(),
        })
    }

    fn read(&mut self, read: MobileRead) -> MobileResult<MobileReadReply> {
        if let Some(at) = self.sent_at {
            let row = self
                .snapshot
                .messages
                .last_mut()
                .ok_or_else(|| MobileError::Invalid("Missing simulated agent reply".into()))?;
            let elapsed = at.elapsed().as_secs();
            if elapsed >= 3 {
                row.text = "Your reply reached the desktop. The conversation is up to date.".into();
                row.streaming = false;
                row.duration_ms = Some(3000);
                self.snapshot.thread.state = MobileThreadState::Idle;
                self.snapshot.thread.last_turn = Some(MobileTurn::Finished);
                self.sent_at = None;
            } else if elapsed >= 1 {
                row.text = "Your reply reached the desktop.".into();
            }
            row.full_bytes = row.text.len();
        }
        match read {
            MobileRead::Models { .. } => Ok(MobileReadReply::Models(models())),
            MobileRead::Projects => Ok(MobileReadReply::Projects(
                ["bruhs-ai", "Website", "Design system"]
                    .into_iter()
                    .zip(1_u128..)
                    .map(|(name, id)| MobileProject {
                        id: Uuid::from_u128(id),
                        current: id == 1,
                        branch: Some("main".into()),
                        name: name.into(),
                    })
                    .collect(),
            )),
            MobileRead::History(query) => {
                use bruhs_models::{
                    agent::AgentProvider,
                    agent_extensions::{usage_provider_bit, UsageTotal},
                    logic::usage_dashboard::rollup,
                    num::ToFloatLossy,
                };
                let mut data = MobileUsageHistory {
                    loaded_at: bruhs_models::EpochMs::now().as_millis() / 1000,
                    environments: vec!["This computer".into()],
                    ..Default::default()
                };
                let count = if query.days == 0 { 24 } else { query.days };
                data.labels = (0..count)
                    .map(|i| {
                        if query.days == 0 {
                            format!("{i}:00")
                        } else {
                            format!("Day {}", i + 1)
                        }
                    })
                    .collect();
                for (provider, model, k) in [
                    (AgentProvider::Codex, "gpt-5.4", 3_u64),
                    (AgentProvider::Claude, "claude-sonnet-4-6", 5),
                ] {
                    if query.providers & usage_provider_bit(provider) == 0 {
                        continue;
                    }
                    let points: Vec<_> = (0..u64::from(count))
                        .map(|i| {
                            let n = (i * i * k + 13 * i + k) % 23;
                            (n * 1000, Some(n.to_f64_lossy() * 0.031))
                        })
                        .collect();
                    let n = points.iter().map(|p| p.0).sum::<u64>() / 1000;
                    let total = UsageTotal {
                        turns: n,
                        input: n * 500,
                        output: n * 200,
                        cache_read: n * 300,
                        estimated_usd: Some(n.to_f64_lossy() * 0.031),
                        ..Default::default()
                    };
                    data.models.push((provider, model.into(), total.clone()));
                    data.series.push(MobileUsageSeries {
                        provider,
                        sessions: k,
                        total,
                        points,
                    });
                }
                data.total = rollup(data.series.iter().map(|s| &s.total));
                let usd = data.total.priced_subtotal().unwrap_or_default();
                data.cost.input = usd * 0.5;
                data.cost.output = usd * 0.4;
                data.cost.cache_read = usd * 0.1;
                data.savings = Some(usd * 0.2);
                Ok(MobileReadReply::History(Box::new(data)))
            }
            MobileRead::Limits { .. } => {
                let now = bruhs_models::EpochMs::now().as_millis() / 1000;
                Ok(MobileReadReply::Limits(MobileLimits {
                    environments: vec!["This computer".into()],
                    partial: false,
                    rows: [
                        ("Codex", "Session", 32, 7800),
                        ("Codex", "Weekly", 67, 265000),
                        ("Claude", "Session", 81, 2820),
                        ("Claude", "Weekly", 24, 163000),
                    ]
                    .into_iter()
                    .map(|(provider, name, used_percent, seconds)| MobileLimit {
                        provider: provider.into(),
                        account_number: 1,
                        name: name.into(),
                        used_percent,
                        pool_left: 100 - used_percent,
                        pool_refill: used_percent,
                        pace: Some("On pace".into()),
                        resets_at: Some(now + seconds),
                        observed_at: now,
                    })
                    .collect(),
                }))
            }
            MobileRead::Threads { offset } => Ok(MobileReadReply::Threads(MobileThreadPage {
                threads: if offset == 0 {
                    std::iter::once(self.snapshot.thread.clone())
                        .chain(self.inbox.iter().cloned())
                        .collect()
                } else {
                    vec![]
                },
                next_offset: None,
            })),
            MobileRead::Thread { thread_id, .. } if thread_id == THREAD => {
                Ok(MobileReadReply::Thread(Box::new(self.snapshot.clone())))
            }
            MobileRead::Thread { thread_id, .. } => {
                let thread = self
                    .inbox
                    .iter()
                    .find(|t| t.id == thread_id)
                    .ok_or_else(|| MobileError::Invalid("Unknown fixture thread".into()))?;
                let mut snapshot = self.snapshot.clone();
                snapshot.thread = thread.clone();
                snapshot.model.clone_from(&thread.model);
                snapshot.messages.clear();
                Ok(MobileReadReply::Thread(Box::new(snapshot)))
            }
            MobileRead::Diff {
                thread_id,
                offset: 0,
                ..
            } if thread_id == THREAD || self.inbox.iter().any(|t| t.id == thread_id) => {
                Ok(MobileReadReply::Text(MobileTextPage {
                    text: if self.conversation {
                        "diff --git a/src/phone.rs b/src/phone.rs\n--- a/src/phone.rs\n+++ b/src/phone.rs\n@@ -24,4 +24,5 @@\n fn connect() {\n-    start();\n+    pair_device();\n+    listen_for_replies();\n }\n".into()
                    } else {
                        "+ Verified the Rust companion\n".into()
                    },
                    offset: 0,
                    next_offset: None,
                    revision: "1".into(),
                    source_truncated: false,
                }))
            }
            MobileRead::LinkedDraft { link_id } if self.links.contains(&link_id) => {
                Ok(MobileReadReply::LinkedDraft(MobileLinkedDraft {
                    link_id,
                    state: MobileLinkStatus::Ready {
                        thread_id: THREAD.into(),
                        model: self.snapshot.model.clone(),
                        model_fallback: false,
                        without_project: false,
                    },
                }))
            }
            _ => Err(MobileError::Invalid("Unknown fixture resource".into())),
        }
    }

    fn dispatch(&mut self, id: Uuid, action: &MobileAction) -> MobileResult<MobileCommandOutcome> {
        match action {
            MobileAction::SetModel {
                thread_id,
                expected_model,
                model,
            } if thread_id == THREAD
                && *expected_model == self.snapshot.model
                && self.snapshot.thread.state == MobileThreadState::Idle
                && models().iter().any(|m| m.id == *model) =>
            {
                self.snapshot.model.clone_from(model);
                self.snapshot.thread.model.clone_from(model);
            }
            MobileAction::Prompt { thread_id, text } if thread_id == THREAD => {
                let index = self.snapshot.messages.len();
                self.snapshot.messages.push(MobileMessage {
                    at_ms: Some(bruhs_models::EpochMs::now().as_millis()),
                    duration_ms: None,
                    index,
                    role: "user".into(),
                    text: text.clone(),
                    byte_offset: 0,
                    full_bytes: text.len(),
                    streaming: false,
                    notice: None,
                    reference: format!("message-{index}"),
                });
                if self.conversation {
                    let failed = text.trim().eq_ignore_ascii_case("fail");
                    let notice = failed.then(|| "Sign in to Cursor on your computer or start a thread with another agent.".to_string());
                    self.snapshot.messages.push(MobileMessage {
                        at_ms: Some(bruhs_models::EpochMs::now().as_millis()),
                        duration_ms: None,
                        index: index + 1,
                        role: "assistant".into(),
                        text: notice.clone().unwrap_or_default(),
                        byte_offset: 0,
                        full_bytes: notice.as_ref().map_or(0, String::len),
                        streaming: !failed,
                        notice,
                        reference: format!("message-{}", index + 1),
                    });
                    self.sent_at = (!failed).then(std::time::Instant::now);
                    self.snapshot.thread.last_turn = Some(if failed {
                        MobileTurn::Failed
                    } else {
                        MobileTurn::Running {
                            started_at_ms: bruhs_models::EpochMs::now().as_millis(),
                        }
                    });
                    self.snapshot.thread.state = if failed {
                        MobileThreadState::Idle
                    } else {
                        MobileThreadState::Running
                    };
                }
            }
            MobileAction::Permission {
                thread_id,
                request_id,
                review_hash,
                turn_generation,
                ..
            } if thread_id == THREAD
                && self.snapshot.permission.as_ref().is_some_and(|r| {
                    &r.request_id == request_id
                        && &r.review_hash == review_hash
                        && r.turn_generation == *turn_generation
                }) =>
            {
                self.snapshot.permission = None;
                self.snapshot.thread.state = MobileThreadState::Idle;
            }
            MobileAction::AnswerQuestion {
                thread_id,
                request_id,
                review_hash,
                turn_generation,
                reply,
            } if thread_id == THREAD
                && self.snapshot.question.as_ref().is_some_and(|r| {
                    &r.request_id == request_id
                        && &r.review_hash == review_hash
                        && r.turn_generation == *turn_generation
                }) =>
            {
                if let MobileQuestionReply::Answer { answers } = reply {
                    if self
                        .snapshot
                        .question
                        .as_ref()
                        .is_none_or(|q| answers.len() != q.questions.len())
                        || answers
                            .iter()
                            .flat_map(|a| &a.attachments)
                            .any(|a| !self.attachments.contains(a))
                    {
                        return Err(MobileError::Invalid("Unknown answer or attachment".into()));
                    }
                }
                self.snapshot.question = None;
                self.snapshot.thread.needs_answer = false;
            }
            MobileAction::OpenLinkedDraft { target } => {
                self.sent_at = None;
                self.snapshot.messages.clear();
                if let Some(model) = &target.model {
                    self.snapshot.model.clone_from(model);
                    self.snapshot.thread.model.clone_from(model);
                }
                if let Some(project) = target.project_id {
                    self.snapshot.thread.project = if project == Uuid::from_u128(2) {
                        "Website"
                    } else {
                        "bruhs-ai"
                    }
                    .into();
                }
                self.links.insert(id);
            }
            _ => {
                return Err(MobileError::Conflict(
                    "This fixture request has changed.".into(),
                ));
            }
        }
        Ok(MobileCommandOutcome::Accepted { queued: false })
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let tmp = bruhs_os::temp::tempdir()?;
    let authority =
        MobileAuthority::open(tmp.path().join("devices.json"), MobileLaunch::isolated()).await?;
    let certs = std::env::var_os("BRUHS_MOBILE_FIXTURE_TLS").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mobile"),
        PathBuf::from,
    );
    // `--pinned`: Bruhs Connect on loopback, no CA. `--same-network`: Bruhs Connect on
    // this computer's networks at its `.local` name, for a real phone on the same Wi-Fi.
    let same_network = std::env::args().any(|arg| arg == "--same-network");
    let pinned = same_network || std::env::args().any(|arg| arg == "--pinned");
    let config = if pinned {
        let identity = MobileIdentity::load_or_create(&tmp.path().join("identity.json"))?;
        let (bind, origin) = if same_network {
            (
                std::net::SocketAddr::from((
                    std::net::Ipv6Addr::UNSPECIFIED,
                    bruhs_core::mobile::CONNECT_PORT,
                )),
                bruhs_core::mobile::same_network_origin(bruhs_core::mobile::CONNECT_PORT)?,
            )
        } else {
            ("127.0.0.1:0".parse()?, "https://localhost:0".parse()?)
        };
        MobileHostConfig {
            bind,
            origin,
            transport: MobileTransport::Pinned(identity),
        }
    } else {
        MobileHostConfig {
            bind: "127.0.0.1:0".parse()?,
            origin: "https://localhost:0".parse()?,
            transport: MobileTransport::DirectTls {
                certificate: certs.join("localhost.pem"),
                private_key: certs.join("localhost-test-key.pem"),
            },
        }
    };
    let (host, mut requests) = MobileHost::start(config, authority.clone()).await?;
    let offer = host.begin_pairing(
        [
            MobileScope::Read,
            MobileScope::Diff,
            MobileScope::Prompt,
            MobileScope::Approve,
            MobileScope::LinkedDrafts,
            MobileScope::Usage,
        ]
        .into(),
        Duration::from_secs(3600),
    )?;
    println!("{}", offer.url.as_str());
    tasks::start(std::env::args().any(|arg| arg == "--interrupt-first-task")).await?;
    let mut desktop = Desktop::new(std::env::args().any(|arg| arg == "--multi-select"))?;
    while let Some(request) = requests.recv().await {
        match request {
            MobilePending::Read {
                lease,
                read,
                respond,
            } => {
                let _ = respond.send(
                    lease
                        .with_scope(read.scope(), || desktop.read(read))
                        .and_then(|r| r),
                );
            }
            MobilePending::Command {
                lease,
                ticket,
                respond,
            } => {
                let _ = respond.send(authority.commit(&lease, &ticket, |action| {
                    desktop.dispatch(ticket.id(), action)
                }));
            }
            MobilePending::QuestionFile {
                lease,
                file,
                respond,
            } => {
                let result = lease
                    .with_scope(MobileScope::Prompt, || {
                        if file.upload.thread_id.as_str() != THREAD
                            || file.upload.question != 0
                            || !desktop.snapshot.question.as_ref().is_some_and(|q| {
                                file.upload.request_id == q.request_id
                                    && file.review_hash == q.review_hash
                                    && file.turn_generation == q.turn_generation
                            })
                        {
                            return Err(MobileError::Conflict("Question changed".into()));
                        }
                        if file.bytes.is_some() {
                            desktop.attachments.insert(file.upload.upload_id);
                        } else {
                            desktop.attachments.remove(&file.upload.upload_id);
                        }
                        Ok(())
                    })
                    .and_then(|r| r);
                let _ = respond.send(result);
            }
        }
    }
    Ok(())
}
