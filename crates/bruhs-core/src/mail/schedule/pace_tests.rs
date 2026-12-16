use super::pace::{classify, woke, Decision, Inputs, Outcome, Pace, StopReason};
use crate::connections::ConnectionError;
use crate::mail::{
    gmail::GmailError, outlook::OutlookError, CacheError, DraftAttachmentError, MailError,
    MailIdentityError, OperationError, SyncError,
};
use bruhs_models::mail::MailScanState;
use std::time::Duration;

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

fn inputs(active: bool, on_battery: bool) -> Inputs {
    Inputs {
        active,
        on_battery,
        scan: MailScanState::Complete,
        automatic: true,
        jitter: 0.0,
    }
}

fn caught_up() -> Outcome {
    Outcome::CaughtUp { updated: 0 }
}

fn after(seconds: u64) -> Decision {
    Decision::After(secs(seconds))
}

#[test]
fn tiers_match_the_spec() {
    for (active, battery, expected) in [
        (true, false, 60),
        (true, true, 120),
        (false, false, 300),
        (false, true, 900),
    ] {
        assert_eq!(
            Pace::default().next(&caught_up(), &inputs(active, battery)),
            after(expected)
        );
    }
}

#[test]
fn jitter_stays_within_ten_percent() {
    let mut low = inputs(false, false);
    low.jitter = -0.1;
    let mut high = inputs(false, false);
    high.jitter = 0.1;
    assert_eq!(Pace::default().next(&caught_up(), &low), after(270));
    assert_eq!(Pace::default().next(&caught_up(), &high), after(330));
    let mut wild = inputs(false, false);
    wild.jitter = 5.0;
    assert_eq!(Pace::default().next(&caught_up(), &wild), after(330));
    wild.jitter = f64::NAN;
    assert_eq!(Pace::default().next(&caught_up(), &wild), after(300));
}

/// The wait in `decision`, which must be `After`.
fn wait(decision: Decision) -> Duration {
    match decision {
        Decision::After(wait) => wait,
        other => panic!("expected a wait, got {other:?}"),
    }
}

#[test]
fn network_backoff_doubles_from_30s_and_caps_at_the_tier() {
    let mut pace = Pace::default();
    let background = inputs(false, false);
    let waits: Vec<_> = (0..6)
        .map(|_| pace.next(&Outcome::Network, &background))
        .collect();
    assert_eq!(waits, [30, 60, 120, 240, 300, 300].map(after).to_vec());
}

#[test]
fn network_backoff_is_jittered_by_up_to_ten_percent() {
    let bases = [30, 60, 120, 240, 300, 300].map(secs);
    for jitter in [-0.1, -0.05, 0.05, 0.1] {
        let mut pace = Pace::default();
        let background = Inputs {
            jitter,
            ..inputs(false, false)
        };
        for base in bases {
            let waited = wait(pace.next(&Outcome::Network, &background));
            assert!(
                base.mul_f64(0.9) <= waited && waited <= base.mul_f64(1.1),
                "{jitter}: {waited:?} for {base:?}"
            );
            assert_eq!(
                waited < base,
                jitter < 0.0,
                "{jitter}: {waited:?} for {base:?}"
            );
        }
    }
}

#[test]
fn throttle_jitter_never_undercuts_the_retry_hint() {
    let asked = Outcome::Throttled {
        retry_after_seconds: Some(600),
    };
    let low = Inputs {
        jitter: -0.1,
        ..inputs(true, false)
    };
    let high = Inputs {
        jitter: 0.1,
        ..inputs(true, false)
    };
    let mut pace = Pace::default();
    let waits: Vec<_> = (0..5).map(|_| wait(pace.next(&asked, &low))).collect();
    assert_eq!(waits, [600, 1080, 2160, 3240, 3240].map(secs).to_vec());
    let mut pace = Pace::default();
    let waits: Vec<_> = (0..5).map(|_| wait(pace.next(&asked, &high))).collect();
    // Never past the hour cap either.
    assert_eq!(waits, [660, 1320, 2640, 3600, 3600].map(secs).to_vec());
    // Nor under the tier when the tier is the floor.
    let small = Outcome::Throttled {
        retry_after_seconds: Some(5),
    };
    let background = Inputs {
        jitter: -0.1,
        ..inputs(false, false)
    };
    let mut pace = Pace::default();
    let waits: Vec<_> = (0..2)
        .map(|_| wait(pace.next(&small, &background)))
        .collect();
    assert_eq!(waits, [300, 540].map(secs).to_vec());
}

