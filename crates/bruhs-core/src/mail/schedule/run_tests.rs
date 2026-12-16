//! The scheduler against a fake Gmail and Outlook on loopback, driven by a
//! manual clock and power source. Provider requests are real HTTP and take
//! real time; the scheduler's waits only move when a test advances the clock.

use super::rig::{bounded, eventually, secs, Hits, Rig, Script};
use crate::mail::{CursorScope, SyncBatch};
use bruhs_models::{
    apps::AppQuery,
    connections::ServiceProvider,
    mail::{GmailSyncRequest, MailCheckState, MailScanState},
};
use std::{sync::atomic::Ordering::SeqCst, time::Duration};

#[tokio::test]
async fn checks_follow_the_active_and_background_tiers() {
    bounded(300, async {
        // (active, on battery, fewest and most checks in the next 10 min).
        let tiers = [
            (true, false, 8, 11),
            (true, true, 4, 5),
            (false, false, 1, 2),
            (false, true, 0, 0),
        ];
        for provider in [ServiceProvider::Gmail, ServiceProvider::Outlook] {
            for (active, on_battery, fewest, most) in tiers {
                let mut rig = Rig::new(provider).await;
                rig.seed(0).await;
                let seeded = rig.hits().await.checks(rig.token(0));
                rig.power.0.store(on_battery, SeqCst);
                if active {
                    rig.runtime.touch(rig.mailbox(0));
                }
                rig.start().await;
                // The first check starts within 30 s; an Outlook pass reaches
                // its delta page one 2 s pause later.
                rig.run_for(secs(32)).await;
                let first = rig.hits().await.checks(rig.token(0));
                assert_eq!(first, seeded + 1, "{provider:?} first check");
                rig.run_for(secs(600)).await;
                let checks = rig.hits().await.checks(rig.token(0)) - first;
                assert!(
                    (fewest..=most).contains(&checks),
                    "{provider:?} active={active} battery={on_battery}: {checks} checks"
                );
                // The window can end inside an Outlook pass's page pause.
                let status = rig.status(0).unwrap();
                assert!(
                    matches!(
                        status.state,
                        MailCheckState::Waiting | MailCheckState::Checking
                    ),
                    "{status:?}"
                );
                assert_eq!(
                    (status.active, status.scan, status.last_error),
                    (active, MailScanState::Complete, None)
                );
            }
        }
    })
    .await;
}

#[tokio::test]
async fn opening_a_mailbox_brings_a_background_wait_in_to_the_active_tier() {
    bounded(300, async {
        // (on battery, the active tier there).
        for provider in [ServiceProvider::Gmail, ServiceProvider::Outlook] {
            for (on_battery, active) in [(false, 60), (true, 120)] {
                let mut rig = Rig::new(provider).await;
                rig.seed(0).await;
                rig.power.0.store(on_battery, SeqCst);
                let token = rig.token(0).to_owned();
                let seeded = rig.hits().await.checks(&token);
                rig.start().await;
                // A background check, then a background wait of 5 or 15 min.
                rig.run_until(secs(40), |hits| hits.checks(&token) > seeded)
                    .await;
                rig.run_for(secs(10)).await;
                let first = rig.status(0).unwrap();
                assert!(!first.active, "{provider:?} {first:?}");
                // Opening the Inbox: the next check comes one active interval
                // after the last one, not when the background wait ends.
                rig.runtime.touch(rig.mailbox(0));
                rig.run_until(secs(active + 30), |hits| hits.checks(&token) > seeded + 1)
                    .await;
                rig.run_for(secs(3)).await;
                let second = rig.status(0).unwrap();
                let gap = second.last_check_ms.unwrap() - first.last_check_ms.unwrap();
                let tier = i64::try_from(active).unwrap() * 1000;
                assert!(
                    (tier..=tier + 5_000).contains(&gap),
                    "{provider:?} battery={on_battery}: {gap} ms between checks"
                );
                assert!(second.active, "{provider:?} {second:?}");
            }
        }
    })
    .await;
}

