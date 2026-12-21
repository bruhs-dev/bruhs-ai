use super::*;
use bruhs_models::whiteboard::AssetPayload;
use bruhs_os::temp::tempdir;
use std::fs;

const PROJECT: &str = "/synthetic/project";
const OTHER: &str = "/synthetic/elsewhere";

fn board() -> PortableBoard {
    PortableBoard {
        board: BoardDocument::empty(
            Uuid::new_v4().to_string(),
            PROJECT.into(),
            "Notes".into(),
            1,
        ),
        payloads: Default::default(),
    }
}

fn with_image(mut data: PortableBoard) -> PortableBoard {
    let pixel =
        b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff,\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0;";
    let (asset, payload) = AssetPayload::from_bytes(pixel).unwrap();
    data.payloads.insert(asset.sha256.clone(), payload);
    data.board.assets.insert(asset.id.clone(), asset);
    data
}

fn edit(board: &BoardDocument, title: &str) -> BoardDocument {
    let mut next = board.clone();
    next.revision += 1;
    next.updated_at_ms += 1;
    next.title = title.into();
    next
}

#[test]
fn core_lease_allows_only_project_scoped_read_only_open_then_peel_writes_back() {
    let temp = tempdir().unwrap();
    let storage = Storage(temp.path().join("whiteboards"));
    let core = BoardStore::open(storage.0.clone()).unwrap();
    let original = board();
    let id = &original.board.id;
    let lease = core.lease(id).unwrap();
    lease.save(&original.board, None).unwrap();
    assert_eq!(storage.list(PROJECT).unwrap(), [original.board.summary()]);
    assert!(storage.list(OTHER).unwrap().is_empty());
    assert!(storage.open(OTHER, id).is_err());
    let readonly = storage.open(PROJECT, id).unwrap();
    assert!(readonly.writer.is_none());
    assert_eq!(*readonly.data, original);
    drop(lease);
    let editable = storage.open(PROJECT, id).unwrap();
    let writer = editable.writer.clone().unwrap();
    drop(editable);
    assert!(matches!(core.lease(id), Err(StoreError::Busy)));
    let edited = edit(&original.board, "Edited in Peel");
    writer.save(Arc::new(edited.clone())).unwrap();
    assert_eq!(core.load(id).unwrap(), edited);
    assert_eq!(*readonly.data, original);
    drop(writer);
    assert!(core.lease(id).is_ok());
}

#[test]
fn peel_create_preserves_payloads_and_subsequent_core_changes_are_visible() {
    let temp = tempdir().unwrap();
    let storage = Storage(temp.path().join("whiteboards"));
    let original = with_image(board());
    let id = &original.board.id;
    let first = storage.create(PROJECT, original.clone()).unwrap();
    let core = BoardStore::open(storage.0.clone()).unwrap();
    let (stored, version) = core.snapshot(id).unwrap();
    assert_eq!(stored, original.board);
    assert_eq!(core.portable(stored).unwrap(), original);
    assert!(storage.open(PROJECT, id).unwrap().writer.is_none());
    assert!(storage.create(PROJECT, original.clone()).is_err());
    drop(first);
    let next = edit(&original.board, "Edited in shared store");
    core.lease(id).unwrap().save(&next, Some(version)).unwrap();
    let reopened = storage.open(PROJECT, id).unwrap();
    assert!(reopened.writer.is_some());
    assert_eq!(reopened.data.board, next);
    assert_eq!(reopened.data.payloads, original.payloads);
}

#[test]
fn rejected_revisions_identity_changes_and_external_edits_cannot_overwrite_saved_bytes() {
    let temp = tempdir().unwrap();
    let storage = Storage(temp.path().join("whiteboards"));
    let original = board();
    let id = &original.board.id;
    let writer = storage
        .create(PROJECT, original.clone())
        .unwrap()
        .writer
        .unwrap();
    let core = BoardStore::open(storage.0.clone()).unwrap();
    let first = edit(&original.board, "First");
    let mut wrong = first.clone();
    wrong.project_path = OTHER.into();
    assert!(writer.save(Arc::new(wrong)).is_err());
    let mut wrong = first.clone();
    wrong.id = Uuid::new_v4().to_string();
    assert!(writer.save(Arc::new(wrong)).is_err());
    assert!(writer.save(Arc::new(edit(&original.board, " "))).is_err());
    assert_eq!(core.load(id).unwrap(), original.board);
    writer.save(Arc::new(first.clone())).unwrap();
    let latest = edit(&first, "Latest");
    writer.save(Arc::new(latest.clone())).unwrap();
    assert!(writer.save(Arc::new(first)).is_err());
    assert!(writer.save(Arc::new(latest.clone())).is_err());
    assert_eq!(core.load(id).unwrap(), latest);
    let path = storage.0.join(format!("{id}.json"));
    let mut external = latest.clone();
    external.title = "Changed outside editor".into();
    let bytes = serde_json::to_vec(&external).unwrap();
    fs::write(&path, &bytes).unwrap();
    assert!(writer.save(Arc::new(edit(&latest, "Unseen edit"))).is_err());
    assert_eq!(fs::read(&path).unwrap(), bytes);
    drop(writer);
    assert_eq!(storage.open(PROJECT, id).unwrap().data.board, external);
}

