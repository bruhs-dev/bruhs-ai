//! Individual edits from the desktop provider editor share the Workbench lock.
use super::{environment, load_config_at, lock_config};
use bruhs_models::agent_extensions::AcpInstance;
use std::{io, path::Path};

/// Compare the instance shown in the editor with its current value before
/// saving. Changes to other agents and prices are retained.
pub fn edit(expected: Option<&AcpInstance>, next: Option<&AcpInstance>) -> io::Result<()> {
    edit_with_values(expected, next, Default::default())
}

pub fn edit_with_values(
    expected: Option<&AcpInstance>,
    next: Option<&AcpInstance>,
    values: environment::DeviceValues,
) -> io::Result<()> {
    edit_at(&super::directory()?, expected, next, values)
}

fn edit_at(
    root: &Path,
    expected: Option<&AcpInstance>,
    next: Option<&AcpInstance>,
    values: environment::DeviceValues,
) -> io::Result<()> {
    let id = expected
        .or(next)
        .ok_or_else(|| io::Error::other("Choose an ACP instance."))?
        .id
        .as_str();
    if let Some(agent) = next {
        if agent.id != id {
            return Err(io::Error::other("An existing instance ID cannot change."));
        }
        agent.validate().map_err(io::Error::other)?;
    }
    let _lock = lock_config(root)?;
    let previous = load_config_at(root)?;
    let mut config = previous.clone();
    let index = config.acp.iter().position(|agent| agent.id == id);
    let current = index.map(|index| &config.acp[index]);
    // OrderedMap equality ignores order, but the order of the editor rows is saved.
    let reordered = current
        .zip(expected)
        .is_some_and(|(a, b)| a.environment.as_slice() != b.environment.as_slice());
    if current != expected || reordered {
        let message = if expected.is_none() {
            "That instance ID is already in use. Choose another ID."
        } else {
            "This instance changed in another editor. Reopen it to use the current settings."
        };
        return Err(io::Error::other(message));
    }
    if let (None, Some(origin)) = (index, next.and_then(|a| a.registry.as_ref())) {
        if config
            .acp
            .iter()
            .filter_map(|a| a.registry.as_ref())
            .any(|o| o.agent_id == origin.agent_id)
        {
            return Err(io::Error::other(
                "This registry agent has already been added.",
            ));
        }
    }
    match (index, next) {
        (Some(index), Some(agent)) => config.acp[index] = agent.clone(),
        (None, Some(agent)) => config.acp.push(agent.clone()),
        (Some(index), None) => {
            config.acp.remove(index);
        }
        (None, None) => unreachable!(),
    }
    environment::persist(root, &previous, &config, values)
}

#[cfg(test)]
mod tests;
