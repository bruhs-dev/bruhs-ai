//! One account's task: wait as `pace` says, then check its mailbox page by
//! page, giving way to interactive work between pages.

use super::{lock, Account, Shared};
use crate::mail::{
    schedule::pace::{classify, tier, woke, Decision, Inputs, Outcome, Pace, StopReason},
    MailError, SyncClient, SyncError,
};
use bruhs_models::{
    connections::ServiceProvider,
    mail::{GmailSyncRequest, MailCheckState, MailScanState, MailSyncSchedule},
};
use std::{
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};
use tokio::sync::Notify;

/// A mailbox used within this long counts as active.
const ACTIVE_WINDOW: Duration = Duration::from_secs(600);
/// The longest a task waits before looking at its inputs again.
const SLICE: Duration = Duration::from_secs(30);
const MAX_PAGES: usize = 20;
const PAGE_PAUSE: Duration = Duration::from_secs(2);

/// When the next check may run.
enum Plan {
    /// Due at `at`. `skippable` waits may be cut short by `check_now` or a
    /// wake; a retry-delay floor or a busy yield may not. `caught_up` is when
    /// a check that caught up chose this wait, so opening the mailbox can
    /// bring it in to the active tier; every other wait keeps its length.
    Due {
        at: Instant,
        skippable: bool,
        caught_up: Option<Instant>,
    },
    /// Never checks again unless the saved cursor moves away from `cursor`:
    /// a manual refresh or explicit restart succeeded.
    Stopped { cursor: Option<String> },
}

impl Plan {
    fn due(at: Instant) -> Self {
        Self::Due {
            at,
            skippable: true,
            caught_up: None,
        }
    }

    fn hurry(&mut self, now: Instant) {
        if let Self::Due {
            at,
            skippable: true,
            ..
        } = self
        {
            *at = now;
        }
    }

    /// The mailbox just became active: a caught-up wait chosen for the
    /// background tier ends one active interval after that check instead.
    fn activate(&mut self, inputs: &Inputs) {
        if let Self::Due {
            at,
            caught_up: Some(since),
            ..
        } = self
        {
            *at = (*at).min(*since + tier(inputs));
        }
    }
}

fn wall_ms(time: SystemTime) -> i64 {
    time.duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        })
}

/// A fraction in [-0.1, 0.1], in steps of 0.00001.
pub(super) fn jitter() -> f64 {
    let steps = u32::try_from(bruhs_random::below(20_001)).unwrap_or(10_000);
    f64::from(steps) / 100_000.0 - 0.1
}

pub(super) struct AccountTask {
    pub(super) shared: Arc<Shared>,
    pub(super) account: Account,
    pub(super) token: u64,
    pub(super) hurry: Arc<Notify>,
}

/// What a status report needs beyond the inputs.
#[derive(Default)]
struct History {
    last_check_ms: Option<i64>,
    last_error: Option<String>,
    reported: Option<MailSyncSchedule>,
}

impl AccountTask {
    pub(super) async fn run(self, first: Instant) {
        let clock = self.shared.clock.clone();
        let mut changes = self.shared.runtime.subscribe();
        let mut pace = Pace::default();
        let mut plan = Plan::due(first);
        let mut history = History::default();
        let mut mark = (clock.wall(), clock.instant());
        let mut was_active = false;
        loop {
            let (wall, now) = (clock.wall(), clock.instant());
            let slept = wall.duration_since(mark.0).unwrap_or_default();
            if woke(slept, now.saturating_duration_since(mark.1)) {
                plan.hurry(now);
            }
            mark = (wall, now);
            let inputs = self.inputs().await;
            if inputs.active && !was_active {
                plan.activate(&inputs);
            }
            was_active = inputs.active;
            if let Plan::Stopped { cursor } = &plan {
                if self.cursor().await.is_ok_and(|saved| saved != *cursor) {
                    pace = Pace::default();
                    plan = Plan::due(now);
                }
            }
            let (state, next) = match &plan {
                Plan::Stopped { .. } => (MailCheckState::Stopped, None),
                Plan::Due { at, .. } => match pace.gate(&inputs) {
                    Some(Decision::ManualOnly) => (MailCheckState::ManualOnly, None),
                    Some(_) => (MailCheckState::Paused, None),
                    None if *at <= now => {
                        plan = self.check(&mut pace, &inputs, &mut history).await;
                        continue;
                    }
                    None => (MailCheckState::Waiting, Some(*at)),
                },
            };
            self.report(&inputs, state, next, &mut history);
            let slice = next.map_or(SLICE, |at| at.saturating_duration_since(now).min(SLICE));
            tokio::select! {
                () = clock.sleep(slice) => {}
                changed = changes.changed() => {
                    if changed.is_err() {
                        return;
                    }
                }
                () = self.hurry.notified() => plan.hurry(clock.instant()),
            }
        }
    }

