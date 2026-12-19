use super::*;
#[test]
fn deleted_and_foreign_transcript_uploads_keep_only_their_labels() {
    let foreign = bruhs_os::temp::NamedTempFile::new().unwrap();
    let files = [
        foreign.path().to_owned(),
        foreign.path().with_extension("missing"),
    ]
    .map(|path| UploadedFile {
        path: path.to_string_lossy().into_owned(),
        name: "diagram.png".into(),
    });
    let (metadata, images) = attachment_context(files.into()).unwrap();
    assert!(images.is_empty());
    assert_eq!(metadata.len(), 2);
    assert!(metadata.iter().all(|m| m["available"] == false
        && m["name"] == "diagram.png"
        && m.get("size_bytes").is_none()));
}

#[test]
fn titles_accept_short_unicode_and_reject_multiline_or_unstructured_output() {
    assert_eq!(
        parse(r#"{"title":"  修正検索  "}"#, 120).unwrap(),
        "修正検索"
    );
    for value in [
        "Plain text",
        r#"{"title":"line\nbreak"}"#,
        r#"{"title":"  "}"#,
    ] {
        assert!(parse(value, 120).is_err());
    }
}