#[test]
fn repeated_revision_conflicts_back_off_like_network_failures() {
    let conflict = classify(&SyncError::Mail(CacheError::RevisionConflict.into()));
    let background = inputs(false, false);
    let mut pace = Pace::default();
    let waits: Vec<_> = (0..8).map(|_| pace.next(&conflict, &background)).collect();
    assert_eq!(waits, [2, 2, 2, 30, 60, 120, 240, 300].map(after).to_vec());
    // Any other outcome resets the count.
    for other in [
        caught_up(),
        Outcome::Unfinished { updated: 1 },
        Outcome::Yielded,
        Outcome::Network,
        Outcome::Throttled {
            retry_after_seconds: None,
        },
    ] {
        let mut pace = Pace::default();
        for _ in 0..5 {
            pace.next(&conflict, &background);
        }
        pace.next(&other, &background);
        let waits: Vec<_> = (0..4).map(|_| pace.next(&conflict, &background)).collect();
        assert_eq!(waits, [2, 2, 2, 30].map(after).to_vec(), "{other:?}");
    }
}

#[test]
fn success_resets_backoff() {
    let mut pace = Pace::default();
    let background = inputs(false, false);
    for _ in 0..3 {
        pace.next(&Outcome::Network, &background);
    }
    let throttle = Outcome::Throttled {
        retry_after_seconds: None,
    };
    pace.next(&throttle, &background);
    pace.next(&throttle, &background);
    assert_eq!(pace.next(&caught_up(), &background), after(300));
    assert_eq!(pace.next(&Outcome::Network, &background), after(30));
    assert_eq!(pace.next(&throttle, &background), after(300));
}

#[test]
fn unfinished_and_yielded_retry_soon_without_counting() {
    let mut pace = Pace::default();
    let background = inputs(false, false);
    assert_eq!(pace.next(&Outcome::Network, &background), after(30));
    assert_eq!(
        pace.next(&Outcome::Unfinished { updated: 3 }, &background),
        after(2)
    );
    assert_eq!(pace.next(&Outcome::Yielded, &background), after(5));
    assert_eq!(pace.next(&Outcome::Network, &background), after(60));
}

#[test]
fn throttle_honors_retry_after_floor_and_doubles_to_an_hour() {
    let active = inputs(true, false);
    let mut pace = Pace::default();
    let asked = Outcome::Throttled {
        retry_after_seconds: Some(600),
    };
    let waits: Vec<_> = (0..5).map(|_| pace.next(&asked, &active)).collect();
    assert_eq!(waits, [600, 1200, 2400, 3600, 3600].map(after).to_vec());

    let mut pace = Pace::default();
    let unspecified = Outcome::Throttled {
        retry_after_seconds: None,
    };
    assert_eq!(pace.next(&unspecified, &active), after(60));
    // A small hint never undercuts the tier.
    let mut pace = Pace::default();
    let small = Outcome::Throttled {
        retry_after_seconds: Some(5),
    };
    assert_eq!(pace.next(&small, &inputs(false, false)), after(300));
}

#[test]
fn stop_reasons_stop() {
    for reason in [
        StopReason::SignIn,
        StopReason::Permission,
        StopReason::InvalidCheckpoint,
        StopReason::MailboxChanged,
    ] {
        assert_eq!(
            Pace::default().next(&Outcome::Stop(reason), &inputs(true, false)),
            Decision::Stopped(reason)
        );
    }
}

