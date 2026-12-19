use super::{Action, Conversation, Live, Sidebar, Thread};
use crate::EpochMs;
use bruhs_models::{
    agent::{AgentProvider, PermissionMode},
    Uuid,
};
use peel::Context;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

pub(super) const RESUME_PROMPT: &str = "Continue the interrupted task after the provider usage reset. Check what already completed before taking the next step.";
const LOOKUP: &str = "quota-lookup";
const RESET: &str = "quota-reset";
const TIMER: &str = "quota-resume";
const MAX_SLEEP_MS: i64 = 60_000;
const MISSED_MS: i64 = 86_400_000;

/// What a folder does with a thread whose turn hit a provider usage limit.
/// It has the shape of the desktop's saved `quota_prefs`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuotaPreferences {
    /// Snooze the thread until the provider's reset.
    pub snooze: bool,
    /// Continue the thread's session after the reset.
    pub resume: bool,
}

/// The host's usage-limit settings and provider readings. Both methods run
/// on a worker, never on the window thread.
pub trait QuotaHost: Send + Sync {
    /// The choices for threads in `project`, after the folder's overrides.
    fn preferences(&self, project: &Path) -> QuotaPreferences;
    /// The provider's next usage reset in Unix milliseconds, for a limit
    /// reported without one.
    fn reset(&self, provider: AgentProvider) -> Option<i64>;
}

impl super::DesktopServices {
    /// Hold, snooze and resume threads at a provider usage limit by the
    /// host's settings. Without it a limited turn releases its queue.
    #[must_use]
    pub fn with_quota(mut self, host: impl QuotaHost + 'static) -> Self {
        self.quota = Some(Arc::new(host));
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Recovery {
    request: Uuid,
    #[serde(skip)]
    generation: u64,
    reset_at: i64,
    model: String,
    session: String,
    project: String,
    worktree: Option<String>,
    permission: PermissionMode,
    effective_permission: PermissionMode,
    message_count: usize,
    started: i64,
    completed: i64,
}

#[derive(Default)]
pub(super) struct Limit {
    reported: Option<(u64, Option<i64>)>,
    recovery: Option<Recovery>,
    claiming: bool,
    dispatching: Option<(Recovery, u64)>,
}

#[derive(Default)]
pub(super) struct Service {
    pub(super) host: Option<Arc<dyn QuotaHost>>,
    asks: Vec<Ask>,
    busy: bool,
    resets: Vec<Answer>,
    resetting: bool,
    pub(super) clock: Option<Rc<dyn Fn() -> i64>>,
}

#[derive(Clone)]
pub(crate) struct Ask {
    key: u64,
    generation: u64,
    project: PathBuf,
    provider: AgentProvider,
    purpose: Purpose,
}

#[derive(Clone)]
enum Purpose {
    Finished { model: String, reset: Option<i64> },
    Claim(Uuid),
}

#[derive(Clone)]
pub(crate) struct Answer {
    ask: Ask,
    preferences: QuotaPreferences,
    reset: Option<i64>,
    looked: bool,
}

#[derive(Clone)]
pub(crate) enum Event {
    Looked(Vec<Answer>),
    Reset(Vec<Answer>),
    Due,
}

pub(super) fn decode_recoveries<'de, D>(input: D) -> Result<BTreeMap<String, Recovery>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let serde_json::Value::Object(entries) = serde_json::Value::deserialize(input)? else {
        return Ok(BTreeMap::new());
    };
    Ok(entries
        .into_iter()
        .filter_map(|(id, entry)| Some((id, serde_json::from_value(entry).ok()?)))
        .collect())
}

fn resumable(provider: AgentProvider) -> bool {
    matches!(provider, AgentProvider::Codex | AgentProvider::Claude)
}

impl Ask {
    fn answer(self, host: &dyn QuotaHost) -> Answer {
        Answer {
            preferences: host.preferences(&self.project),
            ask: self,
            reset: None,
            looked: false,
        }
    }
}

impl Answer {
    fn looked_up(self, host: &dyn QuotaHost) -> Self {
        Self {
            reset: host.reset(self.ask.provider),
            looked: true,
            ..self
        }
    }
}

impl Service {
    pub(super) fn now(&self) -> i64 {
        self.clock
            .as_ref()
            .map_or_else(|| EpochMs::now().as_millis(), |now| now())
    }

