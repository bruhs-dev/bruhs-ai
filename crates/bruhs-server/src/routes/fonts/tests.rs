use super::*;
use axum::body::to_bytes;

#[tokio::test]
async fn serves_each_page_font_as_woff2_and_nothing_else() {
    for (name, _) in FONTS {
        let response = font(Path(name.to_owned())).await;
        assert_eq!(response.status(), StatusCode::OK, "{name}");
        assert_eq!(response.headers()[header::CONTENT_TYPE], "font/woff2");
        assert!(response.headers()[header::CACHE_CONTROL]
            .to_str()
            .unwrap()
            .contains("immutable"));
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        assert!(body.starts_with(b"wOF2"), "{name}");
    }
    for name in [
        "MonaspaceRadonVariable.woff2",
        "../Cargo.toml",
        "",
        "monaspaceneonvariable.woff2",
    ] {
        let response = font(Path(name.to_owned())).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{name}");
    }
}

/// Every font a page names is one this route serves.
#[test]
fn pages_name_only_served_fonts() {
    for page in [
        include_str!("../workbench.html"),
        include_str!("../coordination/remote.html"),
    ] {
        let named: Vec<_> = page
            .split("url(/fonts/")
            .skip(1)
            .filter_map(|rest| rest.split(')').next())
            .collect();
        assert_eq!(named.len(), FONTS.len());
        for name in named {
            assert!(FONTS.iter().any(|(file, _)| *file == name), "{name}");
        }
    }
}