#[test]
fn manual_only_wins_over_everything() {
    let mut manual = inputs(true, false);
    manual.automatic = false;
    manual.scan = MailScanState::NotStarted;
    for outcome in [
        caught_up(),
        Outcome::Network,
        Outcome::Stop(StopReason::SignIn),
        Outcome::Yielded,
    ] {
        assert_eq!(
            Pace::default().next(&outcome, &manual),
            Decision::ManualOnly
        );
    }
}

#[test]
fn first_scan_never_starts_automatically() {
    let mut fresh = inputs(true, false);
    fresh.scan = MailScanState::NotStarted;
    assert_eq!(Pace::default().next(&caught_up(), &fresh), Decision::Paused);
    assert_eq!(
        Pace::default().next(&Outcome::Network, &fresh),
        Decision::Paused
    );
    // A stop is still reported before the pause.
    assert_eq!(
        Pace::default().next(&Outcome::Stop(StopReason::Permission), &fresh),
        Decision::Stopped(StopReason::Permission)
    );
}

#[test]
fn unfinished_scan_pauses_on_battery_unless_active() {
    let mut scanning = inputs(false, true);
    scanning.scan = MailScanState::Scanning;
    assert_eq!(
        Pace::default().next(&Outcome::Unfinished { updated: 1 }, &scanning),
        Decision::Paused
    );
    scanning.active = true;
    assert_eq!(
        Pace::default().next(&Outcome::Unfinished { updated: 1 }, &scanning),
        after(2)
    );
    scanning.active = false;
    scanning.on_battery = false;
    assert_eq!(
        Pace::default().next(&Outcome::Unfinished { updated: 1 }, &scanning),
        after(2)
    );
    // A completed scan on battery keeps checking.
    let complete = inputs(false, true);
    assert_eq!(Pace::default().next(&caught_up(), &complete), after(900));
}

#[test]
fn wake_checks_once_not_once_per_missed_tick() {
    assert!(woke(secs(2 * 3600), secs(30)));
    assert!(!woke(secs(31), secs(30)));
    assert!(!woke(secs(90), secs(30)));
    assert!(woke(secs(91), secs(30)));
    assert!(!woke(secs(10), secs(30)));
}

#[test]
fn classify_maps_every_provider_error() {
    let rate = |seconds| Outcome::Throttled {
        retry_after_seconds: seconds,
    };
    let stop = Outcome::Stop;
    let gmail = |error| classify(&SyncError::Gmail(error));
    let outlook = |error| classify(&SyncError::Outlook(error));

    assert_eq!(gmail(GmailError::Network), Outcome::Network);
    assert_eq!(gmail(GmailError::InvalidResponse), Outcome::Network);
    assert_eq!(gmail(GmailError::TooLarge), Outcome::Network);
    assert_eq!(gmail(GmailError::UnsupportedEncoding), Outcome::Network);
    assert_eq!(gmail(GmailError::NotFound), Outcome::Network);
    assert_eq!(
        gmail(GmailError::RateLimited {
            retry_after_seconds: Some(7)
        }),
        rate(Some(7))
    );
    assert_eq!(gmail(GmailError::SignIn), stop(StopReason::SignIn));
    assert_eq!(gmail(GmailError::DomainPolicy), stop(StopReason::SignIn));
    assert_eq!(gmail(GmailError::Permission), stop(StopReason::Permission));
    assert_eq!(
        gmail(GmailError::InvalidCheckpoint),
        stop(StopReason::InvalidCheckpoint)
    );
    assert_eq!(
        gmail(GmailError::WrongProvider),
        stop(StopReason::MailboxChanged)
    );

    assert_eq!(outlook(OutlookError::Network), Outcome::Network);
    assert_eq!(outlook(OutlookError::InvalidResponse), Outcome::Network);
    assert_eq!(outlook(OutlookError::TooLarge), Outcome::Network);
    assert_eq!(outlook(OutlookError::NotFound), Outcome::Network);
    assert_eq!(outlook(OutlookError::SyncExpired), Outcome::Network);
    assert_eq!(
        outlook(OutlookError::RateLimited {
            retry_after_seconds: None
        }),
        rate(None)
    );
    assert_eq!(outlook(OutlookError::SignIn), stop(StopReason::SignIn));
    assert_eq!(
        outlook(OutlookError::UnsupportedAccount),
        stop(StopReason::SignIn)
    );
    assert_eq!(
        outlook(OutlookError::Permission),
        stop(StopReason::Permission)
    );
    assert_eq!(
        outlook(OutlookError::InvalidCheckpoint),
        stop(StopReason::InvalidCheckpoint)
    );

    assert_eq!(
        classify(&SyncError::WrongMailbox("Gmail")),
        stop(StopReason::MailboxChanged)
    );
}

