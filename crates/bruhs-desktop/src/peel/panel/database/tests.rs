use super::*;
use bruhs_core::{
    database::{DatabaseHost, DatabaseReader},
    secrets::SecretStore,
};
use bruhs_models::Uuid;

#[tokio::test]
async fn database_project_mode_sqlite_rechecks_project_grant_revision_and_read_only_queries() {
    let root = bruhs_os::temp::tempdir().expect("isolated databases");
    let dir = root.path().canonicalize().expect("staged directory");
    let path = dir.join("empty.sqlite");
    let empty = DatabaseHost::open(path.clone(), SecretStore::in_memory())
        .await
        .expect("empty catalog");
    drop(empty);
    let host = DatabaseHost::open(dir.join("connections.sqlite"), SecretStore::in_memory())
        .await
        .expect("test database host");
    let project = dir.display().to_string();
    let c = host
        .save(SaveDatabase {
            id: Uuid::new_v4(),
            project_path: project.clone(),
            name: "Books".into(),
            target: DatabaseTarget::Sqlite {
                path: path.display().to_string(),
            },
            expected_revision: None,
            password: None,
        })
        .await
        .expect("save synthetic connection");
    let user = DatabaseReader::User;
    let connections = host
        .list(project.clone(), user)
        .await
        .expect("list project");
    let grant = DatabaseGrant {
        id: c.id,
        expected_revision: c.revision,
        enabled: true,
    };
    assert!(verified(&project, &grant, &connections));
    assert!(!verified("/other", &grant, &connections));
    let tables = host
        .tables(project.clone(), c.id, c.revision, user)
        .await
        .expect("list schema");
    assert!(tables.iter().any(|t| t.name == "database_connections"));
    let query = |sql: &str| DatabaseQuery {
        sql: sql.into(),
        id: c.id,
        revision: c.revision,
        request_id: Uuid::new_v4(),
    };
    let read = query("SELECT 1 AS value, NULL AS note");
    let before = std::fs::read(&path).expect("snapshot");
    let rows = host
        .query(project.clone(), read.clone(), user)
        .await
        .expect("read");
    assert_eq!(rows.rows, vec![vec![Some("1".into()), None]]);
    assert!(host
        .query(
            project.clone(),
            query("DROP TABLE database_connections"),
            user
        )
        .await
        .is_err());
    assert_eq!(before, std::fs::read(path).expect("retained SQLite"));
    let saved = host
        .grant(grant.clone())
        .await
        .expect("enable in temporary catalog");
    assert!(!verified(&project, &grant, &[saved]));
    assert!(host.query(project, read, user).await.is_err());
}
