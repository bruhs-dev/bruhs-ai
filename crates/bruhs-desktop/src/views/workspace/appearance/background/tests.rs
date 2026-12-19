use super::style::{Geometry, Length, Sizing, Source};
use super::{discover, Picture, MAX_BYTES};
use crate::views::workspace::appearance::stylesheet;
use bruhs_ui::ThemeMode;
use std::{collections::BTreeMap, fs};

#[test]
fn companion_file_discovery_matches_reference_precedence_and_limit() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let base = dir.path();
    assert!(discover(base, "missing").is_none());
    for ext in ["jpeg", "jpg", "png", "webp"] {
        let path = base.join(format!("tide.{ext}"));
        image::RgbImage::from_pixel(5, 7, image::Rgb([19, 78, 133]))
            .save(&path)
            .unwrap();
        let revision = discover(base, "tide").unwrap();
        assert_eq!(revision.path, path);
        assert_eq!(Picture::load(&revision).unwrap().native, (5, 7));
    }
    fs::File::create(base.join("tide.webp"))
        .unwrap()
        .set_len(MAX_BYTES + 1)
        .unwrap();
    assert_eq!(discover(base, "tide").unwrap().path, base.join("tide.png"));
    assert!(discover(base, "../tide").is_none());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(base.join("tide.png"), base.join("link.png")).unwrap();
        assert!(discover(base, "link").is_none());
    }
    fs::write(base.join("tide.png"), b"partial write").unwrap();
    assert!(Picture::load(&discover(base, "tide").unwrap()).is_none());
    fs::remove_file(base.join("tide.png")).unwrap();
    assert_eq!(discover(base, "tide").unwrap().path, base.join("tide.jpg"));
}

#[test]
fn background_shorthand_and_longhands_follow_the_active_theme_variant() {
    let css = r#"
          :root { --wall: var(--theme-background-image); }
          .dark [data-slot=sidebar] { background: var(--wall) center / cover no-repeat #012345; }
          [data-slot=sidebar] { background-image: none; --inner: var(--wall); }
          [data-slot=sidebar-inner] { background-image:var(--inner); background-repeat:repeat-x; }
          [data-chat-header] { background-image:var(--theme-background-image) !important; }
          .dark [data-chat-header] { background:#141210; background-position:bottom right; }
          [data-user-message-bubble] { background: var(--wall) left / 25% auto; background:none; }
          [data-workspace-area=conversation] { background-image:url("https://invalid.test/outside.png"); }
        "#;
    let dark =
        stylesheet::apply(css, ThemeMode::Dark, &BTreeMap::new(), &mut BTreeMap::new()).images;
    let expected = Geometry {
        sizing: Sizing::Cover,
        position: (Length::Percent(5000), Length::Percent(5000)),
        repeat: (false, false),
    };
    assert_eq!(dark["Sidebar"].geometry(0), expected);
    assert_eq!(dark["Sidebar"].color, Some([1, 35, 69, 255]));
    assert_eq!(dark["Sidebar"].images, [Source::Companion]);
    assert_eq!(dark["SidebarInner"].geometry(0).repeat, (true, false));
    assert_eq!(
        dark["Header"].geometry(0).position,
        (Length::Percent(10000), Length::Percent(10000))
    );
    assert!(!dark.contains_key("UserBubble") && !dark.contains_key("Conversation"));
    let light = stylesheet::apply(
        css,
        ThemeMode::Light,
        &BTreeMap::new(),
        &mut BTreeMap::new(),
    )
    .images;
    assert!(!light.contains_key("Sidebar"));
    assert!(light["Header"].active() && light["SidebarInner"].active());
}
