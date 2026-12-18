use super::*;
use std::io::Write;
use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

#[test]
fn source_build_notices_are_searchable_without_a_packaged_app() {
    let catalog = Catalog::from_zip(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/assets/THIRD_PARTY_LICENSES.zip"
    )))
    .unwrap();
    let fonts = catalog
        .entries
        .iter()
        .find(|component| component.matches(&["ofl-1.1", "mona", "assets"]))
        .unwrap();
    assert!(!fonts.matches(&["monaspace", "rust"]));
    assert_eq!(
        catalog.texts[fonts.notices[0].text].as_ref(),
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/fonts/LICENSE"))
    );
    assert!(catalog
        .entries
        .iter()
        .any(|component| component.name == "serde"
            && component.version.is_some()
            && component.source.is_some()));
    assert!(catalog
        .entries
        .iter()
        .any(|component| component.matches(&["lucide", "isc", "assets"])));
    assert!(Catalog::from_zip(b"incomplete download").is_err());
}

fn archive(json: &str) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file(
        "notices.json",
        SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
    )
    .unwrap();
    zip.write_all(json.as_bytes()).unwrap();
    zip.finish().unwrap().into_inner()
}

#[test]
fn shared_text_and_repeated_licenses_preserve_archive_order() {
    let bytes = archive(
        r#"{
            "entries":[{"name":"Sample","bundle":"Assets","notices":[
                {"license":"MIT","text":0},
                {"license":"ISC","text":0},
                {"license":"MIT","text":1}
            ]}],
            "texts":["First","Second"]
        }"#,
    );
    let catalog = Catalog::from_zip(&bytes).unwrap();
    let item = &catalog.entries[0];
    assert_eq!(item.license_label(), "MIT / ISC");
    assert!(item.matches(&["sample", "assets", "isc"]));
    assert!(!item.matches(&["sample", "first"]));
    assert_eq!(catalog.texts[item.notices[2].text].as_ref(), "Second");
    assert!(item.version.is_none() && item.source.is_none());
}

#[test]
fn empty_notice_lists_and_missing_text_references_are_rejected() {
    for notices in [
        "[]",
        r#"[{"license":"MIT","text":1}]"#,
        r#"[{"license":"MIT","text":0},{"license":"ISC","text":2}]"#,
    ] {
        let json = format!(
            r#"{{"entries":[{{"name":"Sample","bundle":"Assets","notices":{notices}}}],"texts":["Present"]}}"#
        );
        assert!(Catalog::from_zip(&archive(&json)).is_err());
    }
}

#[test]
fn declared_and_actual_expanded_sizes_must_match_within_the_limit() {
    let json = br#"{"entries":[],"texts":[]} "#;
    let len = json.len() as u64;
    assert!(Catalog::decode(&json[..], len).is_ok());
    assert!(Catalog::decode(&json[..], len - 1).is_err());
    assert!(Catalog::decode(&json[..], len + 1).is_err());
    assert_eq!(
        Catalog::decode(io::empty(), LIMIT + 1).err().as_deref(),
        Some("The notice catalog is too large.")
    );
}
