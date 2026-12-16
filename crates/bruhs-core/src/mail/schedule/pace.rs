//! Decide when the next automatic check runs from the last outcome, whether
//! the user is active, power and first-scan state.

use crate::connections::ConnectionError;
use crate::mail::{
    gmail::GmailError, outlook::OutlookError, CacheError, DraftAttachmentError, MailError,
    MailIdentityError, OperationError, SyncError,
};
use bruhs_models::mail::MailScanState;
use std::time::Duration;

const ACTIVE_AC: Duration = Duration::from_secs(60);
const ACTIVE_BATTERY: Duration = Duration::from_secs(120);
const BACKGROUND_AC: Duration = Duration::from_secs(300);
const BACKGROUND_BATTERY: Duration = Duration::from_secs(900);
const NETWORK_BASE: Duration = Duration::from_secs(30);
const THROTTLE_DEFAULT: Duration = Duration::from_secs(60);
const THROTTLE_CAP: Duration = Duration::from_secs(3600);
const UNFINISHED_RETRY: Duration = Duration::from_secs(2);
const YIELDED_RETRY: Duration = Duration::from_secs(5);
/// Revision conflicts in a row retried at once before they back off.
const CONFLICT_RETRIES: u32 = 3;
const WAKE_GAP: Duration = Duration::from_secs(60);
const MAX_JITTER: f64 = 0.1;
/// Doubling past this only overflows; every cap is reached long before.
const MAX_DOUBLINGS: u32 = 16;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Outcome {
    CaughtUp {
        updated: usize,
    },
    Unfinished {
        updated: usize,
    },
    /// Another writer saved first; the page is retried.
    Conflict,
    Yielded,
    Network,
    Throttled {
        retry_after_seconds: Option<u64>,
    },
    Stop(StopReason),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StopReason {
    SignIn,
    Permission,
    InvalidCheckpoint,
    MailboxChanged,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Inputs {
    pub active: bool,
    pub on_battery: bool,
    pub scan: MailScanState,
    pub automatic: bool,
    /// Fraction in [-0.1, 0.1] applied to every interval and backoff.
    pub jitter: f64,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Pace {
    network_failures: u32,
    throttles: u32,
    conflicts: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Decision {
    After(Duration),
    Paused,
    Stopped(StopReason),
    ManualOnly,
}

/// The caught-up interval for these inputs, before jitter.
pub(crate) fn tier(inputs: &Inputs) -> Duration {
    match (inputs.active, inputs.on_battery) {
        (true, false) => ACTIVE_AC,
        (true, true) => ACTIVE_BATTERY,
        (false, false) => BACKGROUND_AC,
        (false, true) => BACKGROUND_BATTERY,
    }
}

fn doubled(base: Duration, failures: u32) -> Duration {
    base.saturating_mul(1u32 << failures.saturating_sub(1).min(MAX_DOUBLINGS))
}

fn jittered(wait: Duration, inputs: &Inputs) -> Duration {
    let jitter = if inputs.jitter.is_finite() {
        inputs.jitter.clamp(-MAX_JITTER, MAX_JITTER)
    } else {
        0.0
    };
    wait.mul_f64(1.0 + jitter)
}

impl Pace {
    /// The rules that hold whatever the last outcome was: manual-only and the
    /// first-scan pauses. `None` when a check may run now.
    pub(crate) fn gate(&self, inputs: &Inputs) -> Option<Decision> {
        if !inputs.automatic {
            return Some(Decision::ManualOnly);
        }
        let first_scan = inputs.scan == MailScanState::NotStarted
            || (inputs.scan == MailScanState::Scanning && inputs.on_battery && !inputs.active);
        first_scan.then_some(Decision::Paused)
    }

    pub(crate) fn next(&mut self, last: &Outcome, inputs: &Inputs) -> Decision {
        if *last != Outcome::Conflict {
            self.conflicts = 0;
        }
        if !inputs.automatic {
            return Decision::ManualOnly;
        }
        if let Outcome::Stop(reason) = last {
            return Decision::Stopped(*reason);
        }
        if inputs.scan == MailScanState::NotStarted {
            return Decision::Paused;
        }
        if inputs.scan == MailScanState::Scanning && inputs.on_battery && !inputs.active {
            return Decision::Paused;
        }
        let tier = tier(inputs);
        match last {
            Outcome::Unfinished { .. } => Decision::After(UNFINISHED_RETRY),
            Outcome::Conflict => {
                self.conflicts = self.conflicts.saturating_add(1);
                match self.conflicts.checked_sub(CONFLICT_RETRIES) {
                    None | Some(0) => Decision::After(UNFINISHED_RETRY),
                    // A conflict that keeps coming back backs off like a
                    // network failure.
                    Some(backoffs) => {
                        Decision::After(jittered(doubled(NETWORK_BASE, backoffs).min(tier), inputs))
                    }
                }
            }
            Outcome::Yielded => Decision::After(YIELDED_RETRY),
            Outcome::Network => {
                self.network_failures = self.network_failures.saturating_add(1);
                let backoff = doubled(NETWORK_BASE, self.network_failures).min(tier);
                Decision::After(jittered(backoff, inputs))
            }
            Outcome::Throttled {
                retry_after_seconds,
            } => {
                self.throttles = self.throttles.saturating_add(1);
                let floor = retry_after_seconds
                    .map_or(THROTTLE_DEFAULT, Duration::from_secs)
                    .max(tier);
                let wait = doubled(floor, self.throttles).min(THROTTLE_CAP);
                // Jitter never brings the wait under the retry hint or the
                // tier, nor past the cap.
                let jittered = jittered(wait, inputs).min(THROTTLE_CAP);
                Decision::After(jittered.max(floor.min(wait)))
            }
            Outcome::CaughtUp { .. } => {
                self.network_failures = 0;
                self.throttles = 0;
                Decision::After(jittered(tier, inputs))
            }
            Outcome::Stop(_) => unreachable!("handled before the scan rules"),
        }
    }
}

/// True when the wall clock advanced more than a minute beyond the monotonic
/// clock, as after sleep. A wall clock that went backwards is not a wake.
pub(crate) fn woke(elapsed_wall: Duration, elapsed_mono: Duration) -> bool {
    elapsed_wall.saturating_sub(elapsed_mono) > WAKE_GAP
}

pub(crate) fn classify(error: &SyncError) -> Outcome {
    match error {
        SyncError::Mail(error) => classify_mail(error),
        SyncError::Gmail(error) => classify_gmail(error),
        SyncError::Outlook(error) => classify_outlook(error),
        SyncError::WrongMailbox(_) => Outcome::Stop(StopReason::MailboxChanged),
    }
}

fn classify_gmail(error: &GmailError) -> Outcome {
    match error {
        GmailError::Mail(error) => classify_mail(error),
        GmailError::WrongProvider => Outcome::Stop(StopReason::MailboxChanged),
        GmailError::Network
        | GmailError::NotFound
        | GmailError::InvalidResponse
        | GmailError::TooLarge
        | GmailError::UnsupportedEncoding => Outcome::Network,
        GmailError::SignIn | GmailError::DomainPolicy => Outcome::Stop(StopReason::SignIn),
        GmailError::Permission => Outcome::Stop(StopReason::Permission),
        GmailError::RateLimited {
            retry_after_seconds,
        } => Outcome::Throttled {
            retry_after_seconds: *retry_after_seconds,
        },
        GmailError::InvalidCheckpoint => Outcome::Stop(StopReason::InvalidCheckpoint),
    }
}

fn classify_outlook(error: &OutlookError) -> Outcome {
    match error {
        OutlookError::Mail(error) => classify_mail(error),
        OutlookError::WrongProvider => Outcome::Stop(StopReason::MailboxChanged),
        OutlookError::Network
        | OutlookError::NotFound
        | OutlookError::SyncExpired
        | OutlookError::InvalidResponse
        | OutlookError::TooLarge
        | OutlookError::UnsupportedAttachment => Outcome::Network,
        OutlookError::SignIn | OutlookError::UnsupportedAccount => {
            Outcome::Stop(StopReason::SignIn)
        }
        OutlookError::Permission => Outcome::Stop(StopReason::Permission),
        OutlookError::RateLimited {
            retry_after_seconds,
        } => Outcome::Throttled {
            retry_after_seconds: *retry_after_seconds,
        },
        OutlookError::InvalidCheckpoint => Outcome::Stop(StopReason::InvalidCheckpoint),
    }
}

fn classify_mail(error: &MailError) -> Outcome {
    match error {
        MailError::Cache(error) => classify_cache(error),
        MailError::Operation(error) => match error {
            OperationError::Cache(error) => classify_cache(error),
            OperationError::HostChanged => Outcome::Stop(StopReason::MailboxChanged),
            OperationError::AcceptanceNotSaved(error) => classify_cache(error),
            OperationError::InvalidReview
            | OperationError::ReviewChanged
            | OperationError::OperationConflict
            | OperationError::DuplicateDraftOperation { .. }
            | OperationError::InvalidTransition => Outcome::Network,
        },
        MailError::DraftAttachment(error) => match error {
            DraftAttachmentError::Cache(error) => classify_cache(error),
            _ => Outcome::Network,
        },
        MailError::Authorization(error) => classify_connection(error),
        MailError::AlreadyOwned
        | MailError::Storage
        | MailError::Worker
        | MailError::AlreadyAttached
        | MailError::InvalidPath => Outcome::Network,
    }
}

fn classify_cache(error: &CacheError) -> Outcome {
    match error {
        CacheError::RevisionConflict => Outcome::Conflict,
        CacheError::UnknownMailbox | CacheError::AuthorizationChanged | CacheError::HostChanged => {
            Outcome::Stop(StopReason::MailboxChanged)
        }
        CacheError::Identity(error) => match error {
            MailIdentityError::MailboxChanged | MailIdentityError::AuthorizationChanged => {
                Outcome::Stop(StopReason::MailboxChanged)
            }
            _ => Outcome::Network,
        },
        CacheError::Storage(_)
        | CacheError::InvalidInput
        | CacheError::UnsupportedSchema
        | CacheError::DraftConsumed
        | CacheError::CorruptRecord => Outcome::Network,
    }
}

fn classify_connection(error: &ConnectionError) -> Outcome {
    match error {
        // Cancelled only arises when the spawned access task is lost; retry.
        ConnectionError::Network
        | ConnectionError::Cancelled
        | ConnectionError::Storage
        | ConnectionError::InvalidResponse
        | ConnectionError::Listener => Outcome::Network,
        ConnectionError::SignIn
        | ConnectionError::NotConfigured
        | ConnectionError::IdentityUnavailable => Outcome::Stop(StopReason::SignIn),
        ConnectionError::MissingMailPermissions => Outcome::Stop(StopReason::Permission),
        ConnectionError::AccountMismatch | ConnectionError::RegistrationChanged => {
            Outcome::Stop(StopReason::MailboxChanged)
        }
    }
}
