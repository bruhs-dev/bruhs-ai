//! Offline third-party notices shared by both desktop clients.
use serde::Deserialize;
use std::{
    fs::File,
    io::{self, BufReader, Cursor, Read, Seek},
    sync::Arc,
};

const LIMIT: u64 = 32 * 1024 * 1024;

#[derive(Deserialize)]
pub struct Catalog {
    pub entries: Vec<Component>,
    pub texts: Vec<Arc<str>>,
}

#[derive(Deserialize)]
pub struct Component {
    pub name: String,
    pub version: Option<String>,
    pub bundle: String,
    pub source: Option<String>,
    pub notices: Vec<Notice>,
}

#[derive(Deserialize)]
pub struct Notice {
    pub license: String,
    pub text: usize,
}

impl Catalog {
    /// Read the packaged notices or use the embedded source-build archive.
    pub fn load() -> Result<Self, String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let dir = exe
            .parent()
            .ok_or("The application directory is unavailable.")?;
        let filename = "THIRD_PARTY_LICENSES.zip";
        for path in [dir.join("../Resources").join(filename), dir.join(filename)] {
            match File::open(path) {
                Ok(file) => return Self::from_archive(BufReader::new(file)),
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                Err(e) => return Err(e.to_string()),
            }
        }
        Self::from_zip(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/assets/THIRD_PARTY_LICENSES.zip"
        )))
    }

    /// Decode an offline archive and validate each reference to shared notice text.
    pub fn from_zip(bytes: &[u8]) -> Result<Self, String> {
        Self::from_archive(Cursor::new(bytes))
    }

    fn from_archive(reader: impl Read + Seek) -> Result<Self, String> {
        let mut archive = zip::ZipArchive::new(reader).map_err(|e| e.to_string())?;
        let file = archive.by_name("notices.json").map_err(|e| e.to_string())?;
        let size = file.size();
        Self::decode(file, size)
    }

    fn decode(file: impl Read, size: u64) -> Result<Self, String> {
        if size > LIMIT {
            return Err("The notice catalog is too large.".into());
        }
        let mut json = Vec::new();
        file.take(size + 1)
            .read_to_end(&mut json)
            .map_err(|e| e.to_string())?;
        if json.len() as u64 != size {
            return Err("The notice catalog has an invalid expanded size.".into());
        }
        let catalog: Self = serde_json::from_slice(&json).map_err(|e| e.to_string())?;
        if catalog.entries.iter().any(|c| {
            c.notices.is_empty() || c.notices.iter().any(|n| n.text >= catalog.texts.len())
        }) {
            return Err("The notice catalog contains an invalid text reference.".into());
        }
        Ok(catalog)
    }
}

impl Component {
    /// Match every lowercase search term against the displayed metadata.
    pub fn matches(&self, words: &[&str]) -> bool {
        if words.is_empty() {
            return true;
        }
        let fields = format!(
            "{} {} {} {}",
            self.name,
            self.version.as_deref().unwrap_or(""),
            self.bundle,
            self.license_label()
        )
        .to_lowercase();
        words.iter().all(|word| fields.contains(word))
    }

    /// List each license once, in the order it appears in this build.
    pub fn license_label(&self) -> String {
        let mut labels = Vec::new();
        for n in &self.notices {
            if !labels.contains(&n.license.as_str()) {
                labels.push(n.license.as_str());
            }
        }
        labels.join(" / ")
    }
}

#[cfg(test)]
mod tests {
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
}
