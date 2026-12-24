use super::{Disk, Phase, Recovery, Workspace};
use crate::Sidebar;
use bruhs_models::logic::desktop_store as shared;
use bruhs_os::state_file::{self, commit_patch, CommitOptions, OwnerLease, SaveError};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

mod diff;
mod load;
mod migrate;
mod view;

#[derive(Clone, Default)]
pub(super) struct Extras {
    titles: BTreeMap<String, crate::titles::Pending>,
    ranks: BTreeMap<String, (Option<i64>, Option<i64>)>,
    artwork: crate::projects::art::Saved,
    placement: crate::chat::placement::Saved,
    pulls: crate::panel::lifecycle::Observations,
    collapsed: Option<Arc<std::collections::BTreeSet<String>>>,
    roles: Option<serde_json::Value>,
    labs: Option<crate::dock::settings::labs::Flags>,
    suggestions: Option<bool>,
    maintenance: Option<crate::dock::settings::maintenance::Preferences>,
    meetings: Option<Arc<bruhs_models::MeetingPrefs>>,
    environment_icon: Option<String>,
    share_favorites: Option<bool>,
    project_links: Option<serde_json::Map<String, serde_json::Value>>,
    shortcut_links: Option<serde_json::Map<String, serde_json::Value>>,
}

impl Extras {
    pub(super) fn capture(sidebar: &Sidebar) -> Self {
        let ranks = sidebar
            .threads
            .iter()
            .chain(&sidebar.archive.threads)
            .map(|(id, t)| (id.clone(), (t.shelf.pin_rank, t.shelf.active_rank)))
            .collect();
        Self {
            titles: sidebar.pending_titles(),
            ranks,
            collapsed: sidebar
                .folders
                .enabled
                .then(|| sidebar.folders.collapsed.clone()),
            pulls: sidebar
                .panel
                .lifecycle
                .as_ref()
                .map(|state| state.observations.clone())
                .unwrap_or_default(),
            artwork: sidebar.project_marks.saved.clone(),
            placement: crate::chat::placement::Saved::capture(sidebar),
            roles: sidebar.live.as_ref().map(|live| live.roles.saved()),
            labs: sidebar.dock.labs.flags.map(|mut p| {
                p.simlock_hosts = sidebar.dock.simlock_hosts;
                p
            }),
            suggestions: sidebar.dock.labs.suggestions,
            maintenance: sidebar.dock.maintenance.prefs,
            meetings: sidebar.dock.meetings.prefs.clone(),
            environment_icon: sidebar.dock.environments.icon.clone(),
            share_favorites: sidebar.dock.environments.saved.favorites,
            project_links: sidebar.dock.environments.saved.projects.clone(),
            shortcut_links: sidebar.dock.environments.saved.shortcuts.clone(),
        }
    }
}

pub(super) struct Writer {
    path: PathBuf,
    phone: PathBuf,
    written: u64,
    baseline: view::View,
    _lease: Option<OwnerLease>,
}

impl Writer {
    pub(super) fn phone_directory(&self) -> PathBuf {
        self.phone.clone()
    }

    pub(super) fn write(&mut self, generation: u64, state: Workspace) -> io::Result<()> {
        if generation <= self.written {
            return Ok(());
        }
        let mut next = view::View::of(&state).map_err(io::Error::other)?;
        let options = CommitOptions {
            missing: shared::EMPTY_STORE,
            ..CommitOptions::default()
        };
        let baseline = &self.baseline;
        let mut waits = 0;
        loop {
            let result = commit_patch(&self.path, &options, |bytes| {
                let doc = std::str::from_utf8(bytes)
                    .map_err(|_| SaveError::from("The saved workspace is not UTF-8."))?;
                diff::apply(doc, baseline, &next)
                    .map(String::into_bytes)
                    .map_err(|error| SaveError::Io(error.to_string()))
            });
            match result {
                Err(SaveError::Busy) if waits < BUSY_WAITS => {
                    waits += 1;
                    std::thread::sleep(BUSY_WAIT);
                }
                other => {
                    other.map_err(io::Error::other)?;
                    break;
                }
            }
        }
        if let Some(serde_json::Value::Object(previous)) =
            self.baseline.root.remove("custom_themes")
        {
            let current = next
                .root
                .entry("custom_themes")
                .or_insert_with(|| serde_json::json!({}));
            if let Some(fields) = current.as_object_mut() {
                for (key, value) in previous {
                    fields.entry(key).or_insert(value);
                }
            }
        }
        self.baseline = next;
        self.written = generation;
        Ok(())
    }
}

