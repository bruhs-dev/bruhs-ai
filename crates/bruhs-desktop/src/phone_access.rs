//! Provisioned relay credentials shared by the two desktop clients.
use bruhs_core::mobile::{MobileError, MobileResult};
use std::{fs::OpenOptions, io::Read, path::Path};

pub const RELAY_UNAVAILABLE: &str =
    "Remote needs a private Bruhs relay token on this computer. Use Same network for local access.";

fn unavailable() -> MobileError {
    MobileError::Invalid(RELAY_UNAVAILABLE.into())
}

pub fn load_bruhs_relay_token() -> MobileResult<String> {
    let path = bruhs_os::BaseDirs::new()
        .ok_or_else(unavailable)?
        .data_dir()
        .join("Bruhs Connect/relay.bruhs.ai.token");
    read_token(&path).map_err(|_| unavailable())
}

fn read_token(path: &Path) -> std::io::Result<String> {
    let denied = || std::io::Error::from(std::io::ErrorKind::PermissionDenied);
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    if !path.symlink_metadata()?.is_file() {
        return Err(denied());
    }
    let file = options.open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.len() > 514 {
        return Err(denied());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err(denied());
        }
    }
    let mut token = String::new();
    file.take(515).read_to_string(&mut token)?;
    if token.len() > 514 || token.trim_end().is_empty() {
        return Err(denied());
    }
    token.truncate(token.trim_end().len());
    Ok(token)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peel_phone_relay_reads_only_bounded_private_files() {
        let temp = bruhs_os::temp::tempdir().unwrap();
        let path = temp.path().join("synthetic-token");
        assert!(read_token(temp.path()).is_err());
        assert!(read_token(&path).is_err());
        let valid = "A".repeat(512);
        std::fs::write(&path, format!("{valid}\r\n")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::{symlink, PermissionsExt};
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert!(read_token(&path).is_err());
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
            let redirect = temp.path().join("redirect");
            symlink(&path, &redirect).unwrap();
            assert!(read_token(&redirect).is_err());
        }
        assert_eq!(read_token(&path).unwrap(), valid);
        for invalid in [vec![b'A'; 515], vec![0xff], vec![b' '; 32], Vec::new()] {
            std::fs::write(&path, invalid).unwrap();
            assert!(read_token(&path).is_err());
        }
    }
}
