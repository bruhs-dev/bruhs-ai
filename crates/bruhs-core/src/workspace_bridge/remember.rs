//! Only a random grant ID survives a clean exit. Each process publishes a
//! fresh socket and token under that ID while holding the profile lock.
use super::*;
use std::{
    fs,
    io::Write,
    os::unix::fs::{DirBuilderExt, PermissionsExt},
};

pub(super) struct Publication {
    _lock: fs::File,
    marker: PathBuf,
    path: PathBuf,
}
impl Drop for Publication {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn publish(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut tmp =
        bruhs_os::temp::NamedTempFile::new_in(path.parent().ok_or_else(wire::invalid_connection)?)?;
    wire::restrict_permissions(tmp.path())?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

impl BridgeSession {
    pub fn remembered_directory() -> Option<PathBuf> {
        crate::owner_token::default_dir().map(|dir| dir.join("mcp-desktop"))
    }

    pub fn remembered(dir: &Path) -> bool {
        dir.join("enabled").exists()
    }

    pub fn start_remembered(
        dir: &Path,
        restore: bool,
    ) -> io::Result<(Self, mpsc::Receiver<PendingRequest>)> {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
        let meta = fs::symlink_metadata(dir)?;
        if !meta.is_dir() || meta.permissions().mode() & 0o077 != 0 {
            return Err(wire::invalid_connection());
        }
        let lock = crate::backup::take_instance_lock(&dir.join("lock"))?
            .ok_or_else(|| io::Error::from(io::ErrorKind::AddrInUse))?;
        let marker = dir.join("enabled");
        let grant = if restore {
            serde_json::from_slice::<bruhs_models::Uuid>(&wire::read_private_file(&marker)?)
                .map_err(|_| wire::invalid_connection())?
        } else {
            bruhs_models::Uuid::new_v4()
        };
        let (mut session, receiver) = Self::start()?;
        let path = dir.join(format!("grant-{grant}.json"));
        publish(&path, &wire::read_private_file(&session.connection_path)?)?;
        session.publication = Some(Publication {
            _lock: lock,
            marker: marker.clone(),
            path: path.clone(),
        });
        if !restore {
            publish(&marker, &serde_json::to_vec(&grant)?)?;
        }
        session.connection_path = path;
        Ok((session, receiver))
    }

    pub fn is_remembered(&self) -> bool {
        self.publication.is_some()
    }

    /// Retry revocation after a failed restore without interfering with another process.
    pub fn forget_remembered(dir: &Path) -> io::Result<()> {
        let meta = fs::symlink_metadata(dir)?;
        if !meta.is_dir() || meta.permissions().mode() & 0o077 != 0 {
            return Err(wire::invalid_connection());
        }
        let _lock = crate::backup::take_instance_lock(&dir.join("lock"))?
            .ok_or_else(|| io::Error::from(io::ErrorKind::AddrInUse))?;
        match fs::remove_file(dir.join("enabled")) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    pub fn forget(&self) -> io::Result<()> {
        if let Some(publication) = &self.publication {
            match fs::remove_file(&publication.marker) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn restarts_rotate_credentials_and_disable_retires_the_config() {
        let root = bruhs_os::temp::tempdir().unwrap();
        let dir = root.path().join("profile");
        assert!(BridgeSession::start_remembered(&dir, true).is_err());
        let (session, _rx) = BridgeSession::start_remembered(&dir, false).unwrap();
        assert!(BridgeSession::start_remembered(&dir, true).is_err());
        let path = session.connection_path().to_owned();
        let client = BridgeClient::from_file(&path).unwrap();
        drop(session);
        assert!(!path.exists());
        let (session, mut rx) = BridgeSession::start_remembered(&dir, true).unwrap();
        assert_eq!(session.connection_path(), path);
        assert_ne!(
            BridgeClient::from_file(&path).unwrap().connection.token,
            client.connection.token
        );
        let call = client.call(BridgeRequest::ReadMeetingNotes {
            query: String::new(),
            offset: 0,
        });
        let (result, ()) = tokio::join!(call, async {
            rx.recv()
                .await
                .unwrap()
                .respond
                .send(BridgeResponse::Ok(serde_json::json!({})))
                .unwrap();
        });
        assert!(matches!(result, Ok(BridgeResponse::Ok(_))));
        session.forget().unwrap();
        drop(session);
        assert!(!BridgeSession::remembered(&dir));
        let (new, _) = BridgeSession::start_remembered(&dir, false).unwrap();
        assert_ne!(new.connection_path(), path);
        assert!(BridgeClient::from_file(&path).is_err());
    }
}
