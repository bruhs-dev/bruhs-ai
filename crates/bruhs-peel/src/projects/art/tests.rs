use super::*;
use serde_json::json;

const PNG: &[u8] = include_bytes!("../../../assets/claude@3x.png");

fn projects() -> [Project; 3] {
    ["/alpha", "/beta", "linked:machine:/orchard"].map(|path| Project {
        name: "Custom title".into(),
        path: path.into(),
    })
}

#[test]
fn sidebar_project_artwork_prefers_saved_tiles_and_keeps_linked_folders_local() {
    let mut marks = Marks::default();
    marks.prepare(&projects());
    marks.restore("/alpha", &json!({"emoji":"👩🏽‍💻"}));
    marks.restore("/beta", &json!({"png":{"data": STANDARD.encode(PNG)}}));
    marks.prepare(&projects());
    assert_eq!(marks.at(0).unwrap().text, "👩🏽‍💻");
    assert_eq!(marks.at(1).unwrap().thumbnail(), Some(PNG));
    assert_eq!(marks.at(2).unwrap().text, "OR");
    for project in projects() {
        assert!(!marks.needs_icon(&project.path));
    }
    assert!(!marks.discovered("/alpha", &Arc::from(PNG)));
    let tile = marks.folder("/alpha").unwrap();
    marks.prepare(&projects());
    assert!(Arc::ptr_eq(&tile, &marks.at(0).unwrap()));
}

#[test]
fn sidebar_project_artwork_rejects_invalid_or_oversize_marks() {
    let mut marks = Marks::default();
    let mut large = PNG.to_vec();
    large[16..20].copy_from_slice(&257u32.to_be_bytes());
    for value in [
        json!({"emoji":"\n"}),
        json!({"png":{"data":"broken"}}),
        json!({"png":{"data":STANDARD.encode(&large)}}),
        json!({"png":{"data":"a".repeat(100_001)}}),
    ] {
        marks.restore("/alpha", &value);
        marks.prepare(&projects());
        let tile = marks.at(0).unwrap();
        assert_eq!(tile.text, "AL");
        assert_eq!(tile.thumbnail(), None);
    }
}

#[test]
fn sidebar_project_artwork_discovery_updates_only_the_matching_checkout() {
    let path = std::env::temp_dir()
        .join("alpha")
        .to_str()
        .unwrap()
        .to_owned();
    let mut folders = projects();
    folders[0].path.clone_from(&path);
    let mut marks = Marks::default();
    marks.prepare(&folders);
    let before = marks.at(1).unwrap();
    assert!(marks.discovered(&path, &Arc::from(PNG)));
    marks.prepare(&folders);
    assert_eq!(marks.at(0).unwrap().thumbnail(), Some(PNG));
    assert!(Arc::ptr_eq(&before, &marks.at(1).unwrap()));
    assert!(marks.reset_discovery());
    marks.prepare(&folders);
    assert_eq!(marks.at(0).unwrap().thumbnail(), None);
}
