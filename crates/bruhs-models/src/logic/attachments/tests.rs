use super::*;

#[test]
fn extensions_ignore_hashes_questions_and_leading_dots() {
    assert_eq!(file_extension("dir#1/a.PDF"), Some("pdf".into()));
    assert_eq!(file_extension("report.pdf#1"), Some("pdf".into()));
    assert_eq!(file_extension("photo.jpeg?size=1"), Some("jpeg".into()));
    assert_eq!(file_extension(".gitignore"), None);
    assert_eq!(file_extension("notes"), None);
    assert_eq!(kind_for_name("dir#1/a.PDF"), FileKind::Pdf);
    assert_eq!(kind_for_name("page.HTML"), FileKind::Html);
    assert_eq!(kind_for_name("clip.MP3"), FileKind::Audio);
    assert_eq!(kind_for_name("tour.webm"), FileKind::Video);
    assert_eq!(kind_for_name("readme.md"), FileKind::Text);
    assert_eq!(kind_for_name(".gitignore"), FileKind::Other);
}

#[test]
fn admit_enforces_count_and_size() {
    assert_eq!(admit(0, 0, "a.png", 1), Ok(FileKind::Image));
    assert_eq!(admit(0, 0, "a.png", MAX_IMAGE_BYTES), Ok(FileKind::Image));
    assert_eq!(
        admit(0, 0, "a.png", MAX_IMAGE_BYTES + 1),
        Err(IMAGE_TOO_LARGE)
    );
    assert_eq!(
        admit(0, MAX_IMAGE_TOTAL_BYTES, "b.png", 1),
        Err(IMAGE_TOTAL_TOO_LARGE)
    );
    assert_eq!(admit(0, 0, "clip.mp4", MAX_FILE_BYTES), Ok(FileKind::Video));
    assert_eq!(
        admit(0, 0, "clip.mp4", MAX_FILE_BYTES + 1),
        Err(FILE_TOO_LARGE)
    );
    assert_eq!(
        admit(MAX_FILES_PER_MESSAGE, 0, "a.txt", 1),
        Err(TOO_MANY_FILES)
    );
    assert_eq!(admit(0, 0, "empty.txt", 0), Err(EMPTY_FILE));
    assert_eq!(admit(0, 0, "   ", 1), Err(EMPTY_NAME));
    assert_eq!(admit(0, 0, "photo.HEIC", 10), Err(HEIC_NOT_CONVERTED));
    assert_eq!(admit(0, 0, "photo.heif", 10), Err(HEIC_NOT_CONVERTED));
}

#[test]
fn send_waits_for_every_upload() {
    assert!(!send_blocked(&[]));
    assert!(!send_blocked(&[UploadPhase::Ready, UploadPhase::Ready]));
    assert!(send_blocked(&[UploadPhase::Ready, UploadPhase::Pending]));
    assert!(send_blocked(&[UploadPhase::Failed]));
}

#[test]
fn viewer_opens_file_links_and_leaves_the_web_alone() {
    assert_eq!(viewer_target(""), None);
    assert_eq!(viewer_target("#top"), None);
    assert_eq!(viewer_target("https://example.com/a.md"), None);
    assert_eq!(viewer_target("javascript:alert(1)"), None);
    assert_eq!(viewer_target("//cdn.example/a.png"), None);
    assert_eq!(
        viewer_target("docs/a.md"),
        Some(ViewerLink {
            path: "docs/a.md".into(),
            source: false,
        })
    );
    assert_eq!(
        viewer_target("file:///Users/me/a.md"),
        Some(ViewerLink {
            path: "/Users/me/a.md".into(),
            source: false,
        })
    );
    assert_eq!(
        viewer_target("src/main.rs#L42"),
        Some(ViewerLink {
            path: "src/main.rs".into(),
            source: true,
        })
    );
    assert_eq!(
        viewer_target("page.html#section"),
        Some(ViewerLink {
            path: "page.html".into(),
            source: false,
        })
    );
    assert_eq!(
        viewer_target("dir#1/a.PDF"),
        Some(ViewerLink {
            path: "dir#1/a.PDF".into(),
            source: false,
        })
    );
    assert_eq!(
        viewer_target("weird#name.txt"),
        Some(ViewerLink {
            path: "weird#name.txt".into(),
            source: false,
        })
    );
}

#[test]
fn attached_files_are_named_after_the_visible_prompt() {
    assert_eq!(append_uploaded_files("hello", &[]), "hello");
    let prompt = append_uploaded_files(
        "hello",
        &[UploadedFile {
            name: "shot.png".into(),
            path: "/tmp/shot.png".into(),
        }],
    );
    assert_eq!(
        prompt,
        "hello\n\nRead these attached files\nshot.png /tmp/shot.png"
    );
    assert!(upload_disk_name("abc", "../secret.png").ends_with("-secret.png"));
    assert!(!upload_disk_name("abc", "../secret.png").contains('/'));
}
