use super::*;
use crate::dock::workspace_edit::{commit, encode, object};
use bruhs_os::state_file::SaveError;

const NAME: Key = "people-create-name";
const STALE: &str = "Contact changed. Refresh People to review it.";
const LOCAL: &str = "Saved on this device. Sync pending.";
const FAILED: &str = "Couldn’t save. Check the workspace and retry.";
const SAVED: &str = "Person saved.";

#[derive(Default)]
pub(in crate::dock::library) struct Draft {
    name: String,
    status: Option<&'static str>,
    attempted: Option<Arc<PersonProfile>>,
    active: Option<Arc<Request>>,
}

pub(crate) struct Request {
    path: PathBuf,
    profile: Arc<PersonProfile>,
    retry: bool,
    selection: Option<u64>,
    rows: u64,
    query: String,
    filter: usize,
}

#[derive(Clone)]
pub(crate) enum Command {
    Name(String),
    Add,
    Retry(u64),
    Finished(
        Arc<Request>,
        Result<(Arc<Content>, &'static str), &'static str>,
    ),
}

fn command(cmd: Command) -> Action {
    edit(super::super::Edit::Create(cmd))
}

fn pending(
    cache: &crate::dock::workspace_edit::Fields<'_>,
    person: &PersonProfile,
) -> Result<Vec<String>, SaveError> {
    let records: Vec<load::Object<PersonProfile>> =
        serde_json::from_str(cache.get("records").ok_or(SaveError::Conflict)?.get())
            .map_err(|_| SaveError::Conflict)?;
    let records = load::records(records, |p| &p.id).map_err(|_| SaveError::Conflict)?;
    let mut entries = records.iter().filter(|record| record.id == person.id);
    if entries.next() != Some(person)
        || entries.next().is_some()
        || cache
            .get("merge_archives")
            .map(|value| object(value.get()))
            .transpose()?
            .is_some_and(|values| values.contains_key(&person.id))
    {
        return Err(SaveError::Conflict);
    }
    let ids: Vec<String> = serde_json::from_str(
        cache
            .get("pending_creates")
            .ok_or(SaveError::Conflict)?
            .get(),
    )
    .map_err(|_| SaveError::Conflict)?;
    if ids.iter().filter(|id| **id == person.id).count() != 1 {
        return Err(SaveError::Conflict);
    }
    Ok(ids)
}

fn patch(bytes: &[u8], person: &PersonProfile, acknowledge: bool) -> Result<Vec<u8>, SaveError> {
    let mut fields = object(std::str::from_utf8(bytes).map_err(|_| SaveError::Conflict)?)?;
    if fields
        .get("threads")
        .is_some_and(|v| !v.get().starts_with('['))
    {
        return Err(SaveError::Conflict);
    }
    let updated = if acknowledge {
        let mut cache = object(fields.get("people_cache").ok_or(SaveError::Conflict)?.get())?;
        let mut ids = pending(&cache, person)?;
        ids.retain(|id| *id != person.id);
        let remaining = encode(&ids)?;
        cache.insert("pending_creates".into(), &remaining);
        encode(&cache)?
    } else {
        crate::dock::capture::contact(&fields, person)?
    };
    fields.insert("people_cache".into(), &updated);
    serde_json::to_vec(&fields).map_err(|_| SaveError::Conflict)
}

fn syncable(person: &PersonProfile) -> bool {
    bruhs_models::ids::validate_id(&person.id).is_ok()
        && person.id.trim() == person.id
        && !person.display_name.is_empty()
        && person.display_name.trim() == person.display_name
        && person.tracked
        && person.voice_embedding.is_none()
        && person.observations.is_empty()
        && person.aliases.is_empty()
}

impl Request {
    fn save(
        &self,
        host: Option<Arc<dyn PeopleHost>>,
    ) -> Result<(Arc<Content>, &'static str), &'static str> {
        let person = self.profile.as_ref();
        bruhs_os::state_file::reject_non_file(&self.path).map_err(|_| STALE)?;
        let read = || load::read(&self.path, Page::People).map(Arc::new);
        if !self.retry
            && commit(
                &self.path,
                |bytes| patch(bytes, person, false),
                &mut false,
                || {},
            )
            .is_err()
        {
            let existing = read().map_err(|_| FAILED)?;
            if !matches!(existing.as_ref(), Content::People(people, _, _) if people.iter().any(|p| p == &self.profile))
            {
                return Err(FAILED);
            }
        }
        let mut status = LOCAL;
        if let Some(host) = host {
            if !syncable(person) {
                return Err(STALE);
            }
            let bytes = std::fs::read(&self.path).map_err(|_| STALE)?;
            patch(&bytes, person, true).map_err(|_| STALE)?;
            if host.create(person).as_ref().ok() == Some(person) {
                commit(
                    &self.path,
                    |bytes| patch(bytes, person, true),
                    &mut false,
                    || {},
                )
                .map_err(|_| STALE)?;
                status = SAVED;
            }
        }
        Ok((read().map_err(|_| STALE)?, status))
    }
}

impl Sidebar {
    pub(in crate::dock::library) fn create_contact(
        &mut self,
        cmd: Command,
        cx: &mut Context<Action>,
    ) {
        let writable = self.local_writable() && cfg!(target_os = "macos");
        let visible = self.dock.page == Page::People
            && matches!(self.dock.library.status, Status::Ready)
            && !self.dock.library.editing();
        let library = &mut self.dock.library;
        let directory = &mut library.people;
        let draft = &mut directory.draft;
        if let Command::Finished(request, result) = cmd {
            if !draft
                .active
                .as_ref()
                .is_some_and(|active| Arc::ptr_eq(active, &request))
            {
                return;
            }
            draft.active = None;
            if library.source.as_ref() != Some(&request.path) || !writable {
                *draft = Draft::default();
                return;
            }
            match result {
                Ok((data, status)) => {
                    if !request.retry {
                        draft.name.clear();
                        draft.attempted = None;
                    }
                    draft.status = None;
                    if visible && directory.related.is_none() {
                        let unchanged = directory.next_key == request.rows
                            && directory.query == request.query
                            && directory.filter == request.filter
                            && directory.selected_key() == request.selection;
                        if !request.retry && unchanged {
                            directory.query.clear();
                            directory.filter = 0;
                            directory.page = 0;
                            directory.profile = None;
                            directory.selected_row = None;
                            library.linked = None;
                        }
                        if unchanged {
                            directory.load(data, cx);
                            directory.draft.status = Some(status);
                        } else {
                            directory.replace_directory(data, cx);
                        }
                        cx.announce(status);
                    }
                }
                Err(message) => {
                    draft.status = Some(message);
                    if visible {
                        cx.announce(message);
                    }
                }
            }
            return;
        }
        if !writable || !visible || directory.related.is_some() || draft.active.is_some() {
            return;
        }
        let Some(path) = library.source.clone() else {
            return;
        };
        let host = library.people_host.clone();
        let retry = matches!(cmd, Command::Retry(_));
        let profile = match cmd {
            Command::Name(name) => {
                if draft.name.trim() != name.trim() {
                    draft.attempted = None;
                }
                draft.name = name;
                draft.status = None;
                return;
            }
            Command::Add => {
                let name = draft.name.trim();
                if name.is_empty() {
                    draft.status = Some(copy::CREATE_BLANK);
                    cx.focus(NAME);
                    cx.announce(copy::CREATE_BLANK);
                    return;
                }
                draft
                    .attempted
                    .get_or_insert_with(|| {
                        let time = bruhs_models::EpochMs::now().as_millis();
                        Arc::new(PersonProfile {
                            created_at: time,
                            updated_at: time,
                            ..PersonProfile::new(name)
                        })
                    })
                    .clone()
            }
            Command::Retry(key) if host.is_some() && directory.selected_key() == Some(key) => {
                let Some(person) = directory
                    .selected_person()
                    .filter(|p| directory.metadata.pending.contains(&p.id) && syncable(p))
                else {
                    return;
                };
                Arc::new(person.clone())
            }
            _ => return,
        };
        let request = Arc::new(Request {
            selection: directory.selected_key(),
            rows: directory.next_key,
            query: directory.query.clone(),
            filter: directory.filter,
            path,
            profile,
            retry,
        });
        let job = Arc::clone(&request);
        if cx.submit("people-create-work", move || {
            let result = job.save(host);
            command(Command::Finished(job, result))
        }) {
            directory.draft.active = Some(request);
            directory.draft.status = Some(if retry { "Syncing…" } else { "Saving…" });
        }
    }
}

impl State {
    pub(super) fn dismiss_receipt(&mut self) {
        if matches!(self.draft.status, Some(SAVED | LOCAL)) {
            self.draft.status = None;
        }
    }

