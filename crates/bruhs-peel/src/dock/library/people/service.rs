use bruhs_models::PersonProfile;
use std::sync::Arc;

/// A single reviewed change to an owner-managed identity.
#[derive(Clone)]
pub enum PersonChange {
    Rename(String),
    Aliases(Vec<String>),
    Track(bool),
    /// Retain this exact profile as the surviving contact.
    Merge(Arc<PersonProfile>),
}

impl PersonChange {
    /// Check the canonical response, including opt-outs and the identity of the survivor.
    pub fn accepts(&self, before: &PersonProfile, after: &PersonProfile) -> bool {
        let mut expected = before.clone();
        match self {
            Self::Rename(name) => expected.display_name.clone_from(name),
            Self::Aliases(names) => expected.aliases.clone_from(names),
            Self::Track(tracked) => expected.tracked = *tracked,
            Self::Merge(target) => {
                if target.id == before.id || after.updated_at <= target.updated_at {
                    return false;
                }
                expected.clone_from(target);
                expected
                    .observations
                    .extend_from_slice(&before.observations);
                if expected.voice_embedding.is_none() {
                    expected.voice_embedding.clone_from(&before.voice_embedding);
                }
                expected.tracked &= before.tracked;
                for name in std::iter::once(&before.display_name).chain(&before.aliases) {
                    if !bruhs_models::person_answers_to(&expected, name) {
                        expected.aliases.push(name.clone());
                    }
                }
            }
        }
        expected.updated_at = after.updated_at;
        before.updated_at < after.updated_at && expected == *after
    }
}

/// Worker-thread transport for authorized, synchronized People profiles.
pub trait PeopleHost: Send + Sync {
    fn create(&self, _person: &PersonProfile) -> Result<PersonProfile, &'static str> {
        Err("Contact sync is unavailable.")
    }

    /// Verify that the reviewed profiles are current before applying one change.
    fn change(
        &self,
        before: &PersonProfile,
        change: &PersonChange,
    ) -> Result<PersonProfile, &'static str>;
}
