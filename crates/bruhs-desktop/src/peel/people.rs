use super::server_client::ServerClient;
use bruhs_models::PersonProfile;
use bruhs_peel::{PeopleHost, PersonChange};

pub(super) struct Host(pub(super) tokio::runtime::Handle);

const CHANGED: &str = "Contact changed. Reload People and review both profiles.";
const FAILED: &str = "Could not verify the change. Check your owner connection and retry.";

impl PeopleHost for Host {
    fn create(&self, person: &PersonProfile) -> Result<PersonProfile, &'static str> {
        let client = super::automations::owner().map_err(|_| FAILED)?;
        self.0.block_on(create(&client, person))
    }

    fn change(
        &self,
        before: &PersonProfile,
        change: &PersonChange,
    ) -> Result<PersonProfile, &'static str> {
        let client = super::automations::owner()
            .map_err(|_| "Connect to the local owner service to edit contacts.")?;
        self.0.block_on(apply(&client, before, change))
    }
}

async fn create(
    client: &ServerClient,
    person: &PersonProfile,
) -> Result<PersonProfile, &'static str> {
    let name = person.display_name.trim();
    if name.is_empty()
        || name != person.display_name
        || person.id.trim() != person.id
        || bruhs_models::ids::validate_id(&person.id).is_err()
        || !person.tracked
        || !person.aliases.is_empty()
        || !person.observations.is_empty()
        || person.voice_embedding.is_some()
    {
        return Err(CHANGED);
    }
    let saved = client.create_person(person).await.map_err(|_| FAILED)?;
    if saved != *person {
        return Err(CHANGED);
    }
    Ok(saved)
}

async fn apply(
    client: &ServerClient,
    before: &PersonProfile,
    change: &PersonChange,
) -> Result<PersonProfile, &'static str> {
    let valid = |profile: &PersonProfile| {
        profile.id.trim() == profile.id
            && bruhs_models::ids::validate_id(&profile.id).is_ok()
            && !profile.display_name.trim().is_empty()
    };
    if !valid(before)
        || matches!(change,PersonChange::Merge(target) if !valid(target)||target.id==before.id)
    {
        return Err(CHANGED);
    }
    let contacts = client.list_people().await.map_err(|_| FAILED)?;
    let current = |id: &str| {
        let mut same = contacts.iter().filter(|profile| profile.id == id);
        let first = same.next();
        if same.next().is_some() {
            Err(CHANGED)
        } else {
            Ok(first)
        }
    };
    let id = &before.id;
    let source = current(id)?;
    if let PersonChange::Merge(target) = change {
        let survivor = current(&target.id)?.ok_or(CHANGED)?;
        if source.is_none() && change.accepts(before, survivor) {
            let resolved = client
                .resolve_person_merges(std::slice::from_ref(id))
                .await
                .map_err(|_| FAILED)?;
            if matches!(resolved.as_slice(),[link] if link.source_id==*id && link.target==*survivor)
            {
                return Ok(survivor.clone());
            }
        }
        if survivor != target.as_ref() {
            return Err(CHANGED);
        }
    } else if let Some(applied) = source.filter(|profile| change.accepts(before, profile)) {
        return Ok(applied.clone());
    }
    if source != Some(before) {
        return Err(CHANGED);
    }
    let result = match change {
        PersonChange::Merge(target) => client.merge_people(id, &target.id).await,
        PersonChange::Rename(name) => client.rename_person(id, name).await,
        PersonChange::Aliases(names) => client.set_person_aliases(id, names.clone()).await,
        PersonChange::Track(tracked) => client.set_person_tracked(id, *tracked).await,
    }
    .map_err(|_| FAILED)?;
    change
        .accepts(before, &result)
        .then_some(result)
        .ok_or(FAILED)
}

#[cfg(test)]
#[path = "people/tests.rs"]
mod tests;
