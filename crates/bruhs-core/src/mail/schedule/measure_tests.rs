//! Measurements of the automatic checks against the fake providers: requests
//! per idle hour and the clock time until new mail shows in the Inbox. The
//! assertion tests hold the spec's pass criteria; the ignored report prints
//! the full table.

use super::rig::{bounded, secs, Rig};
use crate::mail::outlook::{INBOX_RECHECK_PAGES, INBOX_TAIL_PAGES};
use bruhs_models::{connections::ServiceProvider, mail::MailBrowseQuery, InboxFilter};
use futures_util::{stream, StreamExt};
use std::{fmt::Write as _, future::Future, sync::atomic::Ordering::SeqCst, time::Duration};

/// One pace tier: the wait after a pass, before jitter.
#[derive(Clone, Copy, Debug)]
struct Tier {
    name: &'static str,
    active: bool,
    on_battery: bool,
    interval: Duration,
}

const TIERS: [Tier; 4] = [
    Tier {
        name: "active, AC",
        active: true,
        on_battery: false,
        interval: Duration::from_secs(60),
    },
    Tier {
        name: "active, battery",
        active: true,
        on_battery: true,
        interval: Duration::from_secs(120),
    },
    Tier {
        name: "background, AC",
        active: false,
        on_battery: false,
        interval: Duration::from_secs(300),
    },
    Tier {
        name: "background, battery",
        active: false,
        on_battery: true,
        interval: Duration::from_secs(900),
    },
];

const JITTER: f64 = 0.1;
/// Each further page of a pass waits this long, as does a pass that used up
/// its pages before it continues.
const PAGE_PAUSE: Duration = Duration::from_secs(2);
/// The longest a task sleeps before it notices a wake.
const SLICE: Duration = Duration::from_secs(30);
/// Folders per listing page in the fake, as Graph pages them.
const FOLDER_PAGE: usize = 10;
/// How long the machine sleeps before a wake sample.
const SLEEP: Duration = Duration::from_secs(7200);

#[derive(Clone, Copy, Debug)]
enum Mailbox {
    Gmail,
    Outlook { folders: usize },
}

impl Mailbox {
    fn provider(self) -> ServiceProvider {
        match self {
            Self::Gmail => ServiceProvider::Gmail,
            Self::Outlook { .. } => ServiceProvider::Outlook,
        }
    }

    fn name(self) -> String {
        match self {
            Self::Gmail => "Gmail".into(),
            Self::Outlook { folders: 1 } => "Outlook, 1 folder".into(),
            Self::Outlook { folders } => format!("Outlook, {folders} folders"),
        }
    }

    /// Pages in one pass that finds nothing new: Gmail's history page, or
    /// Outlook's folder listing, a delta page per other folder and the
    /// Inbox's: first, after every `INBOX_RECHECK_PAGES` pages of the pass's
    /// own, and before the last folder when `INBOX_TAIL_PAGES` pages have
    /// passed since.
    fn pages(self) -> usize {
        match self {
            Self::Gmail => 1,
            Self::Outlook { folders } => {
                let recheck = usize::try_from(INBOX_RECHECK_PAGES).unwrap();
                let tail_pages = usize::try_from(INBOX_TAIL_PAGES).unwrap();
                let own = folders.div_ceil(FOLDER_PAGE) + folders - 1;
                let rechecks = (own - 1) / recheck;
                let tail = usize::from(folders > 1 && (own - 1) % recheck >= tail_pages);
                own + 1 + rechecks + tail
            }
        }
    }

    /// Clock time from a pass's first page to its last.
    fn pass(self) -> Duration {
        PAGE_PAUSE * u32::try_from(self.pages() - 1).unwrap()
    }

    /// The pass criterion: one tier interval, at its longest jitter, plus
    /// one pass.
    fn bound(self, tier: Tier) -> Duration {
        tier.interval.mul_f64(1.0 + JITTER) + self.pass()
    }

    /// After a wake: the rest of one sleep slice plus one pass.
    fn wake_bound(self) -> Duration {
        SLICE + self.pass()
    }
}

/// A fixed-seed splitmix64, so every run injects mail at the same offsets.
struct Offsets(u64);

impl Offsets {
    fn below(&mut self, limit: Duration) -> Duration {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        let range = u64::try_from(limit.as_millis()).unwrap().max(1);
        Duration::from_millis(z % range)
    }
}

/// Marks the mailbox used again, as an open Inbox does, so an active tier
/// stays active however long the run takes in real time.
fn keep(rig: &Rig, tier: Tier) {
    if tier.active {
        rig.runtime.touch(rig.mailbox(0));
    }
}

