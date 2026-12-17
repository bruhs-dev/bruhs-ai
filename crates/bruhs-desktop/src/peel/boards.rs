use bruhs_core::whiteboard::{BoardLease, BoardStore, BoardVersion, StoreError};
use bruhs_models::{
    whiteboard::{BoardDocument, BoardError, BoardSummary, PortableBoard},
    Uuid,
};
use bruhs_peel::chat::{BoardSave, BoardStorage, OpenedBoard};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

#[cfg(test)]
#[path = "boards/exchange.rs"]
mod exchange;
#[path = "boards/png.rs"]
mod png;
#[path = "boards/sources.rs"]
mod sources;
#[cfg(test)]
#[path = "boards/tests.rs"]
mod tests;

pub(super) struct Storage(pub(super) PathBuf);

struct Writer {
    store: BoardStore,
    lease: BoardLease,
    version: Mutex<BoardVersion>,
}

impl BoardSave for Writer {
    fn put_asset(
        &self,
        asset: &bruhs_models::whiteboard::Asset,
        payload: &bruhs_models::whiteboard::AssetPayload,
    ) -> Result<(), String> {
        self.store
            .put_asset(asset, payload)
            .map_err(|e| e.to_string())
    }
    fn save(&self, document: Arc<BoardDocument>) -> Result<(), String> {
        let mut version = self
            .version
            .lock()
            .map_err(|_| StoreError::Poisoned.to_string())?;
        *version = self
            .lease
            .save(&document, Some(*version))
            .map_err(|error| error.to_string())?;
        drop(version);
        Ok(())
    }
}

fn opened(
    store: BoardStore,
    data: PortableBoard,
    lease: Option<BoardLease>,
    version: BoardVersion,
) -> OpenedBoard {
    OpenedBoard {
        data: Arc::new(data),
        writer: lease.map(|lease| {
            Arc::new(Writer {
                store,
                lease,
                version: Mutex::new(version),
            }) as Arc<dyn BoardSave>
        }),
    }
}

fn identity(id: &str) -> Result<(), String> {
    if !Uuid::parse_str(id).is_ok_and(|uuid| !uuid.is_nil() && uuid.to_string() == id) {
        return Err("This board identity is invalid.".into());
    }
    Ok(())
}

fn check_project(project: &str, board: &BoardDocument) -> Result<(), String> {
    if board.project_path != project {
        return Err("This board belongs to another working folder.".into());
    }
    Ok(())
}

impl Storage {
    fn store(&self, project: &str) -> Result<BoardStore, String> {
        if project.trim().is_empty() || project.contains('\0') {
            return Err("Open a project folder before using boards.".into());
        }
        BoardStore::open(self.0.clone()).map_err(|error| error.to_string())
    }
}

impl BoardStorage for Storage {
    fn png(&self, data: &PortableBoard) -> Result<Vec<u8>, String> {
        png::encode(data)
    }
    fn check_sources(
        &self,
        project: &str,
        sources: Vec<bruhs_models::whiteboard::Source>,
    ) -> Result<Vec<bruhs_models::whiteboard::Source>, String> {
        sources::check(project, sources)
    }
    fn list(&self, project: &str) -> Result<Vec<BoardSummary>, String> {
        self.store(project)?
            .list(project)
            .map_err(|error| error.to_string())
    }

    fn open(&self, project: &str, id: &str) -> Result<OpenedBoard, String> {
        identity(id)?;
        let store = self.store(project)?;
        let lease = match store.lease(id) {
            Ok(lease) => Some(lease),
            Err(StoreError::Busy) => None,
            Err(error) => return Err(error.to_string()),
        };
        let (board, version) = store.snapshot(id).map_err(|error| error.to_string())?;
        check_project(project, &board)?;
        let data = store.portable(board).map_err(|error| error.to_string())?;
        Ok(opened(store, data, lease, version))
    }

    fn create(&self, project: &str, board: PortableBoard) -> Result<OpenedBoard, String> {
        identity(&board.board.id)?;
        check_project(project, &board.board)?;
        board.validate().map_err(|error| error.to_string())?;
        let store = self.store(project)?;
        let lease = store
            .lease(&board.board.id)
            .map_err(|error| error.to_string())?;
        if !board.payloads.is_empty() {
            match store.snapshot(&board.board.id) {
                Err(StoreError::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.to_string()),
                Ok(_) => return Err(BoardError::Conflict.to_string()),
            }
        }
        for asset in board.board.assets.values() {
            store
                .put_asset(asset, &board.payloads[&asset.sha256])
                .map_err(|error| error.to_string())?;
        }
        let version = lease
            .save(&board.board, None)
            .map_err(|error| error.to_string())?;
        Ok(opened(store, board, Some(lease), version))
    }
}
