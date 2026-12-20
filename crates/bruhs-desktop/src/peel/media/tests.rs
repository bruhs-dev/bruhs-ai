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
        media_at(&store, "chart.png", project, MediaKind::Image).as_deref(),
        Ok(&b"png-bytes"[..])
    );
    assert!(media_at(&store, outside.to_str().unwrap(), project, MediaKind::Image).is_err());
    assert!(media_at(&store, "notes.txt", project, MediaKind::Image).is_err());
    assert!(media_at(
        &store,
        "https://example.com/a.png",
        project,
        MediaKind::Image
    )
    .is_err());
}

#[test]
fn oversized_or_non_image_project_files_are_refused_before_any_copy() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let project = root.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::File::create(project.join("huge.png"))
        .unwrap()
        .set_len(IMAGE_LIMIT + 1)
        .unwrap();
    std::fs::write(project.join("clip.mp4"), b"video-bytes").unwrap();
    let store = RichStore::at(root.path().join("store"));
    let project = project.to_str();
    assert_eq!(
        media_at(&store, "huge.png", project, MediaKind::Image),
        Err(IMAGE_TOO_LARGE.into())
    );
    assert_eq!(
        media_at(&store, "clip.mp4", project, MediaKind::Image),
        Err(NOT_IMAGE.into())
    );
    let copied =
        std::fs::read_dir(root.path().join("store").join("media")).map_or(0, Iterator::count);
    assert_eq!(copied, 0, "nothing is copied into the media store");
}

#[test]
fn project_media_loads_from_the_saved_copy_after_the_original_is_removed() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let project = root.path().join("project");
    fs::create_dir(&project).unwrap();
    let store = RichStore::at(root.path().join("store"));
    for (name, src, kind) in [
        ("my clip.mp4", "my%20clip.mp4", MediaKind::Video),
        ("sample.wav#2.wav", "sample.wav%232.wav", MediaKind::Audio),
        ("report.PDF", "report.PDF", MediaKind::Pdf),
    ] {
        let path = project.join(name);
        fs::write(&path, name).unwrap();
        let load = || media_at(&store, src, project.to_str(), kind).unwrap();
        assert_eq!(load(), name.as_bytes());
        fs::remove_file(path).unwrap();
        assert_eq!(load(), name.as_bytes());
    }
}

#[test]
fn project_captions_load_from_the_saved_copy_and_recheck_its_size() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let project = root.path().to_str();
    let store = RichStore::at(root.path().join("store"));
    let path = root.path().join("English captions.VTT");
    let src = "English%20captions.VTT";
    let mut bytes = "\u{feff}WEBVTT English\r\n\r\n00:00.000 --> 00:01.000\r\nHello\r\n"
        .as_bytes()
        .to_vec();
    bytes.resize(1024 * 1024, b' ');
    fs::write(&path, &bytes).unwrap();
    let load = || media_at(&store, src, project, AssetKind::Captions);
    assert_eq!(load().unwrap(), bytes);
    fs::remove_file(path).unwrap();
    assert_eq!(load().unwrap(), bytes);
    let asset = store.capture(src, project).unwrap();
    fs::File::create(asset.src)
        .unwrap()
        .set_len(CAPTION_LIMIT + 1)
        .unwrap();
    assert_eq!(load(), Err(CAPTIONS_TOO_LARGE.into()));
}

#[test]
fn captions_reject_wrong_types_oversize_and_foreign_paths_before_capture() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let project = root.path().join("project");
    fs::create_dir(&project).unwrap();
    let store = RichStore::at(root.path().join("store"));
    let load = |src: &str| media_at(&store, src, project.to_str(), AssetKind::Captions);
    fs::write(project.join("track.mp4"), b"WEBVTT\n").unwrap();
    fs::write(root.path().join("outside.vtt"), b"WEBVTT\n").unwrap();
    fs::File::create(project.join("large.vtt"))
        .unwrap()
        .set_len(1024 * 1024 + 1)
        .unwrap();
    assert_eq!(load("track.mp4"), Err(NOT_WEBVTT.into()));
    assert_eq!(load("large.vtt"), Err(CAPTIONS_TOO_LARGE.into()));
    assert!(load("%2E%2E%2Foutside.vtt").is_err());
    assert!(load("%2F%2Fexample.invalid/track.vtt").is_err());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("track.mp4", project.join("link.vtt")).unwrap();
        assert_eq!(load("link.vtt"), Err(NOT_WEBVTT.into()));
    }
    assert!(!root.path().join("store/media").exists());
}

