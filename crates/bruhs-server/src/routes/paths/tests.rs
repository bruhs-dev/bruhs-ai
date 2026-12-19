use super::*;
use axum::http::StatusCode;
use axum::response::IntoResponse;

fn status(error: HomePathError) -> StatusCode {
    AppError::from(error).into_response().status()
}

#[tokio::test]
async fn paths_resolve_only_inside_the_canonical_home() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let home = root.path().join("home");
    let project = home.join("project");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir(root.path().join("elsewhere")).unwrap();

    let inside = HomePath::resolve_in(project.to_str().unwrap(), Some(&home))
        .await
        .unwrap();
    assert_eq!(inside.as_path(), project.canonicalize().unwrap());
    assert!(!inside.is_home());

    let at_home = HomePath::resolve_in(home.to_str().unwrap(), Some(&home))
        .await
        .unwrap();
    assert!(at_home.is_home());

    // `..` and symlinks are resolved before the check.
    let escape = project.join("../../elsewhere");
    let error = HomePath::resolve_in(escape.to_str().unwrap(), Some(&home))
        .await
        .unwrap_err();
    assert!(matches!(error, HomePathError::OutsideHome));
    assert_eq!(status(error), StatusCode::FORBIDDEN);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root.path().join("elsewhere"), home.join("link")).unwrap();
        let error = HomePath::resolve_in(home.join("link").to_str().unwrap(), Some(&home))
            .await
            .unwrap_err();
        assert!(matches!(error, HomePathError::OutsideHome));
    }

    let error = HomePath::resolve_in(home.join("missing").to_str().unwrap(), Some(&home))
        .await
        .unwrap_err();
    assert!(matches!(error, HomePathError::Unresolvable(_)));
    assert_eq!(status(error), StatusCode::BAD_REQUEST);
    assert!(matches!(
        HomePath::resolve_in("", Some(&home)).await.unwrap_err(),
        HomePathError::Missing
    ));
}

/// Without a resolvable home directory nothing is allowed: the check
/// used to be skipped, which let every path through.
#[tokio::test]
async fn an_unknown_home_confines_everything() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().to_str().unwrap();

    let error = HomePath::resolve_in(path, None).await.unwrap_err();
    assert!(matches!(error, HomePathError::HomeUnknown));
    assert_eq!(status(error), StatusCode::INTERNAL_SERVER_ERROR);

    let error = HomePath::resolve_in(path, Some(Path::new("")))
        .await
        .unwrap_err();
    assert!(matches!(error, HomePathError::HomeUnknown));

    let gone = root.path().join("no-such-home");
    let error = HomePath::resolve_in(path, Some(&gone)).await.unwrap_err();
    assert!(matches!(error, HomePathError::HomeUnresolvable(_)));
    assert_eq!(status(error), StatusCode::INTERNAL_SERVER_ERROR);
}
