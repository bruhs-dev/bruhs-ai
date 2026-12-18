use super::*;
#[tokio::test]
#[ignore = "requires a private capture host and a WAV fixture with speech"]
async fn local_preview_does_not_duplicate_the_final_draft() {
    let bytes =
        std::fs::read(std::env::var_os("BRUHS_TEST_DICTATION_WAV").expect("WAV fixture")).unwrap();
    let options = bruhs_models::local_tools::DictationOptions {
        client_filters_text: false,
        model: bruhs_models::WhisperModel::TinyEn,
        language: Some("en".into()),
        silence_filtering: false,
        remove_filler_words: false,
    };
    let (chunks, audio) = mpsc::channel(1);
    let (updates, mut preview) = watch::channel(String::new());
    let decoder = tokio::spawn(transcribe(audio, options.clone(), updates));
    chunks.send(bytes.clone()).await.unwrap();
    preview.changed().await.unwrap();
    let first = preview.borrow_and_update().clone();
    assert!(!first.is_empty());
    chunks.send(bytes.clone()).await.unwrap();
    preview.changed().await.unwrap();
    assert_eq!(*preview.borrow(), format!("{first} {first}"));
    drop(chunks);
    decoder.await.unwrap();
    let final_text = bruhs_core::capture_client::transcribe_dictation(
        bruhs_core::capture_client::endpoint(),
        &options,
        bytes,
    )
    .await
    .unwrap()
    .text;
    let draft =
        bruhs_models::local_tools::insert_dictation("Draft", "Draft", 5..5, &final_text).unwrap();
    assert!(draft.ends_with(&first));
    assert_eq!(draft.matches(&first).count(), 1);
}

#[test]
fn preview_chunks_prefer_a_pause_and_bound_continuous_speech() {
    assert_eq!(chunk_end(&vec![1.; 199], 100), None);
    let mut speech = vec![0.5; 350];
    speech[260..280].fill(0.);
    assert_eq!(chunk_end(&speech, 100), Some(280));
    assert_eq!(chunk_end(&vec![1.; 950], 100), Some(800));
}