    fn pump(&mut self, cx: &mut Context<Action>) {
        let Some(host) = self.host.clone() else {
            self.asks.clear();
            return self.resets.clear();
        };
        if !self.busy && !self.asks.is_empty() {
            let asks = std::mem::take(&mut self.asks);
            let host = host.clone();
            self.busy = cx.submit(LOOKUP, move || {
                Action::Quota(Event::Looked(
                    asks.into_iter().map(|ask| ask.answer(&*host)).collect(),
                ))
            });
        }
        if !self.resetting && !self.resets.is_empty() {
            let pending = std::mem::take(&mut self.resets);
            self.resetting = cx.submit(RESET, move || {
                Action::Quota(Event::Reset(
                    pending
                        .into_iter()
                        .map(|answer| answer.looked_up(&*host))
                        .collect(),
                ))
            });
        }
    }
}

impl Recovery {
    fn for_turn(
        state: &Conversation,
        thread: &Thread,
        permission: PermissionMode,
        reset_at: i64,
        generation: u64,
    ) -> Option<Self> {
        let (started, completed, message_count) = thread.reply.failed_turn()?;
        let (started, completed) = (started?, completed?);
        let session = state.session.as_ref().filter(|id| !id.is_empty())?;
        if completed >= reset_at
            || state.import_history
            || state.desktop_history
            || state.session_provider != Some(AgentProvider::for_model(&thread.model.id))
        {
            return None;
        }
        Some(Self {
            request: Uuid::new_v4(),
            generation,
            reset_at,
            model: thread.model.id.clone(),
            session: session.clone(),
            project: thread.reply.project_path().to_owned(),
            worktree: thread.reply.place().worktree.clone(),
            permission,
            effective_permission: super::roles::narrowed(permission, state),
            message_count,
            started,
            completed,
        })
    }

    fn matches(&self, state: &Conversation, thread: &Thread, permission: PermissionMode) -> bool {
        state
            .session_provider
            .is_some_and(|p| resumable(p) && p == AgentProvider::for_model(&self.model))
            && state.session.as_ref() == Some(&self.session)
            && !state.import_history
            && !state.desktop_history
            && thread.model.id == self.model
            && state.quota_turn(self.generation)
            && permission == self.permission
            && super::roles::narrowed(permission, state) == self.effective_permission
            && thread.reply.project_path() == self.project
            && self.worktree == thread.reply.place().worktree
            && self.reset_at > self.completed
            && !thread.shelf.settled
            && thread.reply.failed_turn()
                == Some((Some(self.started), Some(self.completed), self.message_count))
    }
}

impl Conversation {
    pub(super) fn limited(&mut self, reset: Option<i64>) {
        let generation = self.generation;
        let reset = match self.quota.reported.filter(|(g, _)| *g == generation) {
            Some((_, previous)) => match (previous, reset) {
                (Some(a), Some(b)) => Some(a.max(b)),
                (previous, latest) => previous.or(latest),
            },
            None => reset,
        };
        self.quota.reported = Some((generation, reset));
    }

    fn quota_turn(&self, generation: u64) -> bool {
        self.generation == generation && self.running.is_none()
    }

    fn armed(&self) -> Option<&Recovery> {
        self.quota
            .recovery
            .as_ref()
            .filter(|r| self.quota_turn(r.generation))
    }

    fn composer_clear(&self, thread: &Thread) -> bool {
        !self.held
            && self.queue.is_empty()
            && !self.editing()
            && self.reviews.is_empty()
            && thread.draft.is_empty()
            && thread.files.is_empty()
            && thread.chips.is_empty()
    }

    pub(super) fn restore_quota(
        &mut self,
        saved: Option<Recovery>,
        thread: &Thread,
        permission: PermissionMode,
    ) {
        let Some(mut recovery) = saved else { return };
        recovery.generation = self.generation;
        if recovery.matches(self, thread, permission) {
            self.quota.reported = Some((recovery.generation, Some(recovery.reset_at)));
            self.quota.recovery = Some(recovery);
        }
    }
}

impl Live {
    pub(super) fn drain_unless_limited(
        &mut self,
        id: &str,
        thread: &mut Thread,
        cx: &mut Context<Action>,
    ) {
        let limit = self
            .conversations
            .get(&thread.key)
            .and_then(|state| state.quota.reported.filter(|(g, _)| *g == state.generation));
        let Some((generation, reset)) = limit.filter(|_| self.quota.host.is_some()) else {
            return self.drain(id, thread, cx);
        };
        self.quota.asks.push(Ask {
            key: thread.key,
            generation,
            project: thread.reply.settings_path().into(),
            provider: AgentProvider::for_model(&thread.model.id),
            purpose: Purpose::Finished {
                model: thread.model.id.clone(),
                reset,
            },
        });
        self.quota.pump(cx);
    }