    async fn inputs(&self) -> Inputs {
        let runtime = &self.shared.runtime;
        let mailbox = &self.account.mailbox;
        // An unreadable cache never starts a check: it reads as not started.
        Inputs {
            automatic: runtime.automatic(mailbox).await.unwrap_or(true),
            scan: runtime
                .scan_state(self.account.provider, mailbox)
                .await
                .unwrap_or(MailScanState::NotStarted),
            active: runtime
                .active_since(mailbox)
                .is_some_and(|at| at.elapsed() < ACTIVE_WINDOW),
            on_battery: self.shared.power.on_battery(),
            jitter: jitter(),
        }
    }

    async fn cursor(&self) -> Result<Option<String>, MailError> {
        self.shared
            .runtime
            .saved_cursor(self.account.provider, &self.account.mailbox)
            .await
    }

    fn report(
        &self,
        inputs: &Inputs,
        state: MailCheckState,
        next: Option<Instant>,
        history: &mut History,
    ) {
        let clock = &self.shared.clock;
        let next_check_ms = next.map(|at| {
            let wait = at.saturating_duration_since(clock.instant());
            wall_ms(clock.wall()).saturating_add(i64::try_from(wait.as_millis()).unwrap_or(0))
        });
        let status = MailSyncSchedule {
            mailbox_id: self.account.mailbox.clone(),
            provider: self.account.provider,
            account: self.account.account.clone(),
            automatic: inputs.automatic,
            active: inputs.active,
            scan: inputs.scan,
            state,
            last_check_ms: history.last_check_ms,
            next_check_ms,
            last_error: history.last_error.clone(),
        };
        if history.reported.as_ref() == Some(&status) {
            return;
        }
        let reporters = lock(&self.shared.reporters);
        if reporters.get(&self.account.mailbox) == Some(&self.token) {
            self.shared.runtime.set_schedule_status(status.clone());
        }
        drop(reporters);
        history.reported = Some(status);
    }

    /// Runs one check and decides when the next may run.
    async fn check(&self, pace: &mut Pace, inputs: &Inputs, history: &mut History) -> Plan {
        self.report(inputs, MailCheckState::Checking, None, history);
        let mut updated = 0;
        let result = self.pages(pace, &mut updated).await;
        if updated > 0 {
            self.shared.runtime.announce_new_mail(&self.account.mailbox);
        }
        history.last_check_ms = Some(wall_ms(self.shared.clock.wall()));
        let outcome = match result {
            Ok(outcome) => {
                if outcome != Outcome::Yielded {
                    history.last_error = None;
                }
                outcome
            }
            Err(error) => {
                // The errors' own text: provider bodies never reach it.
                history.last_error = Some(error.to_string());
                classify(&error)
            }
        };
        let now = self.shared.clock.instant();
        if let Outcome::Stop(reason) = outcome {
            if reason == StopReason::MailboxChanged {
                self.shared.relist.notify_one();
            }
            return Plan::Stopped {
                cursor: self.cursor().await.unwrap_or_default(),
            };
        }
        let mut inputs = self.inputs().await;
        let floor = matches!(outcome, Outcome::Throttled { .. } | Outcome::Yielded);
        if floor {
            // A retry delay or busy yield outlasts the gates: decide it as if
            // they passed, so the throttle count advances and the floor is
            // kept. The loop's own gate still pauses until they do.
            inputs.automatic = true;
            inputs.scan = MailScanState::Complete;
        }
        match pace.next(&outcome, &inputs) {
            Decision::After(wait) => Plan::Due {
                at: now + wait,
                skippable: !floor,
                caught_up: matches!(outcome, Outcome::CaughtUp { .. }).then_some(now),
            },
            // Resume as soon as the setting, power or scan allows.
            Decision::Paused | Decision::ManualOnly => Plan::due(now),
            Decision::Stopped(_) => Plan::Stopped {
                cursor: self.cursor().await.unwrap_or_default(),
            },
        }
    }

    /// Fetches pages until caught up, for at most `MAX_PAGES`. Gives way to
    /// interactive work and to the pace gates before every page.
    async fn pages(&self, pace: &Pace, updated: &mut usize) -> Result<Outcome, Arc<SyncError>> {
        let shared = &self.shared;
        let request = GmailSyncRequest {
            host_id: shared.runtime.host().as_str().into(),
            connection_id: self.account.id.clone(),
            mailbox_id: Some(self.account.mailbox.clone()),
            restart: false,
        };
        for page in 0..MAX_PAGES {
            if page > 0 {
                shared.clock.sleep(PAGE_PAUSE).await;
                if pace.gate(&self.inputs().await).is_some() {
                    return Ok(Outcome::Unfinished { updated: *updated });
                }
            }
            if shared
                .connections
                .busy(self.account.provider, &self.account.id)
                .await
            {
                return Ok(Outcome::Yielded);
            }
            let client = match self.account.provider {
                ServiceProvider::Gmail => SyncClient::Gmail(&shared.gmail),
                _ => SyncClient::Outlook(&shared.outlook),
            };
            let result = shared
                .runtime
                .sync_page(&shared.connections, client, &request)
                .await?;
            *updated += result.threads_updated;
            if result.caught_up {
                return Ok(Outcome::CaughtUp { updated: *updated });
            }
        }
        Ok(Outcome::Unfinished { updated: *updated })
    }
}
