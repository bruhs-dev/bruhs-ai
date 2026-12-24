//! Reads and edits the shortcuts of linked computers. Both desktop clients
//! use this, so an edit is checked, confirmed and retried the same way.
use crate::linked_projects::connection;
use bruhs_models::{
    logic::keybindings::{Delivery, EnvironmentKeybindings, KeybindingEdit, PendingEdit},
    Uuid,
};
use futures_util::future::join_all;
use std::path::PathBuf;
use zeroize::Zeroizing;

const REPLY_BYTES: usize = 256 * 1024;

/// One linked computer and the token its owner issued for its shortcuts.
#[derive(Clone)]
pub struct Connection {
    pub name: String,
    pub endpoint: reqwest::Url,
    pub token: Zeroizing<String>,
    /// Set for an SSH environment. Holds the tunnel's socket while it is connected.
    pub tunnel: Option<Option<PathBuf>>,
}

impl Connection {
    fn client(&self) -> Result<reqwest::Client, String> {
        connection::client(
            self.tunnel
                .as_ref()
                .map(|socket| (self.name.as_str(), socket.clone())),
        )
    }

    /// Open `keybindings.json` in the editor of the linked computer.
    pub async fn open_file(&self) -> Result<(), String> {
        let mut url = self.endpoint.clone();
        url.set_path("/api/keybindings/open");
        let reply = self
            .client()?
            .post(url)
            .bearer_auth(self.token.as_str())
            .send()
            .await
            .map_err(|_| format!("Could not reach {}.", self.name))?;
        if reply.status() != reqwest::StatusCode::NO_CONTENT {
            return Err(format!(
                "{} could not open keybindings.json ({}).",
                self.name,
                reply.status()
            ));
        }
        Ok(())
    }

    /// Read the computer's shortcuts, after applying `edit` there if one is given.
    pub async fn request(
        &self,
        edit: Option<&KeybindingEdit>,
    ) -> Result<EnvironmentKeybindings, String> {
        let http = self.client()?;
        let mut url = self.endpoint.clone();
        url.set_path("/api/keybindings");
        let request = match edit {
            Some(edit) => http.post(url).json(edit),
            None => http.get(url),
        };
        let mut response = request
            .bearer_auth(self.token.as_str())
            .send()
            .await
            .map_err(|_| format!("Could not reach {}.", self.name))?;
        if matches!(
            response.status(),
            reqwest::StatusCode::FORBIDDEN | reqwest::StatusCode::UNAUTHORIZED
        ) {
            return Err(format!(
                "{} denied shortcut access. Link a new grant in Environments.",
                self.name
            ));
        }
        if !response.status().is_success() {
            return Err(format!(
                "{} returned {}. Check the shortcut grant.",
                self.name,
                response.status()
            ));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| format!("Incomplete reply from {}.", self.name))?
        {
            if chunk.len() > REPLY_BYTES.saturating_sub(bytes.len()) {
                return Err("The host’s keybindings exceed the size limit.".into());
            }
            bytes.extend_from_slice(&chunk);
        }
        let snapshot: EnvironmentKeybindings = serde_json::from_slice(&bytes)
            .map_err(|_| format!("{} returned an unreadable keybindings file.", self.name))?;
        crate::keybinding_file::validate_rules(&snapshot.rules)
            .map_err(|error| format!("{}: {error}", self.name))?;
        Ok(snapshot)
    }
}

/// Send one edit to every target. Nothing is written until all of them allow
/// editing, and a computer that already confirmed the edit is only read again.
pub async fn deliver(targets: Vec<(Uuid, Connection)>, mut pending: PendingEdit) -> Delivery {
    let access = join_all(targets.iter().map(|(_, host)| host.request(None))).await;
    let mut failures = Vec::new();
    for ((_, host), grant) in targets.iter().zip(&access) {
        match grant {
            Ok(snapshot) if !snapshot.editable => {
                failures.push(format!("{} allows viewing shortcuts only.", host.name));
            }
            Err(error) => failures.push(error.clone()),
            Ok(_) => {}
        }
    }
    let ids = |replies: Vec<_>| targets.iter().map(|(id, _)| *id).zip(replies).collect();
    if !failures.is_empty() {
        return Delivery {
            replies: ids(access),
            pending,
            error: Some(failures.join(" ")),
        };
    }
    let edit = &pending.edit;
    let writes = targets.iter().zip(access).map(|((id, host), snapshot)| {
        let done = pending.acknowledged.contains(id);
        async move {
            if done {
                snapshot
            } else {
                host.request(Some(edit)).await
            }
        }
    });
    let replies = join_all(writes).await;
    for ((id, _), reply) in targets.iter().zip(&replies) {
        match reply {
            Ok(_) => {
                pending.acknowledged.insert(*id);
            }
            Err(error) => failures.push(error.clone()),
        }
    }
    let error = (!failures.is_empty()).then(|| {
        format!(
            "{} of {} linked environments saved this edit. {}",
            targets.len() - failures.len(),
            targets.len(),
            failures.join(" ")
        )
    });
    Delivery {
        replies: ids(replies),
        pending,
        error,
    }
}

#[cfg(all(test, unix))]
mod tests;
