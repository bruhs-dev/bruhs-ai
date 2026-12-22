use bruhs_core::import::{self, ImportHost, ImportRoots};
use bruhs_models::{
    imports::ImportJobState,
    logic::portable::{ImportCandidate, ImportSource, ImportedThread},
};
use bruhs_peel::chat::thread_import::{Batch, Host};
use std::{path::PathBuf, sync::Arc};

pub(super) struct Reader(ImportRoots);

impl Reader {
    pub(super) fn local() -> Self {
        Self(ImportRoots::from_env())
    }
}

impl Host for Reader {
    fn list(&self, source: ImportSource, query: &str) -> Result<Vec<ImportCandidate>, String> {
        import::list(&self.0, source, Some(query), Some(100)).map_err(|e| e.to_string())
    }

    fn load(&self, candidate: &ImportCandidate) -> Result<ImportedThread, String> {
        import::load(&self.0, candidate.source, &candidate.id).map_err(|e| e.to_string())
    }

    fn read(&self, paths: Vec<PathBuf>) -> Result<Arc<dyn Batch>, String> {
        let temp = bruhs_os::temp::tempdir().map_err(|e| e.to_string())?;
        let host = ImportHost::new(temp.path().join("imports"));
        let job = host.read_paths(paths).map_err(|e| e.to_string())?;
        Ok(Arc::new(Export {
            host,
            id: job.id,
            _temp: temp,
        }))
    }
}

struct Export {
    host: ImportHost,
    id: String,
    _temp: bruhs_os::temp::TempDir,
}

impl Batch for Export {
    fn poll(&self) -> Result<ImportJobState, String> {
        self.host
            .job(&self.id)
            .map(|job| job.state)
            .ok_or_else(|| bruhs_models::imports::IMPORT_GONE.into())
    }

    fn load(&self, candidate: &ImportCandidate) -> Result<ImportedThread, String> {
        self.host
            .thread(&self.id, candidate.source, &candidate.id)
            .map_err(|e| e.to_string())
    }
}

impl Drop for Export {
    fn drop(&mut self) {
        let _ = self.host.discard(&self.id);
    }
}

#[cfg(test)]
#[path = "thread_import/tests.rs"]
mod tests;
