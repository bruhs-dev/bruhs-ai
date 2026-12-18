use super::*;

#[test]
fn pasted_text_is_written_inside_the_temp_directory() {
    let files = write_paste_files(&[
        TextAttachment {
            name: "../secret".into(),
            text: "hello".into(),
        },
        TextAttachment {
            name: "notes.txt".into(),
            text: String::new(),
        },
    ]);
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].0, "paste.txt");
    let path = std::path::Path::new(&files[0].1);
    let root = std::env::temp_dir()
        .join("bruhs-pastes")
        .canonicalize()
        .unwrap();
    assert!(path.starts_with(&root));
    assert_eq!(std::fs::read_to_string(path).unwrap(), "hello");
    let _ = std::fs::remove_file(path);
}
