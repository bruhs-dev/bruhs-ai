use super::*;
#[tokio::test]
async fn cloud_audio_accepts_legacy_wav_and_scoped_hints_without_query_parameters() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/transcribe", listener.local_addr().unwrap());
    let router = axum::Router::new().route(
        "/transcribe",
        axum::routing::post(|uri: axum::http::Uri, body: CloudAudio| async move {
            assert!(uri.query().is_none());
            assert_eq!(&*body.audio, b"WAV");
            Json(body.hints)
        }),
    );
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    #[expect(
        clippy::disallowed_methods,
        reason = "bruhs-capture does not depend on bruhs-core"
    )]
    let client = reqwest::Client::new();
    let plain = client
        .post(&url)
        .header("Content-Type", "audio/wav")
        .body("WAV")
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<SpeechHints>()
        .await
        .unwrap();
    assert!(plain.terms.is_empty());
    let request = |terms| {
        client.post(&url).multipart(
            reqwest::multipart::Form::new()
                .part("audio", reqwest::multipart::Part::bytes(b"WAV".to_vec()))
                .text(
                    "hints",
                    serde_json::json!({"terms": terms, "preserve_correction_words": true})
                        .to_string(),
                ),
        )
    };
    let hints = request(vec!["Montréal"])
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<SpeechHints>()
        .await
        .unwrap();
    assert_eq!(hints.terms, ["Montréal"]);
    assert!(hints.preserve_correction_words);
    for invalid in [vec!["term"; 101], vec!["two\nlines"]] {
        assert_eq!(
            request(invalid).send().await.unwrap().status(),
            StatusCode::BAD_REQUEST
        );
    }
    server.abort();
}

#[test]
fn private_key_round_trip_never_returns_the_secret_to_settings() {
    let key =
        keyring::Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
    assert!(read_key(&key).unwrap().is_none());
    assert!(change_key(&key, KeyChange::Save("two lines\nprivate".into())).is_err());
    let saved = change_key(&key, KeyChange::Save("synthetic-api-key".into())).unwrap();
    assert_eq!(
        serde_json::to_value(saved).unwrap(),
        serde_json::json!({"configured":true})
    );
    assert_eq!(
        read_key(&key).unwrap().as_deref(),
        Some("synthetic-api-key")
    );
    assert!(!change_key(&key, KeyChange::Remove).unwrap().configured);
    assert!(read_key(&key).unwrap().is_none());
}
