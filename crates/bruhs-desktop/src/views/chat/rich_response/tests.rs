use super::{embed_body, geometry_script, interactive_host_script, RichEmbeds};
use bruhs_models::logic::rich_response::ResponseBlock;
use gpui::{point, px, size, Bounds};

#[gpui::test]
fn parent_close_releases_hosts_before_window_drop_and_keeps_widget_state(
    cx: &mut gpui::TestAppContext,
) {
    use super::{Entry, Rc, RefCell};
    let cache = Rc::new(RefCell::new(RichEmbeds::default()));
    let root_cache = Rc::clone(&cache);
    let (_root, cx) = cx.add_window_view(move |window, app| {
        RichEmbeds::track_parent(&root_cache, window, app);
        gpui::EmptyView
    });
    let key = (0, 0, "widget".into(), "project".into());
    let mut entry = Entry::default();
    entry.state.custom = serde_json::json!({"count": 3});
    cache.borrow_mut().entries.insert(key.clone(), entry);
    assert!(cache.borrow().parent_window.is_some());
    cx.update(|window, _| window.remove_window());
    let embeds = cache.borrow();
    assert!(embeds.parent_window.is_none());
    assert_eq!(
        embeds.entries[&key].state.custom,
        serde_json::json!({"count": 3})
    );
}

#[test]
fn clipping_preserves_the_full_layout_and_offsets_hidden_content() {
    let full = Bounds::new(point(px(20.0), px(80.0)), size(px(500.0), px(360.0)));
    let viewport = Bounds::new(point(px(0.0), px(120.0)), size(px(800.0), px(200.0)));
    let visible = full.intersect(&viewport);
    assert_eq!(
        visible,
        Bounds::new(point(px(20.0), px(120.0)), size(px(500.0), px(200.0)))
    );
    assert!(geometry_script(full, visible).contains("width:500px;height:360px;left:0px;top:-40px"));
}

#[test]
fn html_content_is_contained_in_an_opaque_sandbox() {
    use bruhs_models::logic::rich_response::HtmlBlock;
    let html = ResponseBlock::Html(HtmlBlock {
        html: "</iframe><script>window.parent.document.body.remove()</script>".into(),
        title: "\"unsafe\"".into(),
    });
    let body = embed_body(&html, "http://127.0.0.1:3001", "/project");
    assert!(
        body.is_empty(),
        "Assistant source never becomes native top-frame markup"
    );
    let script = interactive_host_script("<button>Safe</button>", "native-instance");
    assert!(script.contains("allow-scripts"));
    assert!(!script.contains("allow-same-origin"));
}

#[test]
fn workspace_and_chat_occlusion_hide_native_surfaces() {
    let mut embeds = RichEmbeds::default();
    assert!(embeds.shown());
    embeds.set_occluded(true);
    assert!(!embeds.shown());
    embeds.set_occluded(false);
    embeds.workspace_shown = false;
    assert!(!embeds.shown());
}

#[test]
fn removed_replies_lose_their_export_consent() {
    let mut embeds = RichEmbeds::default();
    embeds.export_state.extend([1, 3]);
    embeds.export_remote.extend([1, 3]);
    embeds.export_open.extend([1, 3]);
    embeds.truncate(2);
    assert_eq!(embeds.export_state, [1].into());
    assert_eq!(embeds.export_remote, [1].into());
    assert_eq!(embeds.export_open, [1].into());
    embeds.clear();
    assert!(embeds.export_state.is_empty());
    assert!(embeds.export_remote.is_empty());
    assert!(embeds.export_open.is_empty());
}

#[test]
fn ordinary_remote_media_does_not_require_cors() {
    use bruhs_models::logic::rich_response::{MediaBlock, MediaKind};
    for kind in [MediaKind::Video, MediaKind::Audio] {
        let media = ResponseBlock::Media(MediaBlock {
            kind,
            src: "https://example.com/no-cors.mp4".into(),
            ..MediaBlock::default()
        });
        let body = embed_body(&media, "http://127.0.0.1:3001", "/project");
        assert!(!body.contains("crossorigin"));
        assert!(body.contains("preload=\"none\""));
    }
}
