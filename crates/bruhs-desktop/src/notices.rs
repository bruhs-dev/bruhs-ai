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
mod tests;