const BUSY_WAITS: u32 = 10;
const BUSY_WAIT: std::time::Duration = std::time::Duration::from_millis(25);
const BUSY: &str = "Read only, another window owns this workspace";
const RECOVERED: &str = "Read only, recovered from the backup";

pub(in crate::chat) fn open(
    mut initial: Sidebar,
    data_dir: &Path,
    path: &Path,
) -> io::Result<Sidebar> {
    let lease = match OwnerLease::acquire(path, &format!("peel {}", std::process::id())) {
        Ok(lease) => Some(lease),
        Err(SaveError::Busy) => None,
        Err(error) => return Err(io::Error::other(error)),
    };
    let directory = data_dir.join("peel");
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true).create(&directory)?;
    if !fs::symlink_metadata(&directory)?.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "The Peel data folder is not a directory.",
        ));
    }
    if lease.is_some() {
        migrate::run(path, &directory).log();
    }
    let mut read_only = lease.is_none().then_some(BUSY);
    state_file::reject_non_file(path)?;
    let bytes = match fs::read(path) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let doc = bytes.as_deref().unwrap_or(shared::EMPTY_STORE);
    let adopted = std::str::from_utf8(doc)
        .ok()
        .and_then(|text| shared::store_version(text).ok().flatten());
    let (mut sidebar, injected) = match load::restore(&mut initial, doc, read_only.is_none()) {
        Ok(opened) => opened,
        Err(error) => {
            let backup = fs::read(state_file::backup_path(path)).map_err(|_| error)?;
            read_only = Some(RECOVERED);
            load::restore(&mut initial, &backup, false)?
        }
    };
    #[cfg(target_os = "macos")]
    sidebar.panel.track_saved_profiles();
    let initial_model = sidebar.models.initial.id.clone();
    let recovery = Recovery {
        root: path.display().to_string(),
        provider: bruhs_models::agent::AgentProvider::for_model(&initial_model),
        disk: Arc::new(Mutex::new(Disk::Store(Box::new(Writer {
            path: path.to_owned(),
            phone: directory.join("desktop.connect"),
            written: 0,
            baseline: view::View::default(),
            _lease: lease,
        })))),
        dirty: false,
        phase: Phase::Idle,
        generation: 0,
        live_store: true,
        read_only,
    };
    let live = sidebar.live.as_ref().expect("live");
    let mut baseline =
        view::View::of(&Workspace::capture(&sidebar, live, &recovery)).map_err(io::Error::other)?;
    baseline
        .threads
        .retain(|thread| Some(&thread.id) != injected.as_ref());
    if let Some(library) = sidebar
        .layout
        .themes
        .library
        .as_ref()
        .filter(|v| v.is_object())
    {
        baseline
            .root
            .insert("custom_themes".into(), library.clone());
    }
    if adopted.is_none() {
        if let Some(serde_json::Value::Object(blob)) = baseline.root.get_mut(shared::keys::PEEL) {
            blob.remove(shared::keys::root::STORE_VERSION);
        }
    }
    if let Disk::Store(writer) = &mut *recovery.disk.lock().expect("store writer") {
        writer.baseline = baseline;
    }
    sidebar.live.as_mut().expect("live").recovery = Some(recovery);
    Ok(sidebar)
}

#[cfg(test)]
mod tests;