#[test]
fn classify_maps_mail_layer_errors() {
    let mail = |error: MailError| classify(&SyncError::Mail(error));
    assert_eq!(mail(CacheError::RevisionConflict.into()), Outcome::Conflict);
    assert_eq!(
        classify(&SyncError::Gmail(GmailError::Mail(
            CacheError::RevisionConflict.into()
        ))),
        Outcome::Conflict
    );
    assert_eq!(
        mail(CacheError::AuthorizationChanged.into()),
        Outcome::Stop(StopReason::MailboxChanged)
    );
    assert_eq!(
        mail(CacheError::HostChanged.into()),
        Outcome::Stop(StopReason::MailboxChanged)
    );
    assert_eq!(mail(CacheError::CorruptRecord.into()), Outcome::Network);
    assert_eq!(mail(MailError::Storage), Outcome::Network);
    assert_eq!(mail(ConnectionError::Network.into()), Outcome::Network);
    assert_eq!(
        mail(ConnectionError::SignIn.into()),
        Outcome::Stop(StopReason::SignIn)
    );
    assert_eq!(
        mail(ConnectionError::MissingMailPermissions.into()),
        Outcome::Stop(StopReason::Permission)
    );
    assert_eq!(
        mail(ConnectionError::AccountMismatch.into()),
        Outcome::Stop(StopReason::MailboxChanged)
    );
}

