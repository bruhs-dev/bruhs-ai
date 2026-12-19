use super::{
    provider_logo_path, AgentProvider, DesktopAssets, ALERT_TRIANGLE_ICON_PATH, CHECK_ICON_PATH,
    CLOSE_ICON_PATH, ELLIPSIS_ICON_PATH, FOLDER_ICON_PATH, GIT_BRANCH_ICON_PATH,
    PROVIDER_LOGO_OPACITY, PROVIDER_LOGO_SIZE_PX, SUN_ICON_PATH,
};
use gpui::AssetSource as _;

#[test]
fn every_inbox_logo_is_embedded() {
    for path in super::inbox_logos::ALL {
        let svg = DesktopAssets.load(path).unwrap().expect(path);
        assert!(svg.starts_with(b"<svg"), "{path}");
    }
}

#[test]
fn every_app_has_a_logo() {
    for app in &bruhs_models::apps::CONNECTORS {
        let path = super::app_logo_path(app.id);
        assert!(
            DesktopAssets.load(&path).unwrap().is_some(),
            "missing {path}"
        );
    }
}

#[test]
fn top_bar_icons_should_be_embedded() {
    for path in [
        "icons/panel-left.svg",
        "icons/bot.svg",
        "icons/layout-dashboard.svg",
        "icons/calendar.svg",
        "icons/plus.svg",
        "icons/search.svg",
        "icons/settings.svg",
        "icons/square-terminal.svg",
    ] {
        assert!(
            DesktopAssets.load(path).unwrap().is_some(),
            "missing {path}"
        );
    }
}

/// Every `"icons/….svg"` the desktop names must be served by `DesktopAssets`
/// (via `bruhs_ui::icons::load` or app-specific overrides): an unknown path
/// loads nothing and the icon draws blank.
#[test]
fn every_icon_path_in_the_source_is_served() {
    fn visit(dir: &std::path::Path, found: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                visit(&path, found);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                let mut rest = text.as_str();
                while let Some(start) = rest.find("\"icons/") {
                    rest = &rest[start + 1..];
                    let end = rest.find('"').unwrap();
                    let literal = &rest[..end];
                    if literal.ends_with(".svg")
                        && literal.bytes().all(|b| {
                            b.is_ascii_lowercase() || b.is_ascii_digit() || b"-./".contains(&b)
                        })
                    {
                        found.push(literal.to_string());
                    }
                    rest = &rest[end..];
                }
            }
        }
    }
    let mut paths = Vec::new();
    visit(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut paths,
    );
    assert!(DesktopAssets.load(SUN_ICON_PATH).unwrap().is_some());
    for path in paths {
        assert!(
            DesktopAssets.load(&path).unwrap().is_some(),
            "{path} is named in the source but not served"
        );
    }
}

#[test]
fn provider_logo_path_should_match_web_assets() {
    assert_eq!(
        provider_logo_path(AgentProvider::Claude),
        "logos/claude.svg"
    );
    assert_eq!(provider_logo_path(AgentProvider::Codex), "logos/openai.svg");
}

#[test]
fn built_in_providers_have_embedded_marks() {
    for provider in AgentProvider::ALL
        .into_iter()
        .filter(|p| *p != AgentProvider::Acp)
    {
        let path = provider_logo_path(provider);
        assert!(path.starts_with("logos/"));
        let svg = DesktopAssets.load(path).unwrap().expect("embedded mark");
        let svg = std::str::from_utf8(&svg).unwrap();
        assert!(svg.contains("<svg"));
        assert!(
            svg.contains("viewBox=\"0 0 24 24\""),
            "{path} needs a square canvas"
        );
    }
}

#[test]
fn provider_logo_size_should_match_web_provider_logo_class() {
    assert_eq!(PROVIDER_LOGO_SIZE_PX, 12.0);
}

#[test]
fn provider_logo_opacity_should_match_web_provider_logo_class() {
    assert_eq!(PROVIDER_LOGO_OPACITY, 0.6);
}

#[test]
fn git_branch_icon_path_should_match_web_icon_name() {
    assert_eq!(GIT_BRANCH_ICON_PATH, "icons/git-branch.svg");
}

#[test]
fn folder_icon_path_should_match_web_icon_name() {
    assert_eq!(FOLDER_ICON_PATH, "icons/folder.svg");
}

#[test]
fn ellipsis_icon_should_load_like_web_icon_name() {
    assert_eq!(ELLIPSIS_ICON_PATH, "icons/ellipsis.svg");
    let svg = DesktopAssets.load(ELLIPSIS_ICON_PATH).unwrap().unwrap();
    assert!(std::str::from_utf8(&svg)
        .unwrap()
        .contains(r#"<circle cx="19" cy="12" r="1"/>"#));
}

#[test]
fn permission_prompt_icon_paths_should_match_web_icon_names() {
    assert_eq!(ALERT_TRIANGLE_ICON_PATH, "icons/alert-triangle.svg");
    assert_eq!(CLOSE_ICON_PATH, "icons/x.svg");
    assert_eq!(CHECK_ICON_PATH, "icons/check.svg");
}
