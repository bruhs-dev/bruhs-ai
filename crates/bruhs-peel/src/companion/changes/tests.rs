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

#[test]
fn phone_diff_page_reaches_only_available_actions_with_room_to_read() {
    use peel::{Control, Session};
    struct Preview(Changes, bool);
    impl App for Preview {
        type Action = Action;
        fn view(&self) -> View<Action> {
            self.view_for(Rect::default())
        }
        fn view_for(&self, bounds: Rect) -> View<Action> {
            self.0.view_for(ThemeMode::Light, bounds, self.1)
        }
        fn update(&mut self, _: Action, _: &mut Context<Action>) {}
    }
    let page = |phone: bool, previous: bool, next: bool| {
        let view = Changes {
            page: Some(MobileTextPage {
                offset: if previous { 14 } else { 0 },
                revision: "guide".into(),
                text: "-apple\n+cherry".into(),
                next_offset: next.then_some(28),
                source_truncated: !next,
            }),
            previous: if previous { vec![0] } else { vec![] },
            failed: next,
            ..Default::default()
        };
        Session::with_scroll_areas(Preview(view, phone), 320., 238.)
    };
    for (previous, next) in [(false, true), (true, true), (true, false)] {
        let mut ui = page(true, previous, next);
        let [area] = ui.scroll_areas() else {
            panic!("compact phone diff squeezes the patch instead of scrolling");
        };
        assert_eq!(ui.node("back").unwrap().scroll, None);
        assert!(ui.node("diff").unwrap().bounds.height >= 88.);
        for (key, present) in [("previous", previous), ("next", next), ("reload", next)] {
            assert_eq!(ui.node(key).is_some(), present);
            if let Some(node) = ui.node(key) {
                assert_eq!(node.scroll, Some(area.key));
                assert!(node.bounds.height >= 44.);
                assert!(node.bounds.width >= 270.);
                assert!(matches!(
                    node.control,
                    Control::Button { enabled: true, .. }
                ));
            }
        }
        if next {
            assert!(ui.node("diff-error").is_some());
        } else {
            assert_eq!(
                ui.node("truncated").unwrap().control.name(),
                "Open on your computer to see the rest."
            );
        }
        ui.resize(390., 844.);
        assert!(
            ui.scroll_areas().is_empty(),
            "full-height diff mounted an unnecessary scroll area"
        );
        assert_eq!(ui.node("copy-diff").unwrap().scroll, None);
    }
    let desktop = page(false, false, true);
    assert!(matches!(
        desktop.node("previous").unwrap().control,
        Control::Button { enabled: false, .. }
    ));
    assert!(desktop.scroll_areas().is_empty());
}
