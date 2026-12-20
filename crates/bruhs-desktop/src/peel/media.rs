use bruhs_core::rich_responses::RichStore;
use bruhs_models::logic::attachments::{kind_for_name, viewer_target, FileKind};
use bruhs_peel::MediaHost;

const LIMIT: u64 = 32 * 1024 * 1024;

pub(super) struct Host(pub(super) tokio::runtime::Handle);

impl MediaHost for Host {
    fn image(&self, src: &str, project: Option<&str>) -> Result<Vec<u8>, String> {
        let store = RichStore::open_default().map_err(|error| error.to_string())?;
        image_at(&store, src, project)
    }

    fn external_image(&self, src: &str) -> Result<Vec<u8>, String> {
        let directory = bruhs_os::temp::tempdir().map_err(|error| error.to_string())?;
        let store = RichStore::at(directory.path());
        let url = src.strip_prefix("//").map(|host| format!("https://{host}"));
        let asset = self
            .0
            .block_on(bruhs_core::rich_responses::remote::download(
                &store,
                url.as_deref().unwrap_or(src),
            ))
            .map_err(|_| "Could not load this external image.".to_owned())?;
        read_image(&asset.src)
    }
}

const NOT_IMAGE: &str = "This media is not an image.";
const TOO_LARGE: &str = "This image is too large to show inline.";

fn refuse_before_capture(src: &str, project: Option<&str>) -> Result<(), String> {
    let Some(link) = viewer_target(src) else {
        return Ok(());
    };
    if kind_for_name(&link.path) != FileKind::Image {
        return Err(NOT_IMAGE.into());
    }
    let raw = std::path::Path::new(&link.path);
    let input = if raw.is_absolute() {
        Some(raw.to_path_buf())
    } else {
        project
            .filter(|p| !p.is_empty())
            .map(|p| std::path::Path::new(p).join(raw))
    };
    match input.and_then(|path| std::fs::metadata(path).ok()) {
        Some(found) if found.len() > LIMIT => Err(TOO_LARGE.into()),
        _ => Ok(()),
    }
}

fn image_at(store: &RichStore, src: &str, project: Option<&str>) -> Result<Vec<u8>, String> {
    refuse_before_capture(src, project)?;
    let asset = store
        .capture(src, project)
        .map_err(|error| error.to_string())?;
    read_image(&asset.src)
}

fn read_image(path: &str) -> Result<Vec<u8>, String> {
    if kind_for_name(path) != FileKind::Image {
        return Err(NOT_IMAGE.into());
    }
    let size = std::fs::metadata(path)
        .map_err(|error| error.to_string())?
        .len();
    if size > LIMIT {
        return Err(TOO_LARGE.into());
    }
    std::fs::read(path).map_err(|error| error.to_string())
}

#[cfg(test)]
#[path = "media/external_tests.rs"]
mod external_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_images_load_and_files_outside_the_project_are_refused() {
        let root = bruhs_os::temp::tempdir().unwrap();
        let project = root.path().join("project");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(project.join("chart.png"), b"png-bytes").unwrap();
        std::fs::write(project.join("notes.txt"), b"text").unwrap();
        let outside = root.path().join("outside.png");
        std::fs::write(&outside, b"png-bytes").unwrap();
        let store = RichStore::at(root.path().join("store"));
        let project = project.to_str();
        assert_eq!(
            image_at(&store, "chart.png", project).as_deref(),
            Ok(&b"png-bytes"[..])
        );
        assert!(image_at(&store, outside.to_str().unwrap(), project).is_err());
        assert!(image_at(&store, "notes.txt", project).is_err());
        assert!(image_at(&store, "https://example.com/a.png", project).is_err());
    }

    #[test]
    fn oversized_or_non_image_project_files_are_refused_before_any_copy() {
        let root = bruhs_os::temp::tempdir().unwrap();
        let project = root.path().join("project");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::File::create(project.join("huge.png"))
            .unwrap()
            .set_len(LIMIT + 1)
            .unwrap();
        std::fs::write(project.join("clip.mp4"), b"video-bytes").unwrap();
        let store = RichStore::at(root.path().join("store"));
        let project = project.to_str();
        assert_eq!(image_at(&store, "huge.png", project), Err(TOO_LARGE.into()));
        assert_eq!(image_at(&store, "clip.mp4", project), Err(NOT_IMAGE.into()));
        let copied =
            std::fs::read_dir(root.path().join("store").join("media")).map_or(0, Iterator::count);
        assert_eq!(copied, 0, "nothing is copied into the media store");
    }
}
