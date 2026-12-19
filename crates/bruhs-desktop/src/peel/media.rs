use bruhs_core::rich_responses::RichStore;
use bruhs_models::logic::attachments::{kind_for_name, FileKind};
use bruhs_peel::MediaHost;

const LIMIT: u64 = 32 * 1024 * 1024;

pub(super) struct Host;

impl MediaHost for Host {
    fn image(&self, src: &str, project: Option<&str>) -> Result<Vec<u8>, String> {
        let store = RichStore::open_default().map_err(|error| error.to_string())?;
        image_at(&store, src, project)
    }
}

fn image_at(store: &RichStore, src: &str, project: Option<&str>) -> Result<Vec<u8>, String> {
    let asset = store
        .capture(src, project)
        .map_err(|error| error.to_string())?;
    if kind_for_name(&asset.src) != FileKind::Image {
        return Err("This media is not an image.".into());
    }
    let size = std::fs::metadata(&asset.src)
        .map_err(|error| error.to_string())?
        .len();
    if size > LIMIT {
        return Err("This image is too large to show inline.".into());
    }
    std::fs::read(&asset.src).map_err(|error| error.to_string())
}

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
}