/// A started scheduler for one seeded account in `tier`, past its first
/// check.
async fn started(mailbox: Mailbox, tier: Tier) -> Rig {
    let mut rig = Rig::new(mailbox.provider()).await;
    if let Mailbox::Outlook { folders } = mailbox {
        rig.script(0, |script| script.folders = folders);
    }
    rig.seed(0).await;
    rig.power.0.store(tier.on_battery, SeqCst);
    keep(&rig, tier);
    rig.start().await;
    rig.run_for(SLICE).await;
    rig
}

/// Provider requests over a span with no new mail. A pass is a run of
/// requests at most one page pause apart.
struct Idle {
    requests: usize,
    passes: usize,
    span: Duration,
}

impl Idle {
    fn per_pass(&self) -> f64 {
        ratio(self.requests, self.passes)
    }

    fn per_second(&self) -> f64 {
        ratio(self.requests, 1) / self.span.as_secs_f64()
    }

    fn per_hour(&self, count: usize) -> f64 {
        ratio(count, 1) * 3600.0 / self.span.as_secs_f64()
    }
}

fn ratio(count: usize, of: usize) -> f64 {
    f64::from(u32::try_from(count).unwrap()) / f64::from(u32::try_from(of.max(1)).unwrap())
}

async fn idle(mailbox: Mailbox, tier: Tier, span: Duration) -> Idle {
    let rig = started(mailbox, tier).await;
    let from = rig.clock.elapsed();
    let mut left = span;
    while !left.is_zero() {
        let chunk = left.min(secs(60));
        keep(&rig, tier);
        rig.run_for(chunk).await;
        left -= chunk;
    }
    let window = |at: &Duration| from < *at && *at <= from + span;
    let arrivals: Vec<Duration> = rig.arrivals(0).into_iter().filter(window).collect();
    // A pass's pages are one page pause apart; passes are a tier apart.
    let passes = arrivals
        .windows(2)
        .filter(|pair| pair[1] - pair[0] > PAGE_PAUSE)
        .count()
        + usize::from(!arrivals.is_empty());
    Idle {
        requests: arrivals.len(),
        passes,
        span,
    }
}

async fn shown(rig: &Rig, thread: &str) -> bool {
    let query = MailBrowseQuery {
        host_id: rig.runtime.host().as_str().into(),
        query: String::new(),
        filter: InboxFilter::Inbox,
        page: 0,
        expected_revision: None,
    };
    rig.runtime
        .browse(rig.mailbox(0).into(), query)
        .await
        .unwrap()
        .rows
        .iter()
        .any(|row| row.external_id == thread)
}

/// Clock time from a message reaching the provider until the Inbox shows
/// it, for `samples` messages, each after a seeded wait spread over one
/// whole cycle of passes. With `wake`, each message arrives while the
/// machine sleeps and is timed from the wake.
async fn visible(mailbox: Mailbox, tier: Tier, samples: usize, wake: bool) -> Vec<Duration> {
    let rig = started(mailbox, tier).await;
    let mut offsets = Offsets(0x5EED_0000 + tier.interval.as_secs());
    let cycle = mailbox.bound(tier);
    let mut delays = Vec::with_capacity(samples);
    for sample in 0..samples {
        keep(&rig, tier);
        rig.run_for(offsets.below(cycle)).await;
        let thread = format!("sample-{sample}");
        rig.script(0, |script| script.changed = vec![thread.clone()]);
        if wake {
            rig.clock.jump_wall(SLEEP);
        }
        let at = rig.clock.elapsed();
        while !shown(&rig, &thread).await {
            assert!(
                rig.clock.elapsed() - at <= cycle * 2,
                "{} {}: {thread} never showed",
                mailbox.name(),
                tier.name
            );
            rig.step().await;
        }
        delays.push(rig.clock.elapsed() - at);
        rig.script(0, |script| script.changed.clear());
    }
    delays
}

/// The nearest-rank median and the largest of `delays`.
fn spread(delays: &[Duration]) -> (Duration, Duration) {
    let mut sorted = delays.to_vec();
    sorted.sort();
    (
        sorted[sorted.len().div_ceil(2) - 1],
        sorted[sorted.len() - 1],
    )
}

/// Runs measurements a few at a time; each owns its rig and clock.
async fn together<T>(runs: Vec<impl Future<Output = T>>) -> Vec<T> {
    stream::iter(runs).buffered(8).collect().await
}

