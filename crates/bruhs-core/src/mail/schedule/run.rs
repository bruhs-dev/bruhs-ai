//! The server's automatic checks: a supervisor keeps one task per connected
//! mail account, and each task checks its mailbox when `pace` says so. Every
//! page goes through `MailRuntime::sync_page`, so scheduled checks share pages
//! with manual refreshes and routines and never restart a scan.

mod account;

use super::clock::{Clock, Power};
use crate::connections::Connections;
use crate::mail::{gmail::GmailClient, outlook::OutlookClient, MailRuntime};
use account::AccountTask;
use bruhs_models::connections::{ConnectionState, ServiceProvider};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};
use tokio::{
    sync::Notify,
    task::{AbortHandle, JoinSet},
};

/// Connections are listed this often even when nothing signals a change.
const RELIST: Duration = Duration::from_secs(60);
/// Cache writes signal constantly while syncing; list at most this often.
const RELIST_DEBOUNCE: Duration = Duration::from_secs(5);
const FIRST_CHECK_MS: u64 = 5_000;
const FIRST_CHECK_SPREAD_MS: u64 = 25_000;

/// Checks connected Gmail and Outlook accounts automatically. Clones share
/// one state, so the server keeps a handle after `start(scheduler.clone())`.
#[derive(Clone)]
pub struct MailScheduler(Arc<Shared>);

struct Shared {
    runtime: MailRuntime,
    connections: Connections,
    gmail: Arc<GmailClient>,
    outlook: Arc<OutlookClient>,
    clock: Arc<dyn Clock>,
    power: Arc<dyn Power>,
    /// The `check_now` signal of each mailbox's task.
    hurry: Mutex<HashMap<String, Arc<Notify>>>,
    /// The task allowed to report each mailbox's status, so a cancelled task
    /// never overwrites its replacement's.
    reporters: Mutex<HashMap<String, u64>>,
    relist: Notify,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Account {
    provider: ServiceProvider,
    id: String,
    mailbox: String,
    account: Option<String>,
}

struct Running {
    account: Account,
    task: AbortHandle,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The first check of task `index` among `count` started together: 5–30 s
/// out, each in its own part of that range so no two start together.
fn stagger(index: usize, count: usize) -> Duration {
    let count = u64::try_from(count.max(1)).unwrap_or(1);
    let index = u64::try_from(index).unwrap_or(0).min(count - 1);
    let width = (FIRST_CHECK_SPREAD_MS / count).max(1);
    let offset = usize::try_from(width).map_or(0, bruhs_random::below);
    let offset = u64::try_from(offset).unwrap_or(0);
    Duration::from_millis(FIRST_CHECK_MS + index * width + offset)
}

impl MailScheduler {
    pub fn new(
        runtime: MailRuntime,
        connections: Connections,
        gmail: Arc<GmailClient>,
        outlook: Arc<OutlookClient>,
        clock: Arc<dyn Clock>,
        power: Arc<dyn Power>,
    ) -> Self {
        Self(Arc::new(Shared {
            runtime,
            connections,
            gmail,
            outlook,
            clock,
            power,
            hurry: Mutex::default(),
            reporters: Mutex::default(),
            relist: Notify::new(),
        }))
    }

    /// Runs the supervisor until the returned task is aborted, which also
    /// cancels every account task.
    pub fn start(self) -> tokio::task::JoinHandle<()> {
        tokio::spawn(supervise(self.0))
    }

