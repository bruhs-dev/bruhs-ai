use super::*;

#[tokio::test(flavor = "current_thread")]
async fn uploaded_files_pass_and_foreign_paths_stay_rejected() {
    let file = tokio::task::spawn_blocking(|| {
        bruhs_core::write_upload("performance.txt", b"hello from an attachment")
    })
    .await
    .unwrap()
    .unwrap();
    reject_foreign_uploads(std::slice::from_ref(&file))
        .await
        .unwrap();
    tokio::fs::remove_file(&file.path).await.unwrap();

    let foreign = UploadedFile {
        name: "foreign.txt".into(),
        path: "/not/an/upload".into(),
    };
    assert!(matches!(
        reject_foreign_uploads(&[foreign]).await,
        Err(AppError::BadRequest(_))
    ));
    reject_foreign_uploads(&[]).await.unwrap();
}