#[test]
fn invalid_create_or_collision_does_not_publish_a_board_or_attach_unrelated_assets() {
    let temp = tempdir().unwrap();
    let storage = Storage(temp.path().join("whiteboards"));
    let original = board();
    let id = &original.board.id;
    let mut wrong = original.clone();
    wrong.board.id = "../escape".into();
    assert!(storage.create(PROJECT, wrong).is_err());
    assert!(storage.open(PROJECT, "../escape").is_err());
    assert!(storage.create(OTHER, original.clone()).is_err());
    assert!(storage.list("").is_err());
    let with_asset = with_image(original.clone());
    let mut invalid = with_asset.clone();
    invalid
        .payloads
        .values_mut()
        .next()
        .unwrap()
        .data_base64
        .clear();
    assert!(storage.create(PROJECT, invalid).is_err());
    let mut missing = with_asset.clone();
    missing.payloads.clear();
    assert!(storage.create(PROJECT, missing).is_err());
    let mut extra = with_asset.clone();
    extra.board.assets.clear();
    assert!(storage.create(PROJECT, extra).is_err());
    assert!(storage.list(PROJECT).unwrap().is_empty());
    drop(storage.create(PROJECT, original.clone()).unwrap());
    assert!(storage.create(PROJECT, with_asset).is_err());
    assert!(storage.create(PROJECT, original.clone()).is_err());
    assert_eq!(*storage.open(PROJECT, id).unwrap().data, original);
    assert_eq!(fs::read_dir(storage.0.join("assets")).unwrap().count(), 0);
}

#[test]
fn failed_opens_release_the_lease_and_missing_assets_cannot_be_saved() {
    let temp = tempdir().unwrap();
    let storage = Storage(temp.path().join("whiteboards"));
    let original = with_image(board());
    let id = &original.board.id;
    let writer = storage
        .create(PROJECT, original.clone())
        .unwrap()
        .writer
        .unwrap();
    let core = BoardStore::open(storage.0.clone()).unwrap();
    let hash = original.payloads.keys().next().unwrap();
    fs::remove_file(storage.0.join("assets").join(hash)).unwrap();
    assert!(writer
        .save(Arc::new(edit(&original.board, "Missing image")))
        .is_err());
    assert_eq!(core.load(id).unwrap(), original.board);
    drop(writer);
    assert!(storage.open(PROJECT, id).is_err());
    assert!(core.lease(id).is_ok());
    let mut changed = original.board.clone();
    changed.id = Uuid::new_v4().to_string();
    let path = storage.0.join(format!("{id}.json"));
    fs::write(path, serde_json::to_vec(&changed).unwrap()).unwrap();
    assert!(storage.open(PROJECT, id).is_err());
    assert!(core.lease(id).is_ok());
}

#[cfg(target_os = "macos")]
#[test]
fn board_agent_document_requires_current_sharing_and_never_acquires_a_writer() {
    let root = tempdir().unwrap();
    let storage = Storage(root.path().join("whiteboards"));
    let data = board();
    let id = &data.board.id;
    let core = BoardStore::open(storage.0.clone()).unwrap();
    let lease = core.lease(id).unwrap();
    let version = lease.save(&data.board, None).unwrap();
    assert!(storage.agent_board(PROJECT, id).is_err());
    let mut shared = edit(&data.board, "Visible");
    shared.agent_read = true;
    let version = lease.save(&shared, Some(version)).unwrap();
    assert!(storage.agent_board(OTHER, id).is_err());
    assert!(storage.agent_board(PROJECT, "../private").is_err());
    assert_eq!(storage.agent_board(PROJECT, id).unwrap(), shared);
    assert_eq!(core.load(id).unwrap(), shared);
    let mut revoked = edit(&shared, "Private");
    revoked.agent_read = false;
    lease.save(&revoked, Some(version)).unwrap();
    assert!(storage.agent_board(PROJECT, id).is_err());
    drop(lease);
    assert!(core.lease(id).is_ok());
}