    pub(crate) fn arm_quota(&self, cx: &mut Context<Action>) {
        let next = self
            .conversations
            .values()
            .filter(|state| !state.quota.claiming)
            .filter_map(Conversation::armed)
            .map(|r| r.reset_at)
            .min();
        match next {
            Some(at) => {
                let wait = at.saturating_sub(self.quota.now()).clamp(0, MAX_SLEEP_MS);
                cx.after(
                    TIMER,
                    Duration::from_millis(u64::try_from(wait).unwrap_or(0)),
                    Action::Quota(Event::Due),
                );
            }
            None => cx.cancel(TIMER),
        }
    }

    pub(crate) fn limit_notice(&self, thread: &Thread) -> Option<String> {
        let state = self.conversations.get(&thread.key)?;
        let (generation, reset) = state.quota.reported?;
        if !state.quota_turn(generation) || reset.is_some_and(|ms| ms <= self.quota.now()) {
            return None;
        }
        Some(
            reset
                .and_then(|ms| {
                    bruhs_ui::calendar::wall_clock_from_instant(
                        ms,
                        bruhs_ui::calendar::local_offset_minutes_east,
                    )
                })
                .map_or_else(
                    || "Usage limit reached".into(),
                    |at| {
                        format!(
                            "Usage limit resets {}",
                            at.format(bruhs_ui::clock_format::pattern())
                        )
                    },
                ),
        )
    }

    pub(super) fn saved_quota(&self, sidebar: &Sidebar) -> BTreeMap<String, Recovery> {
        self.conversations
            .iter()
            .filter_map(|(&key, state)| {
                let id = sidebar.id(key);
                let recovery = state.armed()?;
                sidebar
                    .threads
                    .contains_key(id)
                    .then(|| (id.to_owned(), recovery.clone()))
            })
            .collect()
    }

    fn may_resume(&self, recovery: &Recovery, thread: &Thread) -> bool {
        self.conversations.get(&thread.key).is_some_and(|state| {
            recovery.matches(state, thread, self.access_for(thread).mode())
                && state.composer_clear(thread)
        }) && self.can_send(thread)
    }
}

impl Sidebar {
    pub(crate) fn quota_event(&mut self, event: Event, cx: &mut Context<Action>) {
        match event {
            Event::Looked(answers) => {
                if let Some(live) = &mut self.live {
                    live.quota.busy = false;
                }
                self.quota_answers(answers, cx);
            }
            Event::Reset(answers) => {
                if let Some(live) = &mut self.live {
                    live.quota.resetting = false;
                }
                self.quota_answers(answers, cx);
            }
            Event::Due => self.quota_due(cx),
        }
        self.refresh_shelves();
    }

    fn quota_answers(&mut self, answers: Vec<Answer>, cx: &mut Context<Action>) {
        for answer in answers {
            match answer.ask.purpose.clone() {
                Purpose::Finished { model, reset } => {
                    self.quota_finished(answer, &model, reset, cx);
                }
                Purpose::Claim(request) => self.quota_claimed(&answer, request, cx),
            }
        }
        if let Some(live) = &mut self.live {
            live.quota.pump(cx);
        }
    }

    pub(crate) fn arm_quota(&self, cx: &mut Context<Action>) {
        if let Some(live) = &self.live {
            live.arm_quota(cx);
        }
    }

    pub(crate) fn cancel_quota(&mut self, key: u64, cx: &mut Context<Action>) {
        let Some(live) = &mut self.live else { return };
        let Some(state) = live.conversations.get_mut(&key) else {
            return;
        };
        let armed = state.quota.recovery.take().is_some();
        let dispatching = state.quota.dispatching.take().is_some();
        if armed || dispatching {
            live.arm_quota(cx);
            self.schedule_checkpoint(cx, false);
        }
    }

