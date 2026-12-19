use super::*;
use bruhs_os::state_file::OwnerLease;
use std::time::{Duration, Instant};

pub(super) type PeelBlob = Option<Box<serde_json::value::RawValue>>;

pub(super) type Loaded = (Option<PersistedWorkspaceState>, Option<String>, DiskVersion);

#[cfg(not(test))]
const CLAIM_WAIT: Duration = Duration::from_secs(1);
#[cfg(not(test))]
const CLAIM_PAUSE: Duration = Duration::from_millis(50);

#[derive(Debug)]
pub(super) enum Owner {
    Held(OwnerLease),
    Busy,
    Unavailable,
}

impl Owner {
    pub(super) fn claim(path: &Path, wait: Duration, pause: Duration) -> Self {
        let holder = format!("bruhs-desktop {}", std::process::id());
        let deadline = Instant::now() + wait;
        loop {
            match OwnerLease::acquire(path, &holder) {
                Ok(lease) => return Self::Held(lease),
                Err(SaveError::Busy) if Instant::now() < deadline => std::thread::sleep(pause),
                Err(SaveError::Busy) => return Self::Busy,
                Err(error) => {
                    tracing::warn!("could not take the workspace owner lease: {error}");
                    return Self::Unavailable;
                }
            }
        }
    }

    pub(super) fn restrict(&self, (state, error, version): Loaded) -> Loaded {
        match self {
            Self::Busy => (state, error, DiskVersion::Untrusted),
            Self::Held(_) | Self::Unavailable => (state, error, version),
        }
    }
}

#[cfg(not(test))]
pub(super) fn open_desktop_state() -> (Owner, Loaded) {
    let owner = desktop_state_path().map_or(Owner::Unavailable, |path| {
        Owner::claim(&path, CLAIM_WAIT, CLAIM_PAUSE)
    });
    let loaded = owner.restrict(load_desktop_state());
    (owner, loaded)
}

#[cfg(test)]
pub(super) fn open_desktop_state() -> (Owner, Loaded) {
    (Owner::Unavailable, load_desktop_state())
}

impl PersistenceCoordinator {
    pub(super) fn opened(
        version: DiskVersion,
        state: Option<&mut PersistedWorkspaceState>,
    ) -> Arc<Self> {
        Arc::new(Self {
            write_lock: Mutex::new(version),
            peel: state.and_then(|state| state.peel.take()),
            ..Default::default()
        })
    }
}

impl Workspace {
    pub(super) fn adopt_owner(&mut self, owner: Owner) {
        match owner {
            Owner::Held(lease) => {
                if self.persistence.owner.set(lease).is_err() {
                    tracing::warn!("this window already holds the workspace owner lease");
                }
            }
            Owner::Busy if !matches!(self.save_status, SaveStatus::RecoveryRequired(_)) => {
                self.save_status = SaveStatus::ReadOnly;
            }
            Owner::Busy | Owner::Unavailable => {}
        }
    }
}

#[cfg(test)]
mod tests;
