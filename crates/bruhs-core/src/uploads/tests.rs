use super::*;

#[test]
fn uploads_stay_inside_the_attachment_directory() {
    let uploaded = write_upload("../secret.png", b"png").unwrap();
    assert_eq!(uploaded.name, "secret.png");
    let path = Path::new(&uploaded.path);
    let root = media_output_directory().unwrap().canonicalize().unwrap();
    assert!(path.starts_with(&root));
    assert!(is_upload_path(&uploaded.path));
    assert!(require_uploaded(std::slice::from_ref(&uploaded)).is_ok());
    assert_eq!(std::fs::read(path).unwrap(), b"png");
    assert!(require_uploaded(&[UploadedFile {
        name: "x".into(),
        path: "/etc/passwd".into(),
    }])
    .is_err());
    let _ = std::fs::remove_file(path);
}

#[test]
fn heic_and_oversize_images_are_not_written() {
    assert!(write_upload("shot.heic", b"heic").is_err());
    assert!(write_upload("empty.txt", b"").is_err());
}

#[test]
fn linked_thread_uploads_scope_binary_files_to_grant_and_thread() {
    let png = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x01];
    let uploaded = write_linked_thread_upload("grant-a", "thread-1", "../shot.png", &png)
        .expect("binary png should upload");
    assert_eq!(uploaded.name, "shot.png");
    assert_eq!(uploaded.bytes, png.len() as u64);
    assert!(!uploaded.id.contains('/') && !uploaded.id.contains('\\'));
    let resolved =
        resolve_linked_thread_uploads("grant-a", "thread-1", std::slice::from_ref(&uploaded))
            .expect("owner grant and thread should resolve");
    assert_eq!(resolved.len(), 1);
    assert_eq!(resolved[0].name, "shot.png");
    assert_eq!(std::fs::read(&resolved[0].path).unwrap(), png);
    assert!(
        resolve_linked_thread_uploads("grant-b", "thread-1", std::slice::from_ref(&uploaded))
            .is_err()
    );
    assert!(
        resolve_linked_thread_uploads("grant-a", "thread-2", std::slice::from_ref(&uploaded))
            .is_err()
    );
    assert!(
        resolve_linked_thread_uploads("grant-a", "thread-1", &[uploaded.clone(), uploaded],)
            .is_err()
    );
    let _ = std::fs::remove_file(&resolved[0].path);
}

#[test]
fn the_viewer_reads_project_files_and_files_outside_it() {
    let root = std::env::temp_dir().join(format!("bruhs-open-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let docs = root.join("docs");
    std::fs::create_dir_all(&docs).unwrap();
    std::fs::write(docs.join("a.md"), b"hello").unwrap();
    let outside = std::env::temp_dir().join(format!("bruhs-outside-{}.txt", std::process::id()));
    std::fs::write(&outside, b"out").unwrap();

    let opened = open_for_viewer("docs/a.md", Some(&root)).unwrap();
    assert_eq!(opened.kind, FileKind::Text);
    assert_eq!(opened.text.as_deref(), Some("hello"));
    assert!(!opened.truncated);

    let opened = open_for_viewer(outside.to_str().unwrap(), Some(&root)).unwrap();
    assert_eq!(opened.text.as_deref(), Some("out"));

    assert_eq!(
        open_for_viewer("docs/missing.md", Some(&root)).unwrap_err(),
        OpenError::NotFound
    );
    assert_eq!(
        open_for_viewer("docs", Some(&root)).unwrap_err(),
        OpenError::NotAFile
    );
    assert_eq!(
        open_for_viewer("docs/a.md", None).unwrap_err(),
        OpenError::NoProject
    );

    let big = root.join("big.txt");
    std::fs::write(&big, vec![b'a'; TEXT_PREVIEW_BYTES + 8]).unwrap();
    let opened = open_for_viewer(big.to_str().unwrap(), None).unwrap();
    assert!(opened.truncated);
    assert_eq!(opened.text.unwrap().len(), TEXT_PREVIEW_BYTES);

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_file(&outside);
}