    fn quota_finished(
        &mut self,
        answer: Answer,
        model: &str,
        reported: Option<i64>,
        cx: &mut Context<Action>,
    ) {
        let Ask {
            key, generation, ..
        } = answer.ask;
        let id = self.id(key).to_owned();
        let Some(live) = &mut self.live else { return };
        let Some(thread) = self.threads.get_mut(&id) else {
            return;
        };
        if !live
            .conversations
            .get(&key)
            .is_some_and(|state| state.quota_turn(generation))
        {
            return;
        }
        let prefs = answer.preferences;
        if prefs == QuotaPreferences::default() {
            live.drain(&id, thread, cx);
            return self.schedule_checkpoint(cx, false);
        }
        if thread.reply.failed_turn().is_none()
            || !resumable(AgentProvider::for_model(&thread.model.id))
            || thread.model.id != model
        {
            return;
        }
        let Some(at) = reported.or(answer.reset) else {
            if !answer.looked {
                live.quota.resets.push(answer);
            }
            return;
        };
        let delay = at.saturating_sub(live.quota.now());
        if delay < -MISSED_MS || thread.shelf.settled {
            return;
        }
        let permission = live.access_for(thread).mode();
        let state = live.conversations.get_mut(&key).expect("limited thread");
        let recovery = prefs
            .resume
            .then(|| Recovery::for_turn(state, thread, permission, at, generation))
            .flatten();
        let armed = recovery.is_some();
        if let Some(recovery) = recovery {
            state.quota.recovery = Some(recovery);
            live.arm_quota(cx);
        }
        let snooze = prefs.snooze && delay > 0;
        if snooze {
            thread.shelf.snoozed_until_ms = Some(at);
            self.shelf_changed(&id, cx);
        }
        if snooze || armed {
            self.schedule_checkpoint(cx, false);
        }
    }

    fn quota_due(&mut self, cx: &mut Context<Action>) {
        let Some(live) = &mut self.live else { return };
        let now = live.quota.now();
        let mut dropped = false;
        let host = live.quota.host.is_some();
        for (&key, state) in &mut live.conversations {
            let Some(recovery) = &state.quota.recovery else {
                continue;
            };
            if !host || !state.quota_turn(recovery.generation) {
                state.quota.recovery = None;
                dropped = true;
                continue;
            }
            if recovery.reset_at > now || state.quota.claiming {
                continue;
            }
            state.quota.claiming = true;
            live.quota.asks.push(Ask {
                key,
                generation: recovery.generation,
                project: recovery.project.clone().into(),
                provider: AgentProvider::for_model(&recovery.model),
                purpose: Purpose::Claim(recovery.request),
            });
        }
        live.quota.pump(cx);
        live.arm_quota(cx);
        if dropped {
            self.schedule_checkpoint(cx, false);
        }
    }

    fn quota_claimed(&mut self, answer: &Answer, request: Uuid, cx: &mut Context<Action>) {
        let key = answer.ask.key;
        let id = self.id(key).to_owned();
        let Some(live) = &mut self.live else { return };
        let Some(state) = live.conversations.get_mut(&key) else {
            return;
        };
        state.quota.claiming = false;
        let Some(recovery) = state.quota.recovery.take_if(|r| r.request == request) else {
            return live.arm_quota(cx);
        };
        let ready = answer.preferences.resume
            && self
                .threads
                .get(&id)
                .is_some_and(|thread| live.may_resume(&recovery, thread));
        let receipt = live.recovery.as_ref().map(super::recovery::Recovery::saved);
        live.arm_quota(cx);
        self.schedule_checkpoint(cx, false);
        match (ready, receipt) {
            (true, Some(receipt)) => {
                let state = live_state(self, key);
                state.quota.dispatching = Some((recovery, receipt));
            }
            (true, None) => self.resume_limited(key, &recovery, cx),
            (false, _) => {}
        }
    }

    pub(crate) fn dispatch_saved_quota(&mut self, cx: &mut Context<Action>) {
        let Some(live) = &mut self.live else { return };
        let Some(saved) = live.recovery.as_ref().map(super::recovery::Recovery::saved) else {
            return;
        };
        let due: Vec<_> = live
            .conversations
            .iter_mut()
            .filter(|(_, state)| {
                state
                    .quota
                    .dispatching
                    .as_ref()
                    .is_some_and(|(_, receipt)| saved > *receipt)
            })
            .filter_map(|(&key, state)| Some((key, state.quota.dispatching.take()?.0)))
            .collect();
        for (key, recovery) in due {
            self.resume_limited(key, &recovery, cx);
        }
    }

    fn resume_limited(&mut self, key: u64, recovery: &Recovery, cx: &mut Context<Action>) {
        let id = self.id(key).to_owned();
        let Some(live) = &mut self.live else { return };
        let Some(thread) = self.threads.get_mut(&id) else {
            return;
        };
        if live.may_resume(recovery, thread) {
            live.launch(&id, thread, RESUME_PROMPT.into(), Vec::new(), cx);
            self.refresh_shelves();
            self.schedule_checkpoint(cx, false);
        }
    }
}

fn live_state(sidebar: &mut Sidebar, key: u64) -> &mut Conversation {
    sidebar
        .live
        .as_mut()
        .and_then(|live| live.conversations.get_mut(&key))
        .expect("claimed thread")
}
