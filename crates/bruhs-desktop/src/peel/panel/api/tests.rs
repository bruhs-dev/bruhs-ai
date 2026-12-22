use bruhs_core::{api_client::ApiClientHost, secrets::SecretStore};
use bruhs_models::{api_client::*, Uuid};

#[tokio::test]
async fn api_project_mode_uses_the_scoped_collection_and_declines_without_sending() {
    let root = bruhs_os::temp::tempdir().expect("isolated API project");
    let project = root
        .path()
        .canonicalize()
        .expect("project")
        .display()
        .to_string();
    let host = ApiClientHost::new(SecretStore::in_memory(), Vec::new()).expect("local fixture");
    let request = import_curl("curl https://orchard.invalid/rows").expect("request");
    let input = SaveApiCollection {
        project_path: project.clone(),
        expected_revision: None,
        collection: ApiCollection {
            requests: vec![request.clone()],
            ..Default::default()
        },
    };
    let saved = host
        .save(input.clone())
        .await
        .expect("save project collection");
    assert!(host.save(input).await.is_err());
    assert_eq!(
        host.collection(project.clone())
            .await
            .expect("load project collection"),
        saved
    );
    let pending = host
        .propose(ProposeApiRequest {
            project_path: project.clone(),
            request,
            environment: ApiEnvironment::default(),
            scope: Uuid::new_v4(),
            thread_id: "synthetic".into(),
        })
        .await
        .expect("pending proposal");
    assert!(api_approval_review(&pending).contains("GET https://orchard.invalid/rows"));
    let declined = host
        .decide(ApiProposalDecision {
            project_path: project,
            id: pending.id,
            approve: false,
        })
        .await
        .expect("decline");
    assert!(matches!(declined.state, ApiProposalState::Declined));
}
