use super::*;
use bruhs_core::mail::device::{DeviceDraftFile, DeviceFileBytes};
use sha2::{Digest, Sha256};
use std::{io::Read, path::PathBuf};

const LIMIT: &str = "Keep this draft within 20 files and 16 MiB combined.";
const READ: &str = "Couldn’t read the selected file. Choose a regular file and try again.";

fn read_files(
    paths: Vec<PathBuf>,
    count: usize,
    mut total: usize,
) -> Result<Vec<(DeviceDraftFile, DeviceFileBytes)>, String> {
    if paths.is_empty() || count.saturating_add(paths.len()) > MAIL_DRAFT_MAX_ATTACHMENTS {
        return Err(LIMIT.into());
    }
    let mut out = Vec::new();
    for path in paths {
        if !std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()) {
            return Err(READ.into());
        }
        let file = std::fs::File::open(&path).map_err(|_| READ)?;
        let metadata = file.metadata().map_err(|_| READ)?;
        if !metadata.is_file() {
            return Err(READ.into());
        }
        let remaining = MAIL_DRAFT_ATTACHMENT_MAX_BYTES.saturating_sub(total);
        if metadata.len() > remaining as u64 {
            return Err(LIMIT.into());
        }
        let mut bytes = Vec::new();
        file.take((remaining + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(|_| READ)?;
        if bytes.len() > remaining {
            return Err(LIMIT.into());
        }
        total += bytes.len();
        let file_name =
            attachment_file_name(&path.file_name().unwrap_or_default().to_string_lossy());
        let id = bruhs_models::Uuid::new_v4().to_string();
        out.push((
            DeviceDraftFile {
                id: id.clone(),
                file_name,
                size_bytes: bytes.len() as u64,
                server: None,
            },
            DeviceFileBytes { id, bytes },
        ));
    }
    Ok(out)
}

fn link(value: &mut DeviceDraft) {
    value.content.attachments = value
        .files
        .iter()
        .filter_map(|f| f.server.as_ref().map(|s| s.id.clone()))
        .collect();
}

impl Worker<'_> {
    pub(super) async fn store_files(
        &mut self,
        mut value: DeviceDraft,
        local: Option<i64>,
        change: mail::FileChange,
    ) -> Result<DeviceDraftRecord, String> {
        let mut added = vec![];
        match change {
            mail::FileChange::Add(paths) => {
                let count = value.files.len();
                let total = usize::try_from(value.files.iter().map(|f| f.size_bytes).sum::<u64>())
                    .map_err(|_| LIMIT)?;
                let files = tokio::task::spawn_blocking(move || read_files(paths, count, total))
                    .await
                    .map_err(|_| READ)??;
                for (file, bytes) in files {
                    value.files.push(file);
                    added.push(bytes);
                }
            }
            mail::FileChange::Remove(id) => {
                let index = value.files.iter().position(|f| f.id == id).ok_or(CHANGED)?;
                if let Some(server) = value.files.remove(index).server {
                    value.pending_remove.push(server.id);
                }
                link(&mut value);
            }
        }
        value.updated_at_ms = bruhs_models::EpochMs::now().as_millis();
        let record = self
            .store
            .save(value, local, added)
            .await
            .map_err(|e| e.to_string())?;
        self.show(&record);
        Ok(record)
    }

    pub(super) async fn upload(
        &mut self,
        mut record: DeviceDraftRecord,
    ) -> Result<DeviceDraftRecord, String> {
        while let Some(index) = record.value.files.iter().position(|f| f.server.is_none()) {
            let v = &mut record.value;
            let file = &mut v.files[index];
            let bytes = self
                .store
                .file(self.scope.clone(), v.client_id.clone(), file.id.clone())
                .await
                .map_err(|e| e.to_string())?;
            let digest = format!("{:x}", Sha256::digest(&bytes));
            let remote = self
                .client
                .mail_draft_upload(
                    &self.scope.host_id,
                    &self.scope.mailbox_id,
                    &v.client_id,
                    &file.id,
                    &file.file_name,
                    bytes,
                )
                .await
                .map_err(failure)?;
            if remote.id.is_empty()
                || remote.file_name != file.file_name
                || remote.size_bytes != file.size_bytes
                || remote.sha256 != digest
            {
                return Err("The uploaded attachment did not match the selected file.".into());
            }
            file.server = Some(remote);
            link(v);
            record = self.persist(record.value, Some(record.revision)).await?;
        }
        Ok(record)
    }

    pub(super) async fn cleanup(&mut self, mut record: DeviceDraftRecord) -> Result<(), String> {
        while let Some(id) = record.value.pending_remove.last() {
            if record.value.content.attachments.contains(id) {
                return Err(CHANGED.into());
            }
            self.client
                .mail_draft_remove_upload(
                    &self.scope.host_id,
                    &self.scope.mailbox_id,
                    &record.value.client_id,
                    id,
                )
                .await
                .map_err(failure)?;
            record.value.pending_remove.pop();
            record = self.persist(record.value, Some(record.revision)).await?;
        }
        Ok(())
    }
}
