use super::{chat, open_browser, Arc, Handle};
use bruhs_desktop::notices::Catalog;

pub(super) fn web_link(raw: &str) -> Option<String> {
    let url = reqwest::Url::parse(raw).ok()?;
    (matches!(url.scheme(), "https" | "http")
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && !raw.chars().any(char::is_control))
    .then(|| url.into())
}

fn components() -> Result<Vec<chat::Component>, String> {
    let catalog = Catalog::load()?;
    Ok(catalog
        .entries
        .into_iter()
        .map(|entry| {
            let license = entry.license_label();
            chat::Component {
                name: entry.name,
                version: entry.version,
                bundle: entry.bundle,
                license,
                source: entry.source.as_deref().and_then(web_link),
                texts: entry
                    .notices
                    .iter()
                    .map(|notice| catalog.texts[notice.text].clone())
                    .collect(),
            }
        })
        .collect())
}

pub(super) fn service(runtime: Handle) -> chat::About {
    chat::About {
        version: super::launcher::version(),
        load: components,
        open: Arc::new(move |raw| {
            let Some(link) = web_link(raw) else {
                return false;
            };
            runtime.block_on(open_browser(&link))
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn license_links_are_web_only() {
        for bad in [
            "file:///private/notes",
            "javascript:void(0)",
            "data:,example",
            "https://user@host.test/",
            "https://bad.test/\n",
            "--help",
        ] {
            assert_eq!(web_link(bad), None);
        }
        assert_eq!(
            web_link("https://example.invalid/author/app").as_deref(),
            Some("https://example.invalid/author/app")
        );
    }

    #[test]
    fn packaged_license_texts_reach_peel_unchanged() {
        let list = components().unwrap();
        let font = list
            .iter()
            .find(|item| item.name.to_lowercase().contains("mona") && item.license.contains("OFL"))
            .unwrap();
        assert!(font
            .texts
            .iter()
            .any(|text| &**text == include_str!("../../assets/fonts/LICENSE")));
        assert!(list
            .iter()
            .any(|item| item.name == "serde" && item.source.is_some()));
    }
}
