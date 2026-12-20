use super::*;

#[test]
fn external_captions_require_a_vtt_path_and_reject_private_urls() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let host = Host(runtime.handle().clone());
    assert_eq!(
        host.captions("https://127.0.0.1/track.mp4?name=en.vtt", None),
        Err(NOT_WEBVTT.into())
    );
    for src in [
        "http://127.0.0.1/track.vtt?lang=en",
        "//[::1]/track.VTT#en",
        "https://user@localhost/track.vtt",
    ] {
        assert_eq!(
            host.captions(src, None).unwrap_err(),
            "Could not load these external captions."
        );
    }
}

#[test]
fn external_image_approvals_do_not_authorize_local_files_or_private_urls() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let host = Host(runtime.handle().clone());
    for src in [
        "file:///tmp/chart.png",
        "http://127.0.0.1/chart.png",
        "//[::1]/chart.png",
        "https://user@localhost/chart.png",
    ] {
        assert_eq!(
            host.external_image(src).unwrap_err(),
            "Could not load this external image."
        );
    }
}

#[test]
fn external_media_approvals_do_not_authorize_local_files_or_private_urls() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let host = Host(runtime.handle().clone());
    for (src, kind) in [
        ("file:///tmp/clip.mp4", MediaKind::Video),
        ("http://127.0.0.1/song.wav", MediaKind::Audio),
        ("//[::1]/report.pdf", MediaKind::Pdf),
        ("https://user@localhost/clip.webm", MediaKind::Video),
    ] {
        assert_eq!(
            host.external_media(src, kind).unwrap_err(),
            "Could not load this external media."
        );
    }
}
