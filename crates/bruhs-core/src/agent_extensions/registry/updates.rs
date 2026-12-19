//! Update private registry installations while retaining each instance's overrides.
use super::{catalog, prepare, Agent, Catalog, Prepared};
use crate::agent_extensions::{instances, load_config};
use bruhs_models::agent_extensions::{same_environment_name, AcpInstance, AcpVariable};
use bruhs_models::semver::Version;
use std::{cmp::Ordering, io, path::Path};

#[derive(Clone)]
pub struct Installed {
    instance: AcpInstance,
    pub state: State,
}

#[derive(Clone)]
pub enum State {
    Installed,
    Current,
    Unavailable,
    Ahead,
    UnknownVersion,
    Update(Agent),
    Repair(Agent),
}

impl Installed {
    pub fn id(&self) -> &str {
        &self.instance.id
    }
    pub fn name(&self) -> &str {
        &self.instance.name
    }
    pub fn version(&self) -> &str {
        &self
            .instance
            .registry
            .as_ref()
            .expect("registry instance")
            .version
    }
    pub fn target(&self) -> Option<&Agent> {
        match &self.state {
            State::Update(target) | State::Repair(target) => Some(target),
            _ => None,
        }
    }
    /// Use the exact entry reviewed by the user. The final compare-and-swap
    /// also catches changes made in another window during package preparation.
    pub async fn apply(&self) -> io::Result<Self> {
        let agent = self
            .target()
            .ok_or_else(|| io::Error::other("Check this provider for updates first."))?;
        let installed = load_config()?
            .acp
            .into_iter()
            .find(|i| {
                i.id == self.id()
                    && i.command == self.instance.command
                    && i.registry == self.instance.registry
            })
            .ok_or_else(|| {
                io::Error::other("This installation changed. Check for updates again.")
            })?;
        let prepared = prepare(agent).await?;
        let next = upgraded(&installed, agent, prepared);
        instances::edit(Some(&installed), Some(&next))?;
        Ok(Self {
            instance: next,
            state: State::Current,
        })
    }
}

pub struct Report {
    pub installed: Vec<Installed>,
    pub notice: Option<String>,
}

pub async fn check(online: bool, refresh: bool) -> io::Result<Report> {
    let instances: Vec<_> = load_config()?
        .acp
        .into_iter()
        .filter(|i| i.registry.is_some())
        .collect();
    let mut notice = None;
    let catalog = if online && !instances.is_empty() {
        match catalog(refresh).await {
            Ok(c) => {
                if c.cached {
                    notice = Some("Showing the last available ACP Registry index.".into());
                }
                Some(c)
            }
            Err(e) => {
                notice = Some(format!("Could not check the ACP Registry. {e}"));
                None
            }
        }
    } else {
        None
    };
    Ok(Report {
        installed: instances
            .into_iter()
            .map(|instance| {
                let state = classify(&instance, catalog.as_ref());
                Installed { instance, state }
            })
            .collect(),
        notice,
    })
}

fn classify(instance: &AcpInstance, catalog: Option<&Catalog>) -> State {
    let Some(catalog) = catalog else {
        return State::Installed;
    };
    let origin = instance.registry.as_ref().expect("registry instance");
    let Some(agent) = catalog.agents.iter().find(|a| a.id == origin.agent_id) else {
        return State::Unavailable;
    };
    let version = |s: &str| Version::parse(s.trim_start_matches('v')).ok();
    let order = if origin.version == agent.version {
        Some(Ordering::Equal)
    } else {
        version(&agent.version)
            .zip(version(&origin.version))
            .map(|(a, b)| a.cmp_precedence(&b))
    };
    match order {
        Some(Ordering::Greater) => State::Update(agent.clone()),
        Some(Ordering::Less) => State::Ahead,
        None => State::UnknownVersion,
        Some(Ordering::Equal) if !executable(Path::new(&instance.command)) => {
            State::Repair(agent.clone())
        }
        Some(Ordering::Equal) => State::Current,
    }
}

fn executable(path: &Path) -> bool {
    let Ok(metadata) = path.metadata() else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return false;
        }
    }
    metadata.is_file()
}

fn upgraded(previous: &AcpInstance, agent: &Agent, prepared: Prepared) -> AcpInstance {
    let mut next = previous.clone();
    next.command = prepared.command.to_string_lossy().into_owned();
    let mut origin = agent.origin();
    if let Some(previous) = &previous.registry {
        origin
            .executable_override
            .clone_from(&previous.executable_override);
        origin.auth_method_id.clone_from(&previous.auth_method_id);
    }
    next.registry = Some(origin);
    if let Some(old) = previous
        .registry
        .as_ref()
        .and_then(|origin| origin.defaults.as_ref())
    {
        if next.args == old.args {
            next.args = prepared.args;
        }
        next.environment.retain(|name, variable| {
            let AcpVariable::Plain { value } = variable else {
                return true;
            };
            let previous = old
                .environment
                .iter()
                .find(|(k, _)| same_environment_name(k, name));
            if !previous.is_some_and(|(_, v)| v == value) {
                return true;
            }
            if let Some((_, new)) = prepared
                .environment
                .iter()
                .find(|(k, _)| same_environment_name(k, name))
            {
                value.clone_from(new);
                true
            } else {
                false
            }
        });
        for (name, value) in prepared.environment {
            if !old
                .environment
                .keys()
                .chain(next.environment.keys())
                .any(|k| same_environment_name(k, &name))
            {
                next.environment.insert(name, AcpVariable::Plain { value });
            }
        }
    }
    next
}

#[cfg(test)]
mod tests;