#[test]
fn captions_require_utf8_and_a_webvtt_signature() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("track.vtt");
    let load = || read_media(path.to_str().unwrap(), AssetKind::Captions);
    fs::write(&path, b"WEBVTT\n\n").unwrap();
    assert_eq!(load().unwrap(), b"WEBVTT\n\n");
    for bytes in [b"WEBVTTjunk\n".as_slice(), b" WEBVTT\n", b"WEBVTT\n\n\xff"] {
        fs::write(&path, bytes).unwrap();
        assert_eq!(load(), Err(NOT_WEBVTT.into()));
    }
}

#[test]
fn media_kind_and_size_are_checked_before_copying() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let project = root.path().join("project");
    fs::create_dir(&project).unwrap();
    let store = RichStore::at(root.path().join("store"));
    for (name, kind, wrong) in [
        ("clip.mp4", MediaKind::Video, MediaKind::Audio),
        ("song.mp3", MediaKind::Audio, MediaKind::Pdf),
        ("report.pdf", MediaKind::Pdf, MediaKind::Video),
    ] {
        let path = project.join(name);
        fs::File::create(&path).unwrap();
        assert_eq!(
            media_at(&store, name, project.to_str(), kind),
            Err(EMPTY_FILE.into())
        );
        fs::write(&path, b"sample").unwrap();
        assert!(media_at(&store, name, project.to_str(), wrong).is_err());
        fs::File::create(path)
            .unwrap()
            .set_len(MAX_FILE_BYTES + 1)
            .unwrap();
        assert_eq!(
            media_at(&store, name, project.to_str(), kind),
            Err(FILE_TOO_LARGE.into())
        );
    }
    assert!(!root.path().join("store/media").exists());
}

#[test]
fn saved_assets_are_checked_again_for_kind_and_size() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let store = RichStore::at(root.path().join("store"));
    let path = root.path().join("clip.webm");
    fs::write(&path, b"video").unwrap();
    let project = root.path().to_str();
    let asset = store.capture("clip.webm", project).unwrap();
    fs::remove_file(path).unwrap();
    assert!(read_media(&asset.src, MediaKind::Pdf).is_err());
    fs::File::create(&asset.src)
        .unwrap()
        .set_len(MAX_FILE_BYTES + 1)
        .unwrap();
    assert_eq!(
        media_at(&store, "clip.webm", project, MediaKind::Video),
        Err(FILE_TOO_LARGE.into())
    );
}

#[test]
fn local_media_rejects_foreign_paths_and_external_sources() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let project = root.path().join("project");
    fs::create_dir(&project).unwrap();
    fs::write(root.path().join("outside.pdf"), b"outside").unwrap();
    let store = RichStore::at(root.path().join("store"));
    for src in [
        "../outside.pdf",
        "%2E%2E%2Foutside.pdf",
        "https://example.invalid/outside.pdf",
        "//example.invalid/outside.pdf",
        "file://example.invalid/outside.pdf",
        "%2F%2Fexample.invalid/outside.pdf",
        "%5C%5Cexample.invalid%5Coutside.pdf",
    ] {
        assert!(
            media_at(&store, src, project.to_str(), MediaKind::Pdf).is_err(),
            "{src}"
        );
    }
    assert!(media_at(&store, "outside.pdf", None, MediaKind::Pdf).is_err());
    assert!(!root.path().join("store/media").exists());
}

#[cfg(unix)]
#[test]
fn symlinks_cannot_escape_the_project_or_disguise_a_different_kind() {
    use std::os::unix::fs::symlink;

    let root = bruhs_os::temp::tempdir().unwrap();
    let project = root.path().join("project");
    fs::create_dir(&project).unwrap();
    fs::write(root.path().join("outside.mp4"), b"outside").unwrap();
    fs::write(project.join("report.pdf"), b"inside").unwrap();
    symlink("../outside.mp4", project.join("foreign.mp4")).unwrap();
    symlink("report.pdf", project.join("disguised.mp4")).unwrap();
    symlink("..", project.join("parent")).unwrap();
    let store = RichStore::at(root.path().join("store"));
    for src in ["foreign.mp4", "disguised.mp4", "parent/outside.mp4"] {
        assert!(
            media_at(&store, src, project.to_str(), MediaKind::Video).is_err(),
            "{src}"
        );
    }
    assert!(!root.path().join("store/media").exists());
    assert!(read_media(
        project.join("foreign.mp4").to_str().unwrap(),
        MediaKind::Video
    )
    .is_err());
}
