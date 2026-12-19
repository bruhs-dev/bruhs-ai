use super::*;
#[tokio::test]
async fn downloaded_bytes_must_match_the_advertised_checksum() {
    let response = || reqwest::Response::from(hyper::Response::new(reqwest::Body::from("abc")));
    let good = format!("{:x}", Sha256::digest(b"abc"));
    store_download(response(), bruhs_os::temp::tempfile().unwrap(), Some(&good))
        .await
        .unwrap();
    let err = store_download(
        response(),
        bruhs_os::temp::tempfile().unwrap(),
        Some(&"0".repeat(64)),
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("checksum"));
}