#[tokio::test]
async fn a_never_synced_mailbox_is_left_alone() {
    bounded(120, async {
        let mut rig = Rig::new(ServiceProvider::Gmail).await;
        let scheduler = rig.start().await;
        rig.run_for(secs(1800)).await;
        rig.runtime.touch(rig.mailbox(0));
        scheduler.check_now(rig.mailbox(0));
        rig.run_for(secs(60)).await;
        assert_eq!(rig.hits().await.all(rig.token(0)), 0);
        let status = rig.status(0).unwrap();
        assert_eq!(
            (status.state, status.scan, status.last_check_ms),
            (MailCheckState::Paused, MailScanState::NotStarted, None)
        );
        assert!(rig.runtime.mailboxes().await.unwrap().mailboxes.is_empty());
    })
    .await;
}

#[tokio::test]
async fn an_unfinished_scan_continues_on_ac_and_pauses_on_battery() {
    bounded(120, async {
        let mut rig = Rig::new(ServiceProvider::Gmail).await;
        rig.script(0, |script| script.scan_pages = 6);
        rig.sync(0).await.unwrap();
        rig.power.0.store(true, SeqCst);
        rig.start().await;
        rig.run_for(secs(600)).await;
        assert_eq!(rig.hits().await.scan_pages(rig.token(0)), 1);
        let status = rig.status(0).unwrap();
        assert_eq!(
            (status.state, status.scan),
            (MailCheckState::Paused, MailScanState::Scanning)
        );
        // On AC the scan resumes within one 30 s look, and pauses again
        // between pages once the machine is back on battery.
        rig.power.0.store(false, SeqCst);
        let token = rig.token(0).to_owned();
        rig.run_until(secs(40), |hits| hits.scan_pages(&token) >= 3)
            .await;
        rig.power.0.store(true, SeqCst);
        rig.run_for(secs(600)).await;
        assert_eq!(rig.hits().await.scan_pages(rig.token(0)), 3);
        assert_eq!(rig.status(0).unwrap().state, MailCheckState::Paused);
        // While the mailbox is in use it continues on battery too.
        rig.runtime.touch(rig.mailbox(0));
        rig.run_until(secs(120), |hits| hits.checks(&token) >= 1)
            .await;
        assert_eq!(rig.hits().await.scan_pages(rig.token(0)), 6);
        let status = rig.status(0).unwrap();
        assert_eq!(status.scan, MailScanState::Complete);
        assert_eq!(status.last_error, None);
    })
    .await;
}

#[tokio::test]
async fn manual_only_stops_scheduled_checks_but_not_manual_refresh_or_routines() {
    bounded(120, async {
        let mut rig = Rig::new(ServiceProvider::Gmail).await;
        rig.script(0, |script| script.scan_pages = 6);
        rig.sync(0).await.unwrap();
        rig.start().await;
        let token = rig.token(0).to_owned();
        // Mid-scan: the scheduler fetched page 2 and pauses before page 3.
        rig.run_until(secs(40), |hits| hits.scan_pages(&token) >= 2)
            .await;
        rig.runtime
            .set_automatic(rig.mailbox(0), false)
            .await
            .unwrap();
        rig.run_for(secs(600)).await;
        assert_eq!(rig.hits().await.scan_pages(&token), 2);
        assert_eq!(rig.status(0).unwrap().state, MailCheckState::ManualOnly);
        // Manual refresh and a routine poll still fetch.
        assert!(!rig.sync(0).await.unwrap().caught_up);
        assert_eq!(rig.hits().await.scan_pages(&token), 3);
        let poll = rig
            .apps()
            .poll("mail", rig.mailbox(0), &AppQuery::NewMail, None, "watch", 1)
            .await
            .unwrap();
        assert_eq!(poll.status, None);
        assert_eq!(rig.hits().await.scan_pages(&token), 4);
        rig.run_for(secs(600)).await;
        assert_eq!(rig.hits().await.scan_pages(&token), 4);
        // Turning it back on resumes without waiting a tier interval.
        rig.runtime
            .set_automatic(rig.mailbox(0), true)
            .await
            .unwrap();
        rig.run_until(secs(10), |hits| hits.scan_pages(&token) >= 5)
            .await;
    })
    .await;
}