    pub(super) fn controls(&self, width: f64) -> View<Action> {
        let label_style = || ControlStyle {
            text: appearance::small_label(),
            ..Default::default()
        };
        let enabled = self.draft.active.is_none();
        let field = input(NAME, copy::CREATE_PLACEHOLDER, &self.draft.name, |s| {
            command(Command::Name(s))
        })
        .control_style(ControlStyle {
            accessibility_label: Some(copy::CREATE_LABEL.into()),
            ..appearance::field_style(false, None)
        })
        .on_submit(command(Command::Add))
        .enabled(enabled);
        let add = appearance::controls()
            .button(
                "people-create",
                copy::CREATE_BUTTON,
                command(Command::Add),
                bruhs_ui::controls::ButtonStyle::Primary,
                appearance::theme().window,
            )
            .width(104)
            .enabled(enabled);
        let create = column([
            label("people-create-label", copy::CREATE_LABEL)
                .height(18)
                .control_style(label_style()),
            row([field, add]).gap(8).height(34),
        ])
        .gap(4)
        .height(56);
        let search = column([
            label("people-search-label", copy::SEARCH_LABEL)
                .height(18)
                .control_style(label_style()),
            self.search(true),
        ])
        .gap(4)
        .height(56);
        if width < 550. {
            column([create, search]).gap(6).height(118)
        } else {
            row([create, search]).gap(16).height(56)
        }
    }