fn every_tier(mailbox: Mailbox) -> impl Iterator<Item = (Mailbox, Tier)> {
    TIERS.into_iter().map(move |tier| (mailbox, tier))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn gmail_idle_checks_cost_one_or_two_requests() {
    bounded(300, async {
        let runs = every_tier(Mailbox::Gmail)
            .map(|(mailbox, tier)| async move { (tier, idle(mailbox, tier, secs(1800)).await) });
        for (tier, idle) in together(runs.collect()).await {
            assert!(idle.passes >= 1, "{}: no checks", tier.name);
            assert!(
                (1.0..=2.0).contains(&idle.per_pass()),
                "{}: {} requests for {} checks",
                tier.name,
                idle.requests,
                idle.passes
            );
        }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn time_to_visible_mail_is_within_one_tier_plus_one_pass() {
    bounded(300, async {
        let runs = [Mailbox::Gmail, Mailbox::Outlook { folders: 1 }]
            .into_iter()
            .flat_map(every_tier)
            .flat_map(|(mailbox, tier)| [(mailbox, tier, false), (mailbox, tier, true)])
            .map(|(mailbox, tier, wake)| async move {
                let delays = visible(mailbox, tier, if wake { 2 } else { 3 }, wake).await;
                (mailbox, tier, wake, delays)
            });
        for (mailbox, tier, wake, delays) in together(runs.collect()).await {
            let bound = if wake {
                mailbox.wake_bound()
            } else {
                mailbox.bound(tier)
            };
            let (_, worst) = spread(&delays);
            assert!(
                worst <= bound,
                "{} {} wake={wake}: {delays:?} over {bound:?}",
                mailbox.name(),
                tier.name
            );
        }
    })
    .await;
}

/// New Inbox mail in a 200-folder Outlook account, active on AC, wherever
/// in a pass or the wait after it the mail arrives.
const INBOX_FIRST_BOUND: Duration = Duration::from_secs(80);

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn outlook_200_folders_shows_inbox_mail_within_one_check() {
    bounded(300, async {
        let mailbox = Mailbox::Outlook { folders: 200 };
        let delays = visible(mailbox, TIERS[0], 3, false).await;
        let (_, worst) = spread(&delays);
        assert!(
            worst <= INBOX_FIRST_BOUND,
            "{delays:?} over {INBOX_FIRST_BOUND:?}"
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn outlook_active_rate_stays_under_one_request_per_second() {
    bounded(300, async {
        let mailbox = Mailbox::Outlook { folders: 200 };
        let idle = idle(mailbox, TIERS[0], secs(600)).await;
        assert!(idle.passes >= 1, "no pass finished");
        assert!(
            idle.per_second() < 1.0,
            "{} requests in {:?}",
            idle.requests,
            idle.span
        );
    })
    .await;
}

fn seconds(duration: Duration) -> String {
    format!("{:.0} s", duration.as_secs_f64())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "measurement report; run explicitly"]
async fn measurement_report() {
    const SAMPLES: usize = 50;
    let mailboxes = [
        Mailbox::Gmail,
        Mailbox::Outlook { folders: 1 },
        Mailbox::Outlook { folders: 25 },
        Mailbox::Outlook { folders: 200 },
    ];
    let runs = mailboxes
        .into_iter()
        .flat_map(every_tier)
        .map(|(mailbox, tier)| async move {
            let (idle, delays, woken) = tokio::join!(
                idle(mailbox, tier, secs(3600)),
                visible(mailbox, tier, SAMPLES, false),
                visible(mailbox, tier, SAMPLES, true),
            );
            (mailbox, tier, idle, delays, woken)
        });
    let results = together(runs.collect()).await;
    let mut table = String::from(
        "| Mailbox | Tier | Requests/hour | Passes/hour | Requests/pass | Requests/s \
         | Visible p50 | Visible worst | Bound | After wake p50 | After wake worst | Wake bound |\n\
         |---|---|---|---|---|---|---|---|---|---|---|---|\n",
    );
    for (mailbox, tier, idle, delays, woken) in &results {
        let (p50, worst) = spread(delays);
        let (wake_p50, wake_worst) = spread(woken);
        writeln!(
            table,
            "| {} | {} | {:.0} | {:.1} | {:.1} | {:.3} | {} | {} | {} | {} | {} | {} |",
            mailbox.name(),
            tier.name,
            idle.per_hour(idle.requests),
            idle.per_hour(idle.passes),
            idle.per_pass(),
            idle.per_second(),
            seconds(p50),
            seconds(worst),
            seconds(mailbox.bound(*tier)),
            seconds(wake_p50),
            seconds(wake_worst),
            seconds(mailbox.wake_bound()),
        )
        .unwrap();
    }
    println!("{SAMPLES} samples per cell; one idle hour per row.\n{table}");
    for (mailbox, tier, idle, delays, woken) in &results {
        let name = format!("{} {}", mailbox.name(), tier.name);
        assert!(spread(delays).1 <= mailbox.bound(*tier), "{name}");
        assert!(spread(woken).1 <= mailbox.wake_bound(), "{name} after wake");
        if matches!(mailbox, Mailbox::Gmail) {
            assert!((1.0..=2.0).contains(&idle.per_pass()), "{name}");
        }
        if tier.active {
            assert!(idle.per_second() < 1.0, "{name}");
        }
    }
}
