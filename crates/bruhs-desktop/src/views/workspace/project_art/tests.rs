use super::{project_defaults, Artwork, BTreeMap, SettingsSection, STANDARD};

#[gpui::test]
fn project_mark_uses_the_checkout_folder_when_a_project_is_renamed(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = super::super::tests::thread_menu_workspace(cx);
    workspace.update(cx, |workspace, cx| {
        for scope in ["/work/my-project", r"linked:host:C:\work\my-project"] {
            assert!(matches!(
                workspace.project_mark(scope, "Renamed", cx),
                super::ProjectMark::Monogram(text) if text == "MP"
            ));
            workspace.save_project_icon(scope.to_owned(), Some(Artwork::Emoji("🥝".into())), cx);
            assert!(matches!(
                workspace.project_mark(scope, "Renamed", cx),
                super::ProjectMark::Emoji(_)
            ));
        }
    });
}

#[test]
fn project_mark_finds_local_artwork() {
    let root = bruhs_os::temp::tempdir().unwrap();
    assert!(super::discover_project_mark(root.path()).is_none());
    std::fs::create_dir(root.path().join("public")).unwrap();
    std::fs::write(root.path().join("public/favicon.svg"),
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><rect width="24" height="24" fill="green"/></svg>"#,
        ).unwrap();
    assert!(matches!(
        super::discover_project_mark(root.path()),
        Some(super::ProjectMark::Raster(_))
    ));
}
#[gpui::test]
async fn project_icon_picker_keeps_a_portable_thumbnail_and_resets_only_the_selected_project(
    cx: &mut gpui::TestAppContext,
) {
    let (w, cx, _, _) = super::super::tests::thread_menu_workspace(cx);
    let d = bruhs_os::temp::tempdir().unwrap();
    let selected = d.path().join("icon.png");
    image::RgbaImage::from_pixel(240, 120, image::Rgba([100u8, 42, 200, 255]))
        .save(&selected)
        .unwrap();
    w.update_in(cx, |w, window, cx| {
        w.set_settings_section(SettingsSection::Projects, cx);
        w.settings_project_scope = "/first".into();
        w.save_project_icon("/second".into(), Some(Artwork::Emoji("🥝".into())), cx);
        w.pick_art_image(window, cx);
    });
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(move |options| {
        assert!(options.files && !options.multiple && !options.directories);
        Some(vec![selected])
    });
    cx.condition(&w, |w, _| {
        w.project_defaults
            .get("/first")
            .is_some_and(|p| matches!(p.artwork, Some(Artwork::Png { .. })))
    })
    .await;
    drop(d);
    w.update(cx, |w, cx| {
        let json = serde_json::to_string(&w.project_defaults).unwrap();
        let saved: BTreeMap<String, project_defaults::ProjectDefaults> =
            serde_json::from_str(&json).unwrap();
        let art = saved["/first"].artwork.as_ref().unwrap();
        let Artwork::Png { data, .. } = art else {
            panic!("no image")
        };
        let thumb = image::load_from_memory(&STANDARD.decode(data).unwrap()).unwrap();
        assert_eq!((thumb.width(), thumb.height()), (96, 48));
        assert!(matches!(art.mark(), Some(super::ProjectMark::Raster(_))));
        w.save_project_icon("/first".into(), None, cx);
        assert!(!w.project_defaults.contains_key("/first"));
        assert!(matches!(
            w.project_defaults["/second"].artwork,
            Some(Artwork::Emoji(_))
        ));
    });
}
