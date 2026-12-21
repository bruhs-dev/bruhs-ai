use super::*;

#[test]
fn compact_phone_patch_keeps_one_filename_and_the_hunk_numbers_at_four_hundred_lines() {
    let patch = format!(
        "diff --git a/trees b/trees\n--- a/trees\n+++ b/trees\n@@ -1,198 +1,198 @@\n{}",
        "-red\n+blue\n".repeat(198)
    );
    assert_eq!(patch.lines().count(), 400);
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        let (text, _, height) = render(&patch, mode, 390., true);
        let body = text.text();
        assert!(body.starts_with("trees\n@@ -1,198 +1,198 @@\n1\t-red\n1\t+blue"));
        assert!(body.ends_with("198\t-red\n198\t+blue"));
        assert!(height >= 44);
    }
}

#[test]
fn desktop_patch_keeps_compact_file_headers_and_aligned_numbers_for_dense_pages() {
    let patch = format!(
        "diff --git a/trees b/trees\n--- a/trees\n+++ b/trees\n@@ -1,199 +1,199 @@\n{} unchanged\n",
        "-red\n+blue\n".repeat(198)
    );
    assert_eq!(patch.lines().count(), 401);
    let (text, _, height) = render(&patch, ThemeMode::Light, 900., false);
    let body = text.text();
    assert!(body.starts_with("trees\n@@ -1,199 +1,199 @@\n   1  -red\n   1  +blue\n"));
    assert!(body.ends_with(" 199   unchanged\n"));
    assert_eq!(height, 44);
}

#[test]
fn dense_phone_patch_displays_the_original_headers_text_and_line_endings() {
    for (ending, tail) in [("\n", ""), ("\r\n", "\r\n")] {
        let patch = format!(
            "diff --git a/trees b/trees\n--- a/trees\n+++ b/trees\n@@ -1,199 +1,199 @@\n{} 東京",
            "-é\n+🌳\n".repeat(198)
        )
        .replace('\n', ending)
            + tail;
        assert_eq!(patch.lines().count(), 401);
        assert!(patch.len() <= bruhs_models::mobile::TEXT_BYTES);
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            let (text, _, height) = render(&patch, mode, 390., true);
            let body = text.text();
            assert!(
                body.starts_with("diff --git a/trees b/trees"),
                "dense phone diff dropped raw file headers"
            );
            assert_eq!(body, patch);
            assert!(height >= 44);
        }
    }
}
