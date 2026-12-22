use crate::dock::workspace_edit::{commit, object};
use bruhs_models::{FinanceLedger, LifeContext};
use bruhs_os::state_file::{reject_non_file, SaveError};
use serde_json::value::{to_raw_value, RawValue};
use std::{
    collections::{BTreeMap, HashSet},
    fs, io,
    path::Path,
};

#[cfg(test)]
mod tests;

const FIELD: &str = "life_context";

fn workspace(bytes: &[u8]) -> Result<BTreeMap<String, &RawValue>, SaveError> {
    let fields = object(std::str::from_utf8(bytes).map_err(|_| SaveError::Conflict)?)?;
    if fields
        .get("threads")
        .is_some_and(|value| !value.get().starts_with('['))
    {
        return Err(SaveError::Conflict);
    }
    Ok(fields)
}

fn lossless(source: &str, encoded: &str) -> Result<(), SaveError> {
    if source == encoded {
        return Ok(());
    }
    if source.starts_with('{') {
        let known = object(encoded)?;
        for (key, value) in object(source)? {
            lossless(
                value.get(),
                known.get(&key).ok_or(SaveError::Conflict)?.get(),
            )?;
        }
    } else if source.starts_with('[') {
        let old: Vec<&RawValue> = serde_json::from_str(source).map_err(|_| SaveError::Conflict)?;
        let new: Vec<&RawValue> = serde_json::from_str(encoded).map_err(|_| SaveError::Conflict)?;
        if old.len() != new.len() {
            return Err(SaveError::Conflict);
        }
        for (a, b) in old.iter().zip(new) {
            lossless(a.get(), b.get())?;
        }
    } else if encoded.starts_with('"') {
        let value: String = serde_json::from_str(encoded).map_err(|_| SaveError::Conflict)?;
        if source != value
            && !serde_json::from_str::<String>(source).is_ok_and(|text| text == value)
        {
            return Err(SaveError::Conflict);
        }
    } else if encoded.strip_suffix(".0") != Some(source) {
        return Err(SaveError::Conflict);
    }
    Ok(())
}

pub(in crate::dock) fn validate(life: &LifeContext) -> Result<(), SaveError> {
    let finance = &life.finance;
    let health = &life.health;
    let mut seen = HashSet::new();
    for id in finance
        .accounts
        .iter()
        .map(|item| &item.id)
        .chain(finance.transactions.iter().map(|item| &item.id))
        .chain(finance.budgets.iter().map(|item| &item.id))
        .chain(finance.income_streams.iter().map(|item| &item.id))
        .chain(finance.holdings.iter().map(|item| &item.id))
        .chain(health.workouts.iter().map(|item| &item.id))
        .chain(health.sleep.iter().map(|item| &item.id))
        .chain(health.recovery.iter().map(|item| &item.id))
        .chain(health.habits.iter().map(|item| &item.id))
        .chain(&life.dismissed_insight_ids)
    {
        if id.is_empty() || id.trim() != id || id.chars().any(char::is_control) || !seen.insert(id)
        {
            return Err(SaveError::Conflict);
        }
    }
    Ok(())
}

fn decode(raw: Option<&RawValue>) -> Result<LifeContext, SaveError> {
    let Some(raw) = raw else {
        return Ok(LifeContext::default());
    };
    let life: LifeContext = serde_json::from_str(raw.get()).map_err(|_| SaveError::Conflict)?;
    validate(&life)?;
    let encoded = to_raw_value(&life).map_err(|_| SaveError::Conflict)?;
    lossless(raw.get(), encoded.get())?;
    Ok(life)
}

pub(super) fn read(path: &Path) -> Result<LifeContext, SaveError> {
    reject_non_file(path)?;
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(LifeContext::default()),
        Err(error) => return Err(error.into()),
    };
    decode(workspace(&bytes)?.get(FIELD).copied())
}

pub(super) fn save(
    path: &Path,
    before: &LifeContext,
    after: &LifeContext,
) -> Result<(), SaveError> {
    validate(after)?;
    validate_links(&before.finance, &after.finance)?;
    let next = to_raw_value(after).map_err(|_| SaveError::Conflict)?;
    if serde_json::from_str::<LifeContext>(next.get()).map_err(|_| SaveError::Conflict)? != *after {
        return Err(SaveError::Conflict);
    }
    commit(
        path,
        |bytes| {
            let mut fields = workspace(bytes)?;
            if decode(fields.get(FIELD).copied())? != *before {
                return Err(SaveError::Conflict);
            }
            fields.insert(FIELD.into(), next.as_ref());
            serde_json::to_vec(&fields)
                .map_err(|_| SaveError::from("Could not encode the workspace."))
        },
        &mut false,
        || {},
    )
}

fn validate_links(before: &FinanceLedger, after: &FinanceLedger) -> Result<(), SaveError> {
    fn check<T: PartialEq>(
        accounts: &HashSet<&str>,
        before: &[T],
        after: &[T],
        fields: impl Fn(&T) -> (&str, Option<&str>),
    ) -> Result<(), SaveError> {
        let mut existing = None;
        for row in after {
            let (id, account) = fields(row);
            if account.is_none_or(|key| accounts.contains(key)) {
                continue;
            }
            let rows = existing.get_or_insert_with(|| {
                before
                    .iter()
                    .map(|item| (fields(item).0, item))
                    .collect::<BTreeMap<_, _>>()
            });
            if rows.get(id).copied() != Some(row) {
                return Err(SaveError::Conflict);
            }
        }
        Ok(())
    }
    let accounts = after.accounts.iter().map(|row| row.id.as_str()).collect();
    check(
        &accounts,
        &before.transactions,
        &after.transactions,
        |row| (&row.id, row.account_id.as_deref()),
    )?;
    check(&accounts, &before.holdings, &after.holdings, |row| {
        (&row.id, row.account_id.as_deref())
    })
}
