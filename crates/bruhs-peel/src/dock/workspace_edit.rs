use crate::workspace_copy::install;
use bruhs_os::state_file::{guarded_write, reject_non_file, DiskVersion, SaveError};
use serde::{
    de::{MapAccess, Visitor},
    Deserializer, Serialize,
};
use serde_json::value::{to_raw_value, RawValue};
use std::{collections::BTreeMap, fmt, fs, io, path::Path};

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
    let path = std::path::absolute(path)?;
    let mut name = path.file_name().ok_or(SaveError::Conflict)?.to_os_string();
    name.push(".bak");
    let backup = path.with_file_name(name);
    for _ in 0..3 {
        reject_non_file(&path)?;
        let previous = match fs::read(&path) {
            Ok(bytes) => Some(bytes),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        let mut expected = previous
            .as_deref()
            .map_or(DiskVersion::Missing, DiskVersion::of_bytes);
        let candidate = patch(previous.as_deref().unwrap_or(br#"{"threads":[]}"#))?;
        let result = guarded_write(&path, &mut expected, &candidate, |bytes| {
            reject_non_file(&backup)?;
            if let Some(old) = &previous {
                install(&backup, old, false)?;
            }
            *publishing = true;
            install(&path, bytes, previous.is_none())?;
            after();
            Ok(())
        });
        if !matches!(result, Err(SaveError::Conflict)) {
            return result;
        }
    }
    Err(SaveError::Conflict)
}