    pub(super) fn status(&self, width: f64) -> Option<View<Action>> {
        self.draft.status.map(|status| {
            label("people-create-status", status)
                .control_style(ControlStyle {
                    wrap_label: true,
                    text: appearance::small_label(),
                    ..Default::default()
                })
                .height(if width < 390. { 32 } else { 20 })
        })
    }

    pub(super) fn retry(&self, host: bool) -> Option<View<Action>> {
        let person = self.selected_person()?;
        if !self.metadata.pending.contains(&person.id) {
            return None;
        }
        let status = label(
            "people-pending",
            if self.draft.status == Some(LOCAL) {
                "Not synced"
            } else {
                "Sync pending"
            },
        );
        if host && syncable(person) {
            let retry = button(
                "people-retry",
                "Retry sync",
                command(Command::Retry(self.selected_key()?)),
            )
            .enabled(self.draft.active.is_none())
            .control_style(ControlStyle {
                #[cfg(target_os = "macos")]
                return_activates: true,
                centered: true,
                text: appearance::small_action(),
                ..Default::default()
            })
            .background(appearance::theme().surface)
            .corner_radius(6)
            .accessibility(format!("Retry sync for {}", person.display_name))
            .width(104);
            Some(row([status, retry]).gap(8).height(34).center_items())
        } else {
            Some(status.height(24))
        }
    }
}

#[cfg(test)]
mod tests;
