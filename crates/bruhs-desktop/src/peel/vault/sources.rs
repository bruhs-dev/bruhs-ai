use super::Handle;
use bruhs_core::secret_sources::{self as core, Change, SecretReference, SecretSources};
use bruhs_peel::secret_sources::{
    Binding, Data, Error, Operation as Op, Outcome, Reply, Request, Source,
};

fn snapshot(data: &SecretSources) -> Data {
    Data {
        sources: data
            .sources
            .iter()
            .map(|(id, s)| {
                (
                    id.clone(),
                    Source {
                        name: s.name.clone(),
                        account: s.account.clone(),
                    },
                )
            })
            .collect(),
        bindings: data
            .bindings
            .iter()
            .map(|b| Binding {
                source: b.source.clone(),
                reference: b.reference.clone(),
                variable: b.variable.clone(),
                target: b.target.clone(),
            })
            .collect(),
    }
}
fn consumers(source: &str) -> Result<Vec<String>, Error> {
    let mut rows = bruhs_core::text_generators::secret_source_consumers(source)
        .map_err(|_| Error::Failed)?
        .into_iter()
        .map(|label| format!("{label} (API key)"))
        .collect::<Vec<_>>();
    rows.extend(
        bruhs_core::agent_extensions::environment::source_consumers(source)
            .map_err(|_| Error::Failed)?,
    );
    rows.extend(bruhs_core::usage_hubs::source_consumers(source).map_err(|_| Error::Failed)?);
    rows.sort();
    Ok(rows)
}

fn problem(e: &std::io::Error) -> Error {
    match e.kind() {
        std::io::ErrorKind::WouldBlock => Error::Changed,
        std::io::ErrorKind::InvalidInput => Error::Invalid(
            "Check the provider, variable and reference. Some names are reserved for the host.",
        ),
        _ => Error::Failed,
    }
}

pub(super) fn execute(runtime: &Handle, request: &Request) -> Outcome {
    let saved = core::review_configuration().map_err(|_| Error::Failed)?;
    execute_with(
        |field| runtime.block_on(saved.check_if_current(field)),
        request,
        &saved,
        consumers,
        core::change_if_current,
    )
}
fn execute_with(
    check: impl FnOnce(&SecretReference) -> std::io::Result<()>,
    request: &Request,
    saved: &SecretSources,
    get_consumers: impl FnOnce(&str) -> Result<Vec<String>, Error>,
    write: impl FnOnce(&SecretSources, Change) -> std::io::Result<SecretSources>,
) -> Outcome {
    let fresh = snapshot(saved);
    if matches!(request.op, Op::Load) {
        return Ok(Reply::Loaded(fresh));
    }
    if request.expected != fresh {
        return Err(Error::Changed);
    }
    request.validate()?;
    let change = match &request.op {
        Op::Load => unreachable!(),
        Op::Consumers(id) => return Ok(Reply::Consumers(get_consumers(id)?)),
        Op::Check { source, reference } => {
            let field = SecretReference {
                source: source.clone(),
                reference: reference.clone(),
            };
            saved
                .can_check_reference(&field)
                .map_err(|_| Error::Invalid("Check the 1Password reference format."))?;
            check(&field).map_err(|e| {
                if e.kind() == std::io::ErrorKind::WouldBlock {
                    Error::Changed
                } else {
                    Error::CheckFailed
                }
            })?;
            return Ok(Reply::Checked);
        }
        Op::Save(id, s) => Change::SaveSource(
            id.clone(),
            core::Source {
                name: s.name.clone(),
                account: s.account.clone(),
            },
        ),
        Op::Bind(b) => Change::Bind(core::Binding {
            source: b.source.clone(),
            reference: b.reference.clone(),
            target: b.target.clone(),
            variable: b.variable.clone(),
        }),
        Op::Unbind(b) => Change::Unbind {
            target: b.target.clone(),
            variable: b.variable.clone(),
        },
        Op::Remove(id, approved) => {
            if &get_consumers(id)? != approved {
                return Err(Error::Changed);
            }
            Change::RemoveSource(id.clone())
        }
    };
    let updated = write(saved, change).map_err(|e| problem(&e))?;
    Ok(Reply::Loaded(snapshot(&updated)))
}

#[cfg(test)]
#[path = "sources/tests.rs"]
mod tests;
