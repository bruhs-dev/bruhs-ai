use super::*;
use std::io::Read;
#[tokio::test]
async fn zip_bundles_local_files_and_works_after_project_deletion() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let project = dir.path().join("project");
    std::fs::create_dir(&project).unwrap();
    std::fs::write(project.join("p.png"), b"image").unwrap();
    let store = RichStore::at(dir.path().join("responses"));
    store
        .capture("p.png", Some(project.to_str().unwrap()))
        .unwrap();
    std::fs::remove_dir_all(&project).unwrap();
    let bundle = build(
        store,
        ExportRequest {
            markdown: "![Photo](p.png)".into(),
            project: Some(project.to_string_lossy().into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let mut archive = zip::ZipArchive::new(bundle.reopen().unwrap()).unwrap();
    assert!(archive.by_name("index.html").is_ok());
    let mut source = String::new();
    archive
        .by_name("reply.md")
        .unwrap()
        .read_to_string(&mut source)
        .unwrap();
    assert!(source.contains("media/"));
    assert!(archive.file_names().any(|name| name
        .expect("generated bundle entry name should be valid")
        .starts_with("media/")));
}
