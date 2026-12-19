use super::*;

const ID: &str = "0f8fad5b-d9cb-469f-a165-70867728950e";

#[test]
fn malformed_or_escaping_ids_are_invalid() {
    assert!(is_valid_attachment_id(ID));
    assert!(is_valid_attachment_id(&format!("{ID}.pdf")));
    for bad in [
        "",
        "..",
        "../desktop-state.json",
        "/etc/passwd",
        &format!("{ID}/../../x"),
        &format!("{ID}.p/df"),
        &format!("{ID}."),
        &format!("{ID}.txt:stream"),
        &format!("{ID}.pdf."),
        &format!("{ID}.pdf "),
        "0f8fad5bd9cb469fa16570867728950e",
        "not-a-uuid-at-all-not-a-uuid-at-all",
    ] {
        assert!(!is_valid_attachment_id(bad), "{bad:?}");
        assert!(attachment_path_in(Path::new("/tmp/a"), bad).is_none());
    }
}

#[test]
fn ids_from_earlier_versions_keep_resolving() {
    for legacy in [
        format!("{ID}.jpg_large"),
        format!("{ID}.c++"),
        format!("{ID}.tar-1"),
        format!("{ID}.{}", "x".repeat(40)),
        format!("{ID}.tar.gz"),
        format!("{ID}.résumé"),
    ] {
        assert!(is_valid_attachment_id(&legacy), "{legacy:?}");
        assert_eq!(
            attachment_path_in(Path::new("/tmp/a"), &legacy),
            Some(Path::new("/tmp/a").join(&legacy))
        );
    }
    for bad in [
        format!("{ID}./etc/passwd"),
        format!("{ID}.x/../../y"),
        format!("{ID}.x\\..\\y"),
        format!("{ID}..x"),
        format!("{ID}.x..y"),
        format!("{ID}..."),
        format!("{ID}.x\0y"),
    ] {
        assert!(!is_valid_attachment_id(&bad), "{bad:?}");
    }
}

#[test]
fn a_legacy_attachment_is_deleted_with_its_document() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let dir = temp.path().join("attachments");
    fs::create_dir(&dir).unwrap();
    let legacy = format!("{ID}.jpg_large");
    fs::write(dir.join(&legacy), b"payload").unwrap();

    remove_attachments(&dir, std::slice::from_ref(&legacy));

    assert!(!dir.join(&legacy).exists());
}

#[test]
fn new_ids_are_valid_and_keep_a_safe_extension() {
    let id = new_attachment_id(Path::new("/x/report.pdf"));
    assert!(id.ends_with(".pdf") && is_valid_attachment_id(&id));
    let odd = new_attachment_id(Path::new("/x/notes.we!rd"));
    assert!(is_valid_attachment_id(&odd));
    assert!(!odd.contains('.'));
}

#[test]
fn stored_attachments_are_private_copies() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let source = temp.path().join("report.pdf");
    fs::write(&source, b"%PDF-1.7").unwrap();
    let dir = temp.path().join("attachments");
    let id = format!("{ID}.pdf");

    let size = store_attachment(&source, &dir, &id).unwrap();

    assert_eq!(size, 8);
    assert_eq!(fs::read(dir.join(&id)).unwrap(), b"%PDF-1.7");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&dir), 0o700);
        assert_eq!(mode(&dir.join(&id)), 0o600);
    }
    assert!(matches!(
        store_attachment(&source, &dir, &id),
        Err(AttachmentError::Write(_))
    ));
}

#[test]
fn oversized_files_are_refused_before_they_are_read() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let source = temp.path().join("huge.bin");
    let file = fs::File::create(&source).unwrap();
    file.set_len(MAX_ATTACHMENT_BYTES + 1).unwrap();
    let dir = temp.path().join("attachments");
    assert!(matches!(
        store_attachment(&source, &dir, ID),
        Err(AttachmentError::TooLarge)
    ));
    assert!(!dir.exists(), "nothing is written for a refused file");
}

#[test]
fn removal_skips_invalid_ids_and_missing_files() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let outside = temp.path().join("keep.txt");
    fs::write(&outside, b"keep").unwrap();
    let dir = temp.path().join("attachments");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join(ID), b"payload").unwrap();

    remove_attachments(
        &dir,
        &[
            ID.to_string(),
            "../keep.txt".to_string(),
            format!("{ID}.gone"),
        ],
    );

    assert!(!dir.join(ID).exists());
    assert!(outside.exists());
}

#[test]
fn interrupted_and_growing_files_leave_no_partial_payloads() {
    struct Failed;
    impl Read for Failed {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("synthetic read failure"))
        }
    }
    let temp = bruhs_os::temp::tempdir().unwrap();
    let target = temp.path().join(ID);
    let partial = io::Cursor::new(b"partial").chain(Failed);
    assert!(copy_payload(partial, &target).is_err());
    assert!(!target.exists());
    assert!(matches!(
        copy_payload(io::repeat(0), &target),
        Err(AttachmentError::TooLarge)
    ));
    assert!(!target.exists());
    assert_eq!(
        copy_payload(io::repeat(0).take(MAX_ATTACHMENT_BYTES), &target).unwrap(),
        MAX_ATTACHMENT_BYTES
    );
}

#[cfg(unix)]
#[test]
fn linked_sources_destinations_and_payloads_are_refused() {
    use std::os::unix::fs::symlink;
    let temp = bruhs_os::temp::tempdir().unwrap();
    let source = temp.path().join("secret");
    fs::write(&source, b"private").unwrap();
    let link = temp.path().join("link");
    symlink(&source, &link).unwrap();
    let dir = temp.path().join("attachments");
    assert!(matches!(
        store_attachment(&link, &dir, ID),
        Err(AttachmentError::Read(_))
    ));
    assert!(!dir.exists());
    let outside = temp.path().join("outside");
    fs::create_dir(&outside).unwrap();
    symlink(&outside, &dir).unwrap();
    assert!(store_attachment(&source, &dir, ID).is_err());
    assert!(store_attachment(&source, &dir.join("nested"), ID).is_err());
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
    fs::write(outside.join(ID), b"other").unwrap();
    assert!(checked_attachment_path(&dir, ID).is_none());
    remove_attachments(&dir, &[ID.into()]);
    assert_eq!(fs::read(outside.join(ID)).unwrap(), b"other");
    fs::remove_file(&dir).unwrap();
    fs::create_dir(&dir).unwrap();
    let payload = dir.join(ID);
    symlink(&source, &payload).unwrap();
    assert!(checked_attachment_path(&dir, ID).is_none());
    assert!(store_attachment(&source, &dir, ID).is_err());
    remove_attachments(&dir, &[ID.into()]);
    assert!(payload.is_symlink());
    assert_eq!(fs::read(&source).unwrap(), b"private");
    fs::remove_file(&payload).unwrap();
    fs::hard_link(source, payload).unwrap();
    assert!(checked_attachment_path(&dir, ID).is_none());
}
