use super::{preview, project_file, Page};
use std::fs;

#[test]
fn file_reader_distinguishes_binary_paths_from_source_and_guards_real_limits() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    for name in ["Report.pdf", "archive.bin", "recording.mp3", "clip.mp4"] {
        let path = root.join(name);
        fs::write(&path, [0, 255, 128]).unwrap();
        let Page::FilePath(label) = preview(&path).unwrap() else {
            panic!("binary path")
        };
        assert_eq!(label, path.to_str().unwrap());
    }
    let plain = root.join("self.txt");
    fs::write(&plain, plain.to_str().unwrap()).unwrap();
    let Page::Source { body, note } = preview(&plain).unwrap() else {
        panic!("plain source")
    };
    assert_eq!(body, plain.to_str().unwrap());
    assert!(note.is_empty());
    let html = root.join("notes.html");
    let size = 256 * 1024;
    fs::write(&html, "a".repeat(size)).unwrap();
    let Page::Source { body, note } = preview(&html).unwrap() else {
        panic!("full source")
    };
    assert_eq!(body.len(), size);
    assert_eq!(note, "Scripts and neighboring files are not loaded.");
    fs::write(&html, "a".repeat(size) + "hidden").unwrap();
    let Page::Source { body, note } = preview(&html).unwrap() else {
        panic!("truncated source")
    };
    assert_eq!(body, "a".repeat(size));
    assert_eq!(
        note,
        "Scripts and neighboring files are not loaded. This preview shows the first 256 KiB."
    );
    let inner = root.join("inner");
    fs::create_dir(&inner).unwrap();
    std::os::unix::fs::symlink(&html, inner.join("escape.html")).unwrap();
    assert!(project_file(&inner, "escape.html").is_err());
}

#[test]
fn file_reader_passes_only_valid_bounded_image_data() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().canonicalize().unwrap().join("map.png");
    let bytes = include_bytes!("../../../../bruhs-peel/assets/brand@3x.png");
    fs::write(&path, bytes).unwrap();
    let Page::Image(image) = preview(&path).unwrap() else {
        panic!("image")
    };
    assert_eq!((image.width, image.height), (156, 156));
    assert_eq!(image.bytes.as_ref(), bytes);
    fs::write(&path, b"<svg><image href='file:///fixture'/></svg>").unwrap();
    assert!(preview(&path).is_err());
    let mut oversized = bytes.to_vec();
    oversized[16..20].copy_from_slice(&u32::MAX.to_be_bytes());
    fs::write(&path, oversized).unwrap();
    assert!(preview(&path).is_err());
}
