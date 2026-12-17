use super::{board, PortableBoard, Seat};
use bruhs_models::logic::attachments::{MAX_IMAGE_BYTES, MAX_IMAGE_TOTAL_BYTES};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read as _,
    path::Path,
    sync::Arc,
};

#[derive(Clone)]
pub(super) struct Picture {
    pub(super) asset: board::Asset,
    pub(super) payload: board::AssetPayload,
    pub(super) bytes: Arc<[u8]>,
}

fn read(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let info = fs::symlink_metadata(path).map_err(|error| error.to_string())?;
    if !info.is_file() {
        return Err("Choose a regular local file.".into());
    }
    if info.len() > limit {
        return Err("The selected file is too large.".into());
    }
    let file = fs::File::open(path).map_err(|error| error.to_string())?;
    if !file
        .metadata()
        .map_err(|error| error.to_string())?
        .is_file()
    {
        return Err("Choose a regular local file.".into());
    }
    let mut bytes = Vec::new();
    file.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > limit {
        return Err("The selected file is too large.".into());
    }
    Ok(bytes)
}

pub(super) fn budget(mut sizes: impl Iterator<Item = u64>) -> Result<(), String> {
    if sizes
        .try_fold(0u64, u64::checked_add)
        .is_none_or(|n| n > MAX_IMAGE_TOTAL_BYTES)
    {
        return Err("The images exceed the board’s attachment limit.".into());
    }
    Ok(())
}

pub(super) fn import(path: &Path, project: String, now: i64) -> Result<board::BoardImport, String> {
    if project.trim().is_empty() || project.contains('\0') {
        return Err("Choose a project before importing a whiteboard.".into());
    }
    let bytes = read(path, board::MAX_PORTABLE_BYTES)?;
    let text = std::str::from_utf8(&bytes).map_err(|_| "Choose a UTF-8 board or Mermaid file.")?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let result = board::import_board_file(text, &name, project, now).map_err(|e| e.to_string())?;
    budget(
        result
            .portable
            .board
            .assets
            .values()
            .map(|asset| asset.bytes),
    )?;
    Ok(result)
}

pub(super) fn images(data: &PortableBoard) -> Result<BTreeMap<String, Arc<[u8]>>, String> {
    data.board.validate().map_err(|e| e.to_string())?;
    budget(data.board.assets.values().map(|asset| asset.bytes))?;
    let mut result = BTreeMap::new();
    let mut used = BTreeSet::new();
    for asset in data.board.assets.values() {
        let payload = data
            .payloads
            .get(&asset.sha256)
            .ok_or("Restore the missing image bytes.")?;
        let bytes = payload.decode(asset).map_err(|e| e.to_string())?;
        used.insert(&asset.sha256);
        result.insert(asset.id.clone(), Arc::from(bytes));
    }
    if data.payloads.len() != used.len() {
        return Err("The board contains unreferenced image payloads.".into());
    }
    Ok(result)
}

pub(super) fn image(path: &Path) -> Result<Picture, String> {
    let bytes = read(path, MAX_IMAGE_BYTES)?;
    let (asset, payload) = board::AssetPayload::from_bytes(&bytes).map_err(|e| e.to_string())?;
    Ok(Picture {
        asset,
        payload,
        bytes: bytes.into(),
    })
}

pub(super) fn insert(seat: &mut Seat, picture: Picture, now: i64) -> Result<(), String> {
    if seat.writer.is_none() {
        return Err("This board is read-only.".into());
    }
    place(
        &mut seat.input.editor,
        &mut seat.images,
        &mut seat.payloads,
        seat.size,
        picture,
        now,
    )?;
    seat.drawing = None;
    Ok(())
}

fn place(
    editor: &mut board::BoardEditor,
    images: &mut BTreeMap<String, Arc<[u8]>>,
    payloads: &mut BTreeMap<String, board::AssetPayload>,
    size: (f64, f64),
    picture: Picture,
    now: i64,
) -> Result<(), String> {
    let Picture {
        asset,
        payload,
        bytes,
    } = picture;
    if asset.sha256 != payload.sha256
        || asset.bytes != u64::try_from(bytes.len()).unwrap_or(u64::MAX)
        || editor
            .document()
            .assets
            .get(&asset.id)
            .is_some_and(|old| old != &asset)
        || images.get(&asset.id).is_some_and(|old| old != &bytes)
    {
        return Err("The image conflicts with an existing asset.".into());
    }
    if !images.contains_key(&asset.id) {
        budget(
            images
                .values()
                .map(|data| u64::try_from(data.len()).unwrap_or(u64::MAX))
                .chain([asset.bytes]),
        )?;
    }
    let at = editor
        .camera
        .world(board::Point::new(size.0 * 0.5, size.1 * 0.5));
    let scale = (480.0 / f64::from(asset.width))
        .min(320.0 / f64::from(asset.height))
        .min(1.0);
    let shape = board::Shape::node(
        bruhs_models::Uuid::new_v4().to_string(),
        board::ShapeKind::Image {
            asset_id: asset.id.clone(),
        },
        board::Rect::new(
            at.x,
            at.y,
            f64::from(asset.width) * scale,
            f64::from(asset.height) * scale,
        ),
        editor.next_z().map_err(|e| e.to_string())?,
        String::new(),
    );
    let id = shape.id.clone();
    let asset_id = asset.id.clone();
    editor
        .edit(
            vec![
                board::BoardOperation::Asset { asset },
                board::BoardOperation::shape(shape),
            ],
            now,
        )
        .map_err(|e| e.to_string())?;
    editor.selection = BTreeSet::from([id]);
    images.entry(asset_id).or_insert(bytes);
    payloads.entry(payload.sha256.clone()).or_insert(payload);
    Ok(())
}

#[cfg(test)]
mod tests;
