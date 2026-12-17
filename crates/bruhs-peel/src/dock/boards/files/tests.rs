use super::*;

const PIXEL: &[u8] =
    b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff,\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0;";

fn document() -> board::BoardDocument {
    board::BoardDocument::empty(
        bruhs_models::Uuid::new_v4().to_string(),
        "/old".into(),
        "Synthetic".into(),
        1,
    )
}

fn portable() -> PortableBoard {
    let mut board = document();
    let (mut asset, payload) = board::AssetPayload::from_bytes(PIXEL).unwrap();
    asset.id = "picture".into();
    board.assets.insert(asset.id.clone(), asset);
    PortableBoard {
        board,
        payloads: BTreeMap::from([(payload.sha256.clone(), payload)]),
    }
}

#[test]
fn import_copies_into_the_selected_project_without_agent_access() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("example.json");
    let mut data = portable();
    data.board.revision = 42;
    data.board.agent_read = true;
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let copy = import(&path, "/new".into(), 20).unwrap().portable;
    assert_ne!(data.board.id, copy.board.id);
    assert_eq!(copy.board.project_path, "/new");
    assert_eq!(copy.board.created_at_ms, 20);
    assert_eq!(copy.board.revision, 0);
    assert!(!copy.board.agent_read);
    assert_eq!(&*images(&copy).unwrap()["picture"], PIXEL);
    assert_eq!(
        serde_json::from_slice::<PortableBoard>(&fs::read(&path).unwrap()).unwrap(),
        data
    );
    assert!(import(&path, " ".into(), 21).is_err());
}

#[test]
fn mermaid_and_legacy_files_are_editable_and_keep_loss_warnings() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let diagram = dir.path().join("network.mmd");
    fs::write(&diagram, "flowchart LR\n A[\"API\"] --> B[\"Store\"]").unwrap();
    let result = import(&diagram, "/repo".into(), 1).unwrap();
    assert_eq!(result.portable.board.shapes.len(), 3);
    let legacy = dir.path().join("legacy.excalidraw");
    fs::write(&legacy, r#"{"type":"excalidraw","version":2,"elements":[{"id":"r","type":"rectangle","width":30,"height":40}]}"#).unwrap();
    let result = import(&legacy, "/repo".into(), 2).unwrap();
    assert_eq!(result.portable.board.shapes["r"].rect.w, 30.0);
    assert!(!result.warnings.is_empty());
}

#[test]
fn reject_invalid_files_and_over_budget_content_before_use() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("image.gif");
    assert!(image(dir.path()).is_err());
    fs::write(&path, [0xff]).unwrap();
    assert!(image(&path).is_err());
    assert!(import(&path, "/repo".into(), 1).is_err());
    fs::write(&path, PIXEL).unwrap();
    let len = u64::try_from(PIXEL.len()).unwrap();
    assert_eq!(read(&path, len).unwrap(), PIXEL);
    assert!(read(&path, len - 1).is_err());
    assert!(budget([MAX_IMAGE_TOTAL_BYTES, 1].into_iter()).is_err());
    assert!(budget([u64::MAX, 1].into_iter()).is_err());
    #[cfg(unix)]
    {
        let alias = dir.path().join("link.gif");
        std::os::unix::fs::symlink(path, &alias).unwrap();
        assert!(image(&alias).is_err());
    }
}

#[test]
fn payload_presence_digest_dimensions_and_extras_are_checked() {
    let mut data = portable();
    let payload = data.payloads.pop_first().unwrap().1;
    assert!(images(&data).is_err());
    let hash = payload.sha256.clone();
    data.payloads.insert("extra".into(), payload.clone());
    data.payloads.insert(hash.clone(), payload);
    assert!(images(&data).is_err());
    data.payloads.remove("extra");
    data.board.assets.get_mut("picture").unwrap().width = 2;
    assert!(images(&data).is_err());
    data.board.assets.get_mut("picture").unwrap().width = 1;
    assert!(images(&data).is_ok());
    data.payloads
        .get_mut(&hash)
        .unwrap()
        .data_base64
        .replace_range(16..17, "B");
    assert!(images(&data).is_err());
}

#[test]
fn insertion_retains_the_selected_asset_across_undo_and_redo() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("pixel.gif");
    fs::write(&path, PIXEL).unwrap();
    let picture = image(&path).unwrap();
    let mut editor = board::BoardEditor::new(document()).unwrap();
    editor.camera = board::Camera {
        x: 12.0,
        y: -25.0,
        zoom: 2.0,
    };
    let mut images = BTreeMap::new();
    let mut payloads = BTreeMap::new();
    let size = (600., 400.);
    let hash = picture.asset.sha256.clone();
    place(
        &mut editor,
        &mut images,
        &mut payloads,
        size,
        picture.clone(),
        2,
    )
    .unwrap();
    assert_eq!(editor.selection.len(), 1);
    let shape = &editor.document().shapes[editor.selection.first().unwrap()];
    assert_eq!(shape.rect, board::Rect::new(162., 75., 1., 1.));
    assert!(editor.undo(3).unwrap());
    assert!(editor.document().assets.is_empty());
    assert!(editor.document().shapes.is_empty());
    assert_eq!(&*images[&hash], PIXEL);
    assert_eq!(payloads[&hash], picture.payload);
    assert!(editor.redo(4).unwrap());
    assert_eq!(editor.document().assets[&hash], picture.asset);
    place(&mut editor, &mut images, &mut payloads, size, picture, 5).unwrap();
    assert_eq!(editor.document().shapes.len(), 2);
    assert_eq!(images.len(), 1);
    assert_eq!(payloads.len(), 1);
    PortableBoard {
        board: editor.document().clone(),
        payloads,
    }
    .validate()
    .unwrap();
}

#[test]
fn failed_placement_leaves_both_caches_and_document_unchanged() {
    let (asset, payload) = board::AssetPayload::from_bytes(PIXEL).unwrap();
    let picture = Picture {
        asset,
        payload,
        bytes: Arc::from(PIXEL),
    };
    let before = document();
    let mut editor = board::BoardEditor::new(before.clone()).unwrap();
    let mut images = BTreeMap::new();
    let mut payloads = BTreeMap::new();
    assert!(place(
        &mut editor,
        &mut images,
        &mut payloads,
        (f64::NAN, 400.),
        picture,
        2
    )
    .is_err());
    assert_eq!(editor.document(), &before);
    assert!(images.is_empty());
    assert!(payloads.is_empty());
}
