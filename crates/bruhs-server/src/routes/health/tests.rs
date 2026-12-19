use super::*;

#[tokio::test]
async fn health_names_the_server_and_its_build() {
    let Json(health) = get_health().await;
    assert!(health.ok);
    assert_eq!(health.app, "bruhs-server");
    assert_eq!(health.build, env!("BRUHS_BUILD_COMMIT"));
}
