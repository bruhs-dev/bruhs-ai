use bruhs_os::state_file::{commit_patch_observed, CommitOptions, CommitStage, SaveError};
use serde::{
    de::{MapAccess, Visitor},
    Deserializer, Serialize,
};
use serde_json::value::{to_raw_value, RawValue};
use std::{collections::BTreeMap, fmt, path::Path};

pub(super) type Fields<'a> = BTreeMap<String, &'a RawValue>;

pub(super) fn object(text: &str) -> Result<Fields<'_>, SaveError> {
    struct Unique;
    impl<'de> Visitor<'de> for Unique {
        type Value = Fields<'de>;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("an object with unique fields")
        }

        fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
            let mut fields = Fields::new();
            while let Some((key, value)) = map.next_entry()? {
                if fields.insert(key, value).is_some() {
                    return Err(serde::de::Error::custom("duplicate field"));
                }
            }
            Ok(fields)
        }
    }
    let mut input = serde_json::Deserializer::from_str(text);
    let fields = input
        .deserialize_map(Unique)
        .map_err(|_| SaveError::Conflict)?;
    input.end().map_err(|_| SaveError::Conflict)?;
    Ok(fields)
}

pub(super) fn encode(value: &impl Serialize) -> Result<Box<RawValue>, SaveError> {
    to_raw_value(value).map_err(|_| SaveError::from("Could not encode the workspace record."))
}

pub(super) fn commit(
    path: &Path,
    patch: impl Fn(&[u8]) -> Result<Vec<u8>, SaveError>,
    publishing: &mut bool,
    after: impl Fn(),
) -> Result<(), SaveError> {
    let options = CommitOptions {
        missing: bruhs_models::logic::desktop_store::EMPTY_STORE,
        ..CommitOptions::default()
    };
    commit_patch_observed(path, &options, patch, |stage| match stage {
        CommitStage::Publishing => *publishing = true,
        CommitStage::Installed(_) => after(),
    })
    .map(drop)
}
