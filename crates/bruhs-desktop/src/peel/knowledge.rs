use crate::knowledge_storage::{
    checked_attachment_path, mime_guess_from_name, new_attachment_id, remove_attachments,
    store_attachment, AttachmentError,
};
use bruhs_models::AttachmentMeta;
use bruhs_peel::KnowledgeStorage;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub(super) struct Storage(pub(super) PathBuf);

impl Storage {
    fn opener(&self, id: &str) -> Result<Command, &'static str> {
        let path = checked_attachment_path(&self.0, id).ok_or("This attachment is unavailable.")?;
        #[cfg(target_os = "macos")]
        let mut command = Command::new("/usr/bin/open");
        #[cfg(windows)]
        let mut command = {
            let mut command = Command::new("rundll32.exe");
            command.arg("url.dll,FileProtocolHandler");
            command
        };
        #[cfg(not(any(target_os = "macos", windows)))]
        let mut command = Command::new("xdg-open");
        command
            .arg(path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        Ok(command)
    }
}

impl KnowledgeStorage for Storage {
    fn store(&self, path: &Path) -> Result<AttachmentMeta, &'static str> {
        let file_name = path
            .file_name()
            .ok_or("Choose a file to attach.")?
            .to_string_lossy()
            .into_owned();
        let id = new_attachment_id(path);
        let size_bytes = store_attachment(path, &self.0, &id).map_err(|error| match error {
            AttachmentError::Read(_) => "Choose a readable local file.",
            AttachmentError::TooLarge => "Attachments must be 10 MB or smaller.",
            AttachmentError::NoStorage | AttachmentError::Write(_) => {
                "Could not save this attachment."
            }
        })?;
        Ok(AttachmentMeta {
            id,
            mime_type: mime_guess_from_name(&file_name).into(),
            file_name,
            size_bytes,
        })
    }

    fn open(&self, id: &str) -> Result<(), &'static str> {
        self.opener(id)?
            .status()
            .is_ok_and(|status| status.success())
            .then_some(())
            .ok_or("Could not open this attachment.")
    }

    fn remove(&self, ids: &[String]) {
        remove_attachments(&self.0, ids);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn payload_metadata_and_platform_opener_use_only_the_saved_copy() {
        let temp = bruhs_os::temp::tempdir().unwrap();
        let storage = Storage(temp.path().join("Attachments & documents"));
        let source = temp.path().join("New report & notes.PDF");
        fs::write(&source, b"%PDF-1.7").unwrap();
        let saved = storage.store(&source).unwrap();
        assert_eq!(saved.file_name, "New report & notes.PDF");
        assert_eq!(saved.mime_type, "application/pdf");
        assert_eq!(saved.size_bytes, 8);
        assert!(saved.id.ends_with(".PDF"));
        fs::write(&source, b"changed").unwrap();
        let command = storage.opener(&saved.id).unwrap();
        let mut args = command.get_args();
        #[cfg(windows)]
        {
            assert_eq!(command.get_program(), "rundll32.exe");
            assert_eq!(args.next().unwrap(), "url.dll,FileProtocolHandler");
        }
        #[cfg(target_os = "macos")]
        assert_eq!(command.get_program(), "/usr/bin/open");
        #[cfg(target_os = "linux")]
        assert_eq!(command.get_program(), "xdg-open");
        let path = Path::new(args.next().unwrap());
        assert!(args.next().is_none());
        assert!(path.is_absolute());
        assert_eq!(path.file_name().unwrap(), saved.id.as_str());
        assert_eq!(fs::read(path).unwrap(), b"%PDF-1.7");
        storage.remove(std::slice::from_ref(&saved.id));
        assert!(storage.opener(&saved.id).is_err());
        assert_eq!(fs::read(source).unwrap(), b"changed");
    }

    #[test]
    fn opener_rejects_bad_ids_directories_and_oversized_payloads() {
        let temp = bruhs_os::temp::tempdir().unwrap();
        let storage = Storage(temp.path().join("attachments"));
        assert!(storage.store(temp.path()).is_err());
        assert!(storage.opener("../other").is_err());
        let id = new_attachment_id(Path::new("file.md"));
        let path = storage.0.join(&id);
        fs::create_dir_all(&path).unwrap();
        assert!(storage.opener(&id).is_err());
        fs::remove_dir(&path).unwrap();
        fs::File::create(path)
            .unwrap()
            .set_len(crate::knowledge_storage::MAX_ATTACHMENT_BYTES + 1)
            .unwrap();
        assert!(storage.opener(&id).is_err());
    }
}