    /// Check `mailbox` as soon as pace rules allow (skips the tier wait, never
    /// a stop, manual-only, first-scan pause, retry-delay floor or busy yield).
    /// Wake uses it now; push notifications and live updates use it later.
    pub fn check_now(&self, mailbox: &str) {
        if let Some(hurry) = lock(&self.0.hurry).get(mailbox) {
            hurry.notify_one();
        }
    }
}

#[cfg(test)]
impl MailScheduler {
    /// How many account tasks are running.
    pub(super) fn tasks(&self) -> usize {
        lock(&self.0.reporters).len()
    }
}

async fn supervise(shared: Arc<Shared>) {
    let mut changes = shared.runtime.subscribe();
    let mut tasks = JoinSet::new();
    let mut running: HashMap<(ServiceProvider, String), Running> = HashMap::new();
    let mut token = 0_u64;
    loop {
        reconcile(&shared, &mut tasks, &mut running, &mut token).await;
        let listed = shared.clock.instant();
        let mut periodic = shared.clock.sleep(RELIST);
        loop {
            tokio::select! {
                () = &mut periodic => break,
                changed = changes.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    break;
                }
                () = shared.relist.notified() => break,
                Some(joined) = tasks.join_next(), if !tasks.is_empty() => {
                    // A task only ends by panicking or being aborted; list again
                    // to replace a panicked one.
                    if joined.is_err_and(|error| error.is_panic()) {
                        running.retain(|_, run| !run.task.is_finished());
                        break;
                    }
                }
            }
        }
        drop(periodic);
        let since = shared.clock.instant().saturating_duration_since(listed);
        if since < RELIST_DEBOUNCE {
            shared.clock.sleep(RELIST_DEBOUNCE - since).await;
        }
    }
}

async fn reconcile(
    shared: &Arc<Shared>,
    tasks: &mut JoinSet<()>,
    running: &mut HashMap<(ServiceProvider, String), Running>,
    token: &mut u64,
) {
    // A listing that fails leaves every task as it is until the next one.
    let Ok(rows) = shared.connections.list().await else {
        return;
    };
    // Accounts still saved, connected or not: a stopped check's status (its
    // sign-in or permission error) stays until the account is removed.
    let listed: HashSet<String> = rows
        .iter()
        .filter(|row| row.provider.multi_account())
        .filter_map(|row| row.mailbox_id.clone())
        .collect();
    let wanted: HashMap<(ServiceProvider, String), Account> = rows
        .into_iter()
        .filter(|row| row.provider.multi_account() && row.state == ConnectionState::Connected)
        .filter_map(|row| {
            let (id, mailbox) = (row.id?, row.mailbox_id?);
            let account = Account {
                provider: row.provider,
                id: id.clone(),
                mailbox,
                account: row.account,
            };
            Some(((row.provider, id), account))
        })
        .collect();
    let mut ended = Vec::new();
    running.retain(|key, run| {
        let keep = wanted
            .get(key)
            .is_some_and(|account| account.mailbox == run.account.mailbox);
        if !keep {
            run.task.abort();
            ended.push(run.account.mailbox.clone());
        }
        keep
    });
    let mut fresh: Vec<_> = wanted
        .into_iter()
        .filter(|(key, _)| !running.contains_key(key))
        .collect();
    fresh.sort_by(|a, b| a.0.cmp(&b.0));
    let count = fresh.len();
    for (index, (key, account)) in fresh.into_iter().enumerate() {
        *token += 1;
        let hurry = Arc::new(Notify::new());
        lock(&shared.hurry).insert(account.mailbox.clone(), hurry.clone());
        lock(&shared.reporters).insert(account.mailbox.clone(), *token);
        let task = AccountTask {
            shared: shared.clone(),
            account: account.clone(),
            token: *token,
            hurry,
        };
        let first = shared.clock.instant() + stagger(index, count);
        let handle = tasks.spawn(task.run(first));
        running.insert(
            key,
            Running {
                account,
                task: handle,
            },
        );
    }
    for mailbox in ended {
        if running.values().any(|run| run.account.mailbox == mailbox) {
            continue;
        }
        lock(&shared.hurry).remove(&mailbox);
        // Under the reporters lock, so the cancelled task cannot report after.
        lock(&shared.reporters).remove(&mailbox);
    }
    let reporters = lock(&shared.reporters);
    for status in shared.runtime.schedule_status() {
        if !listed.contains(&status.mailbox_id) && !reporters.contains_key(&status.mailbox_id) {
            shared.runtime.forget_schedule_status(&status.mailbox_id);
        }
    }
    drop(reporters);
}

#[cfg(test)]
mod tests {
    use super::{account::jitter, stagger, FIRST_CHECK_MS, FIRST_CHECK_SPREAD_MS};
    use std::time::Duration;

    #[test]
    fn jitter_and_first_checks_stay_in_range() {
        for _ in 0..1000 {
            assert!((-0.1..=0.1).contains(&jitter()));
        }
        let (low, high) = (
            Duration::from_millis(FIRST_CHECK_MS),
            Duration::from_millis(FIRST_CHECK_MS + FIRST_CHECK_SPREAD_MS),
        );
        for count in 1..=40 {
            let mut previous = Duration::ZERO;
            for index in 0..count {
                let first = stagger(index, count);
                assert!(low <= first && first < high, "{index}/{count}: {first:?}");
                assert!(first > previous, "{index}/{count}: {first:?}");
                previous = first;
            }
        }
    }
}