#[tokio::test]
async fn a_scheduled_check_shares_one_page_with_a_manual_refresh_and_a_routine() {
    bounded(120, async {
        let mut rig = Rig::new(ServiceProvider::Gmail).await;
        rig.seed(0).await;
        let seeded = rig.hits().await.checks(rig.token(0));
        rig.script(0, |script| {
            // Long enough for the other callers to join under load.
            script.delay = secs(3);
            script.changed = vec!["fresh".into()];
        });
        rig.start().await;
        let apps = rig.apps();
        // Every first check is due within 30 s.
        rig.clock.advance(secs(30));
        let token = rig.token(0).to_owned();
        let server = &rig.server;
        let arrived = async {
            loop {
                let hits = Hits(server.received_requests().await.unwrap());
                if hits.checks(&token) > seeded {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        tokio::time::timeout(secs(10), arrived).await.unwrap();
        let (manual, routine) = tokio::join!(
            rig.sync(0),
            apps.poll("mail", rig.mailbox(0), &AppQuery::NewMail, None, "watch", 1),
        );
        let manual = manual.unwrap();
        assert_eq!((manual.caught_up, manual.threads_updated), (true, 1));
        assert_eq!(routine.unwrap().status, None);
        rig.settle().await;
        let hits = rig.hits().await;
        assert_eq!(hits.checks(&token), seeded + 1);
        let status = rig.status(0).unwrap();
        assert_eq!(status.state, MailCheckState::Waiting);
        assert!(status.last_check_ms.is_some());
        assert_eq!(status.last_error, None);
    })
    .await;
}

#[tokio::test]
async fn interactive_work_preempts_between_pages() {
    bounded(120, async {
        let mut rig = Rig::new(ServiceProvider::Gmail).await;
        rig.script(0, |script| script.scan_pages = 4);
        rig.sync(0).await.unwrap();
        rig.start().await;
        let token = rig.token(0).to_owned();
        rig.run_until(secs(40), |hits| hits.scan_pages(&token) >= 2)
            .await;
        // A send or thread open takes the account lease during the pause.
        let access = rig
            .connections
            .access(ServiceProvider::Gmail, &rig.accounts[0].id)
            .await
            .unwrap();
        rig.run_for(secs(120)).await;
        assert_eq!(rig.hits().await.scan_pages(&token), 2);
        assert_eq!(rig.status(0).unwrap().state, MailCheckState::Waiting);
        drop(access);
        rig.run_until(secs(10), |hits| hits.scan_pages(&token) >= 3)
            .await;
    })
    .await;
}

#[tokio::test]
async fn reconnecting_mid_check_cancels_the_old_task_and_starts_fresh() {
    bounded(120, async {
        let mut rig = Rig::new(ServiceProvider::Gmail).await;
        rig.script(0, |script| script.scan_pages = 4);
        rig.sync(0).await.unwrap();
        rig.start().await;
        rig.run_until(secs(40), |hits| hits.scan_pages("token-0") >= 2)
            .await;
        let before = rig.hits().await.all("token-0");
        rig.script_for("renewed-token", Script::new("you@example.test"));
        rig.connections
            .test_reconnect(
                ServiceProvider::Gmail,
                "synthetic-connection",
                "renewed",
                "renewed-token",
            )
            .await;
        // The new generation takes the cache over.
        rig.runtime
            .session(&rig.connections, ServiceProvider::Gmail, "renewed")
            .await
            .unwrap();
        rig.run_until(secs(120), |hits| hits.checks("renewed-token") >= 1)
            .await;
        let hits = rig.hits().await;
        assert_eq!(hits.all("token-0"), before, "the old generation kept going");
        assert!(hits.scan_pages("renewed-token") >= 1);
        let cursor = rig
            .runtime
            .saved_cursor(ServiceProvider::Gmail, rig.mailbox(0))
            .await
            .unwrap()
            .unwrap();
        assert!(cursor.contains("renewed"), "{cursor}");
        assert_eq!(rig.scheduler.as_ref().unwrap().tasks(), 1);
        let status = rig.status(0).unwrap();
        assert_eq!(
            (status.state, status.last_error),
            (MailCheckState::Waiting, None)
        );
    })
    .await;
}

#[tokio::test]
async fn a_deleted_mailbox_stops_its_task_and_is_not_recreated() {
    bounded(120, async {
        let mut rig = Rig::new(ServiceProvider::Gmail).await;
        rig.seed(0).await;
        rig.start().await;
        rig.run_for(secs(30)).await;
        let checked = rig.hits().await.all(rig.token(0));
        rig.runtime
            .delete_mailbox(rig.runtime.host().as_str().into(), rig.mailbox(0).into())
            .await
            .unwrap();
        rig.run_for(secs(900)).await;
        assert_eq!(rig.hits().await.all(rig.token(0)), checked);
        let status = rig.status(0).unwrap();
        assert_eq!(
            (status.state, status.scan),
            (MailCheckState::Paused, MailScanState::NotStarted)
        );
        // The account is disconnected: its task ends and its status goes.
        rig.connections
            .disconnect(ServiceProvider::Gmail, "synthetic-connection")
            .await
            .unwrap();
        rig.run_for(secs(61)).await;
        assert_eq!(rig.scheduler.as_ref().unwrap().tasks(), 0);
        assert_eq!(rig.status(0), None);
        rig.run_for(secs(900)).await;
        assert_eq!(rig.hits().await.all(rig.token(0)), checked);
        assert!(rig.runtime.mailboxes().await.unwrap().mailboxes.is_empty());
        assert!(rig.runtime.automatic(rig.mailbox(0)).await.unwrap());
    })
    .await;
}

#[tokio::test]
async fn a_slow_account_never_delays_another() {
    bounded(60, async {
        let mut rig = Rig::new(ServiceProvider::Gmail).await;
        let fast = rig.add_gmail().await;
        rig.seed(0).await;
        rig.seed(fast).await;
        rig.script(0, |script| script.delay = secs(5));
        rig.start().await;
        let checked = rig.hits().await.checks(rig.token(fast));
        rig.clock.advance(secs(30));
        let started = std::time::Instant::now();
        eventually("the fast account's check", || {
            rig.status(fast).is_some_and(|status| {
                status.state == MailCheckState::Waiting && status.last_check_ms.is_some()
            })
        })
        .await;
        assert!(started.elapsed() < secs(4), "{:?}", started.elapsed());
        assert_eq!(rig.status(0).unwrap().state, MailCheckState::Checking);
        assert_eq!(rig.hits().await.checks(rig.token(fast)), checked + 1);
    })
    .await;
}

#[tokio::test]
async fn throttling_and_sign_in_errors_follow_the_pace_rules() {
    bounded(120, async {
        let mut rig = Rig::new(ServiceProvider::Gmail).await;
        rig.seed(0).await;
        rig.script(0, |script| script.throttle = Some(600));
        let scheduler = rig.start().await;
        rig.run_until(secs(30), |hits| hits.checks("token-0") >= 2)
            .await;
        let status = rig.status(0).unwrap();
        assert_eq!(status.state, MailCheckState::Waiting);
        let wait = status.next_check_ms.unwrap() - rig.now_ms();
        assert!(wait >= 600_000, "{wait}");
        assert_eq!(
            status.last_error.as_deref(),
            Some("Gmail is limiting requests. Saved mail is unchanged; wait and retry sync.")
        );
        // Neither asking, opening the mailbox nor waiting less than the
        // retry delay checks.
        scheduler.check_now(rig.mailbox(0));
        rig.runtime.touch(rig.mailbox(0));
        rig.run_for(secs(590)).await;
        assert_eq!(rig.hits().await.checks("token-0"), 2);
        rig.script(0, |script| {
            script.throttle = None;
            script.sign_in = true;
        });
        // The retry delay is jittered up to 10% past the hint.
        rig.run_until(secs(80), |hits| hits.checks("token-0") >= 3)
            .await;
        let requests = rig.hits().await.all("token-0");
        let status = rig.status(0).unwrap();
        assert_eq!(status.state, MailCheckState::Stopped);
        assert_eq!(
            status.last_error.as_deref(),
            Some("Reconnect Gmail before syncing this mailbox.")
        );
        rig.run_for(secs(1800)).await;
        assert_eq!(rig.hits().await.all("token-0"), requests);
        assert_eq!(rig.scheduler.as_ref().unwrap().tasks(), 0);
        // The account needs sign-in: its task is gone, its error stays.
        assert_eq!(rig.status(0), Some(status));
        // A new connection generation starts a new task, which checks.
        rig.script_for("renewed-token", Script::new("you@example.test"));
        rig.connections
            .test_reconnect(
                ServiceProvider::Gmail,
                "synthetic-connection",
                "renewed",
                "renewed-token",
            )
            .await;
        rig.run_until(secs(120), |hits| hits.checks("renewed-token") >= 1)
            .await;
        let status = rig.status(0).unwrap();
        assert_eq!(
            (status.state, status.last_error),
            (MailCheckState::Waiting, None)
        );
    })
    .await;
}

#[tokio::test]
async fn a_stopped_status_stays_until_its_account_is_removed() {
    bounded(120, async {
        let mut rig = Rig::new(ServiceProvider::Gmail).await;
        rig.seed(0).await;
        rig.script(0, |script| script.sign_in = true);
        rig.start().await;
        rig.run_for(secs(91)).await;
        assert_eq!(rig.scheduler.as_ref().unwrap().tasks(), 0);
        let status = rig.status(0).unwrap();
        assert_eq!(status.state, MailCheckState::Stopped);
        assert!(status.last_error.is_some());
        rig.connections
            .disconnect(ServiceProvider::Gmail, "synthetic-connection")
            .await
            .unwrap();
        rig.run_for(secs(61)).await;
        assert_eq!(rig.status(0), None);
    })
    .await;
}

#[tokio::test]
async fn schedule_errors_never_include_provider_bodies() {
    const SENTINEL: &str = "PROVIDER-BODY-SENTINEL-4471";
    bounded(120, async {
        let mut rig = Rig::new(ServiceProvider::Gmail).await;
        rig.seed(0).await;
        rig.script(0, |script| {
            script.fail_body = Some(format!(
                "{{\"error\":{{\"message\":\"{SENTINEL} you@example.test\"}}}}"
            ));
        });
        let _scheduler = rig.start().await;
        rig.run_until(secs(30), |hits| hits.checks("token-0") >= 1)
            .await;
        rig.run_for(secs(60)).await;
        assert!(rig.hits().await.checks("token-0") >= 1);
        let error = rig.status(0).unwrap().last_error.unwrap();
        assert!(!error.is_empty());
        assert!(!error.contains(SENTINEL), "{error}");
        assert!(!error.contains("example.test"), "{error}");
        let shown = serde_json::to_string(&rig.runtime.schedule_status()).unwrap();
        assert!(!shown.contains(SENTINEL), "{shown}");
    })
    .await;
}

#[tokio::test]
async fn wake_triggers_one_immediate_check() {
    bounded(120, async {
        let mut rig = Rig::new(ServiceProvider::Gmail).await;
        rig.seed(0).await;
        rig.start().await;
        rig.run_for(secs(30)).await;
        let checked = rig.hits().await.checks(rig.token(0));
        // The lid was closed for two hours: only the wall clock moved.
        rig.clock.jump_wall(secs(7200));
        rig.run_for(secs(30)).await;
        assert_eq!(rig.hits().await.checks(rig.token(0)), checked + 1);
        rig.run_for(secs(200)).await;
        assert_eq!(rig.hits().await.checks(rig.token(0)), checked + 1);
    })
    .await;
}

#[tokio::test]
async fn new_mail_is_announced_only_when_threads_changed() {
    bounded(120, async {
        let mut rig = Rig::new(ServiceProvider::Gmail).await;
        rig.seed(0).await;
        let mut announced = rig.runtime.subscribe_new_mail();
        let scheduler = rig.start().await;
        rig.run_for(secs(30)).await;
        assert_eq!(rig.hits().await.checks(rig.token(0)), 2);
        assert!(announced.try_recv().is_err());
        rig.script(0, |script| script.changed = vec!["fresh".into()]);
        scheduler.check_now(rig.mailbox(0));
        rig.settle().await;
        assert_eq!(rig.hits().await.checks(rig.token(0)), 3);
        assert_eq!(announced.try_recv().unwrap(), rig.mailbox(0));
        assert!(announced.try_recv().is_err());
    })
    .await;
}

#[tokio::test]
async fn check_now_skips_the_tier_wait_but_not_the_rules() {
    bounded(120, async {
        let mut rig = Rig::new(ServiceProvider::Gmail).await;
        let never = rig.add_gmail().await;
        rig.seed(0).await;
        let scheduler = rig.start().await;
        rig.run_until(secs(30), |hits| hits.checks("token-0") >= 2)
            .await;
        let checked_at = rig.clock.elapsed();
        rig.clock.advance(secs(10));
        rig.settle().await;
        assert_eq!(rig.hits().await.checks("token-0"), 2);
        scheduler.check_now(rig.mailbox(0));
        rig.settle().await;
        assert_eq!(rig.hits().await.checks("token-0"), 3);
        assert_eq!(rig.clock.elapsed() - checked_at, secs(10));
        assert_eq!(rig.status(0).unwrap().last_check_ms, Some(rig.now_ms()));
        // A retry-delay floor holds.
        rig.script(0, |script| script.throttle = Some(120));
        scheduler.check_now(rig.mailbox(0));
        rig.settle().await;
        assert_eq!(rig.hits().await.checks("token-0"), 4);
        scheduler.check_now(rig.mailbox(0));
        rig.run_for(secs(60)).await;
        assert_eq!(rig.hits().await.checks("token-0"), 4);
        // Manual-only holds once the floor has passed.
        rig.script(0, |script| script.throttle = None);
        rig.run_until(secs(300), |hits| hits.checks("token-0") >= 5)
            .await;
        rig.runtime
            .set_automatic(rig.mailbox(0), false)
            .await
            .unwrap();
        rig.settle().await;
        scheduler.check_now(rig.mailbox(0));
        rig.run_for(secs(30)).await;
        assert_eq!(rig.hits().await.checks("token-0"), 5);
        // A mailbox that never finished a first scan is never started.
        scheduler.check_now(rig.mailbox(never));
        rig.run_for(secs(30)).await;
        assert_eq!(rig.hits().await.all(rig.token(never)), 0);
    })
    .await;
}

#[tokio::test]
async fn first_checks_are_staggered_between_5_and_30_seconds() {
    bounded(120, async {
        let mut rig = Rig::new(ServiceProvider::Gmail).await;
        for _ in 0..2 {
            rig.add_gmail().await;
        }
        for account in 0..3 {
            rig.seed(account).await;
        }
        let seeded: Vec<usize> = {
            let hits = rig.hits().await;
            (0..3)
                .map(|account| hits.checks(rig.token(account)))
                .collect()
        };
        rig.start().await;
        let mut first: Vec<Option<Duration>> = vec![None; 3];
        while rig.clock.elapsed() < secs(31) {
            rig.step().await;
            let hits = rig.hits().await;
            for (account, at) in first.iter_mut().enumerate() {
                if at.is_none() && hits.checks(rig.token(account)) > seeded[account] {
                    *at = Some(rig.clock.elapsed());
                }
            }
        }
        let mut first: Vec<Duration> = first.into_iter().map(Option::unwrap).collect();
        for at in &first {
            assert!(secs(5) <= *at && *at <= secs(30), "{first:?}");
        }
        first.sort();
        first.dedup();
        assert_eq!(first.len(), 3, "{first:?}");
    })
    .await;
}

#[tokio::test]
async fn an_invalid_checkpoint_stops_until_a_restart_writes_a_new_cursor() {
    bounded(120, async {
        let mut rig = Rig::new(ServiceProvider::Gmail).await;
        rig.seed(0).await;
        let session = rig
            .runtime
            .session(&rig.connections, ServiceProvider::Gmail, "synthetic-connection")
            .await
            .unwrap();
        let (revision, _) = session
            .sync_checkpoint(CursorScope::GmailHistory)
            .await
            .unwrap();
        let broken = (CursorScope::GmailHistory, r#"{"phase":"broken"}"#.to_owned());
        session
            .apply_sync(
                revision,
                SyncBatch {
                    upserts: vec![],
                    confirmed_deleted: vec![],
                    cursor: Some(broken),
                },
            )
            .await
            .unwrap();
        drop(session);
        let requests = rig.hits().await.all("token-0");
        let scheduler = rig.start().await;
        rig.run_for(secs(30)).await;
        let status = rig.status(0).unwrap();
        assert_eq!(status.state, MailCheckState::Stopped);
        assert_eq!(
            status.last_error.as_deref(),
            Some("The saved Gmail sync position is invalid. Restart sync; saved drafts are retained.")
        );
        scheduler.check_now(rig.mailbox(0));
        rig.run_for(secs(1800)).await;
        assert_eq!(rig.hits().await.all("token-0"), requests);
        assert_eq!(rig.status(0).unwrap().state, MailCheckState::Stopped);
        // Only an explicit restart, by hand, recovers; checks then resume.
        let restart = GmailSyncRequest {
            host_id: rig.runtime.host().as_str().into(),
            connection_id: "synthetic-connection".into(),
            mailbox_id: Some(rig.mailbox(0).into()),
            restart: true,
        };
        rig.runtime
            .sync_page(&rig.connections, rig.client(ServiceProvider::Gmail), &restart)
            .await
            .unwrap();
        let checks = rig.hits().await.checks("token-0");
        rig.run_until(secs(10), |hits| hits.checks("token-0") > checks)
            .await;
        let status = rig.status(0).unwrap();
        assert_eq!((status.state, status.last_error), (MailCheckState::Waiting, None));
    })
    .await;
}

/// One hour, as a provider's `Retry-After`.
const HOUR: u64 = 3600;

#[tokio::test]
async fn a_retry_delay_survives_manual_only_set_during_the_throttled_page() {
    bounded(120, async {
        let mut rig = Rig::new(ServiceProvider::Gmail).await;
        rig.seed(0).await;
        let seeded = rig.hits().await.checks("token-0");
        rig.script(0, |script| {
            script.throttle = Some(HOUR);
            script.delay = secs(1);
        });
        let scheduler = rig.start().await;
        rig.clock.advance(secs(30));
        rig.arrived("the throttled page", |hits| hits.checks("token-0") > seeded)
            .await;
        // Manual-only arrives while the 429 is in flight, then is undone.
        rig.runtime
            .set_automatic(rig.mailbox(0), false)
            .await
            .unwrap();
        rig.settle().await;
        assert_eq!(rig.status(0).unwrap().state, MailCheckState::ManualOnly);
        rig.runtime
            .set_automatic(rig.mailbox(0), true)
            .await
            .unwrap();
        rig.settle().await;
        scheduler.check_now(rig.mailbox(0));
        rig.run_for(secs(HOUR - 10)).await;
        assert_eq!(rig.hits().await.checks("token-0"), seeded + 1);
        let status = rig.status(0).unwrap();
        assert_eq!(status.state, MailCheckState::Waiting);
        assert!(status.next_check_ms.unwrap() - rig.now_ms() >= 9_000);
        rig.script(0, |script| script.throttle = None);
        rig.run_for(secs(20)).await;
        assert_eq!(rig.hits().await.checks("token-0"), seeded + 2);
    })
    .await;
}

#[tokio::test]
async fn a_retry_delay_survives_a_first_scan_paused_on_battery_during_the_throttled_page() {
    bounded(120, async {
        let mut rig = Rig::new(ServiceProvider::Gmail).await;
        rig.script(0, |script| script.scan_pages = 4);
        rig.sync(0).await.unwrap();
        rig.script(0, |script| {
            script.throttle = Some(HOUR);
            script.delay = secs(1);
        });
        let scheduler = rig.start().await;
        rig.clock.advance(secs(30));
        rig.arrived("the throttled page", |hits| hits.scan_pages("token-0") > 1)
            .await;
        // On battery and not in use, the unfinished scan pauses; then AC returns.
        rig.power.0.store(true, SeqCst);
        rig.settle().await;
        assert_eq!(rig.status(0).unwrap().state, MailCheckState::Paused);
        rig.power.0.store(false, SeqCst);
        scheduler.check_now(rig.mailbox(0));
        rig.run_for(secs(HOUR - 10)).await;
        assert_eq!(rig.hits().await.scan_pages("token-0"), 2);
        assert_eq!(rig.status(0).unwrap().state, MailCheckState::Waiting);
        // The retried page is the only one before the next 2 s page pause.
        rig.script(0, |script| script.throttle = None);
        rig.run_for(secs(11)).await;
        assert_eq!(rig.hits().await.scan_pages("token-0"), 3);
    })
    .await;
}