#[test]
fn classify_maps_every_connection_and_cache_error() {
    use ConnectionError as C;
    let connection = |error: C| classify(&SyncError::Mail(error.into()));
    let cache = |error: CacheError| classify(&SyncError::Mail(error.into()));
    let operation = |error: OperationError| classify(&SyncError::Mail(error.into()));
    let changed = Outcome::Stop(StopReason::MailboxChanged);
    let sign_in = Outcome::Stop(StopReason::SignIn);

    for error in [
        C::Network,
        C::Cancelled,
        C::Storage,
        C::InvalidResponse,
        C::Listener,
    ] {
        assert_eq!(connection(error), Outcome::Network);
    }
    for error in [C::SignIn, C::NotConfigured, C::IdentityUnavailable] {
        assert_eq!(connection(error), sign_in);
    }
    assert_eq!(
        connection(C::MissingMailPermissions),
        Outcome::Stop(StopReason::Permission)
    );
    assert_eq!(connection(C::AccountMismatch), changed);
    assert_eq!(connection(C::RegistrationChanged), changed);

    assert_eq!(cache(CacheError::RevisionConflict), Outcome::Conflict);
    for error in [
        CacheError::UnknownMailbox,
        CacheError::AuthorizationChanged,
        CacheError::HostChanged,
    ] {
        assert_eq!(cache(error), changed);
    }
    for error in [
        CacheError::Storage(rusqlite::Error::QueryReturnedNoRows),
        CacheError::InvalidInput,
        CacheError::UnsupportedSchema,
        CacheError::DraftConsumed,
        CacheError::CorruptRecord,
        CacheError::Identity(MailIdentityError::EmptyIdentifier),
    ] {
        assert_eq!(cache(error), Outcome::Network);
    }
    for error in [
        MailIdentityError::MailboxChanged,
        MailIdentityError::AuthorizationChanged,
    ] {
        assert_eq!(cache(CacheError::Identity(error)), changed);
    }

    assert_eq!(
        operation(OperationError::Cache(CacheError::RevisionConflict)),
        Outcome::Conflict
    );
    assert_eq!(operation(OperationError::HostChanged), changed);
    assert_eq!(
        operation(OperationError::AcceptanceNotSaved(Box::new(
            CacheError::HostChanged
        ))),
        changed
    );
    for error in [
        OperationError::InvalidReview,
        OperationError::ReviewChanged,
        OperationError::OperationConflict,
        OperationError::DuplicateDraftOperation {
            operation_id: "op".into(),
        },
        OperationError::InvalidTransition,
    ] {
        assert_eq!(operation(error), Outcome::Network);
    }

    let attachment = |error: DraftAttachmentError| classify(&SyncError::Mail(error.into()));
    assert_eq!(
        attachment(DraftAttachmentError::Cache(CacheError::HostChanged)),
        changed
    );
    assert_eq!(
        attachment(DraftAttachmentError::UnknownDraft),
        Outcome::Network
    );

    for error in [
        MailError::AlreadyOwned,
        MailError::Storage,
        MailError::Worker,
        MailError::AlreadyAttached,
        MailError::InvalidPath,
    ] {
        assert_eq!(classify(&SyncError::Mail(error)), Outcome::Network);
    }

    assert_eq!(
        classify(&SyncError::Outlook(OutlookError::WrongProvider)),
        changed
    );
    assert_eq!(
        classify(&SyncError::Outlook(OutlookError::UnsupportedAttachment)),
        Outcome::Network
    );
    assert_eq!(
        classify(&SyncError::Gmail(GmailError::WrongProvider)),
        changed
    );
}

#[test]
fn gate_applies_the_outcome_free_rules_exactly_as_next_does() {
    let outcomes = [
        caught_up(),
        Outcome::Unfinished { updated: 1 },
        Outcome::Conflict,
        Outcome::Yielded,
        Outcome::Network,
        Outcome::Throttled {
            retry_after_seconds: Some(5),
        },
    ];
    let mut gated = 0;
    for automatic in [true, false] {
        for scan in [
            MailScanState::NotStarted,
            MailScanState::Scanning,
            MailScanState::Complete,
        ] {
            for (active, on_battery) in [(false, false), (false, true), (true, false), (true, true)]
            {
                let inputs = Inputs {
                    automatic,
                    scan,
                    ..inputs(active, on_battery)
                };
                let gate = Pace::default().gate(&inputs);
                gated += usize::from(gate.is_some());
                for outcome in outcomes {
                    let next = Pace::default().next(&outcome, &inputs);
                    match gate {
                        Some(decision) => assert_eq!(next, decision, "{inputs:?} {outcome:?}"),
                        None => assert!(
                            matches!(next, Decision::After(_)),
                            "{inputs:?} {outcome:?}: {next:?}"
                        ),
                    }
                }
            }
        }
    }
    // Manual-only (12), never-scanned (4 more) and a background scan on battery (1).
    assert_eq!(gated, 17);
    // Rule order: a stop is reported unless the mailbox is manual-only.
    let stopped = Outcome::Stop(StopReason::SignIn);
    let first = Inputs {
        scan: MailScanState::NotStarted,
        ..inputs(false, false)
    };
    assert_eq!(Pace::default().gate(&first), Some(Decision::Paused));
    assert_eq!(
        Pace::default().next(&stopped, &first),
        Decision::Stopped(StopReason::SignIn)
    );
}
