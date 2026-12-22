use bruhs_models::whiteboard::{Asset, AssetPayload, BoardDocument, BoardSummary, PortableBoard};
use bruhs_peel::chat::{
    desktop_with_files, BoardSave, BoardStorage, DesktopServices, FileStore, OpenedBoard,
};
use std::sync::{Arc, Mutex};
#[derive(Clone)]
pub(crate) struct Store {
    project: String,
    pub(crate) saved: Arc<Mutex<Option<Arc<BoardDocument>>>>,
}

impl BoardStorage for Store {
    fn list(&self, project: &str) -> Result<Vec<BoardSummary>, String> {
        assert_eq!(project, self.project);
        Ok(self
            .saved
            .lock()
            .expect("board fixture lock")
            .iter()
            .map(|doc| doc.summary())
            .collect())
    }

    fn open(&self, _: &str, _: &str) -> Result<OpenedBoard, String> {
        Err("This probe creates one fresh board.".into())
    }

    fn create(&self, project: &str, data: PortableBoard) -> Result<OpenedBoard, String> {
        assert_eq!(project, self.project);
        assert_eq!(data.board.project_path, project);
        data.validate().expect("valid fixture board");
        assert!(data.board.shapes.is_empty());
        assert!(!data.board.agent_read);
        assert!(self
            .saved
            .lock()
            .expect("board fixture lock")
            .replace(Arc::new(data.board.clone()))
            .is_none());
        Ok(OpenedBoard {
            data: Arc::new(data),
            writer: Some(Arc::new(self.clone())),
        })
    }
}

impl BoardSave for Store {
    fn put_asset(&self, _: &Asset, _: &AssetPayload) -> Result<(), String> {
        Err("No attachments in this fixture.".into())
    }

    fn save(&self, doc: Arc<BoardDocument>) -> Result<(), String> {
        doc.validate().expect("valid fixture board");
        assert_eq!(doc.project_path, self.project);
        let previous = self
            .saved
            .lock()
            .expect("board fixture lock")
            .replace(doc.clone())
            .expect("created board");
        assert_eq!(previous.id, doc.id);
        assert_eq!(previous.revision + 1, doc.revision);
        Ok(())
    }
}

pub(crate) fn store(root: &std::path::Path) -> std::io::Result<Store> {
    Ok(Store {
        project: root.canonicalize()?.to_string_lossy().into_owned(),
        saved: Arc::default(),
    })
}

pub(crate) fn fixture(root: &std::path::Path) -> std::io::Result<(Store, impl peel::App)> {
    let store = store(root)?;
    let files = FileStore::new(|_, _| unreachable!(), |_| false);
    let model = desktop_with_files(
        None,
        Some(root),
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        DesktopServices::from(files).with_boards(store.clone()),
        |_| unreachable!(),
    )?;
    Ok((store, model))
}
