use super::*;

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
