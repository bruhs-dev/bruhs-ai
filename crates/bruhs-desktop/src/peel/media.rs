use bruhs_core::rich_responses::{remote, RichStore};
use bruhs_models::logic::{
    attachments::{kind_for_name, FileKind, EMPTY_FILE, FILE_TOO_LARGE, MAX_FILE_BYTES},
    rich_response::{media_is_remote, validate_media_source, MediaKind},
};
use bruhs_peel::MediaHost;
use std::{fs, io::Read, path::Path};

const IMAGE_LIMIT: u64 = 32 * 1024 * 1024;
const CAPTION_LIMIT: u64 = 1024 * 1024;
const NOT_WEBVTT: &str = "Captions must be a WebVTT (.vtt) file.";
const CAPTIONS_TOO_LARGE: &str = "Captions cannot exceed 1 MiB.";
const NOT_IMAGE: &str = "This media is not an image.";
const IMAGE_TOO_LARGE: &str = "This image is too large to show inline.";
const INVALID_PATH: &str = "This media path is invalid.";

pub(super) struct Host(pub(super) tokio::runtime::Handle);

#[derive(Clone, Copy, PartialEq, Eq)]
enum AssetKind {
    Media(MediaKind),
    Captions,
}

impl From<MediaKind> for AssetKind {
    fn from(kind: MediaKind) -> Self {
        Self::Media(kind)
    }
}

impl MediaHost for Host {
    fn image(&self, src: &str, project: Option<&str>) -> Result<Vec<u8>, String> {
        self.media(src, project, MediaKind::Image)
    }

    fn external_image(&self, src: &str) -> Result<Vec<u8>, String> {
        self.external_media(src, MediaKind::Image)
    }

    fn media(&self, src: &str, project: Option<&str>, kind: MediaKind) -> Result<Vec<u8>, String> {
        local_asset(src, project, kind.into())
    }

    fn external_media(&self, src: &str, kind: MediaKind) -> Result<Vec<u8>, String> {
        self.external_asset(src, kind.into())
    }

    fn captions(&self, src: &str, project: Option<&str>) -> Result<Vec<u8>, String> {
        if media_is_remote(src) {
            validate_media_source(src)?;
            self.external_asset(src, AssetKind::Captions)
        } else {
            local_asset(src, project, AssetKind::Captions)
        }
    }
}

impl Host {
    fn external_asset(&self, src: &str, kind: AssetKind) -> Result<Vec<u8>, String> {
        let url = src.strip_prefix("//").map(|host| format!("https://{host}"));
        let url = url.as_deref().unwrap_or(src);
        if kind == AssetKind::Captions {
            let source = reqwest::Url::parse(url).map_err(|_| INVALID_PATH)?;
            check_kind(source.path(), kind)?;
        }
        let directory = bruhs_os::temp::tempdir().map_err(|error| error.to_string())?;
        let store = RichStore::at(directory.path());
        let limit = match kind {
            AssetKind::Captions => CAPTION_LIMIT,
            AssetKind::Media(MediaKind::Image) => IMAGE_LIMIT,
            AssetKind::Media(_) => MAX_FILE_BYTES,
        };
        let asset = self
            .0
            .block_on(remote::download_with_limit(&store, url, limit))
            .map_err(|_| match kind {
                AssetKind::Media(MediaKind::Image) => "Could not load this external image.",
                AssetKind::Captions => "Could not load these external captions.",
                _ => "Could not load this external media.",
            })?;
        read_media(&asset.src, kind)
    }
}

fn local_asset(src: &str, project: Option<&str>, kind: AssetKind) -> Result<Vec<u8>, String> {
    let store = RichStore::open_default().map_err(|error| error.to_string())?;
    media_at(&store, src, project, kind)
}

fn check_kind(path: &str, kind: AssetKind) -> Result<(), &'static str> {
    let AssetKind::Media(kind) = kind else {
        return Path::new(path)
            .extension()
            .filter(|ext| ext.eq_ignore_ascii_case("vtt"))
            .map(|_| ())
            .ok_or(NOT_WEBVTT);
    };
    let (expected, message) = match kind {
        MediaKind::Image => (FileKind::Image, NOT_IMAGE),
        MediaKind::Video => (FileKind::Video, "This media is not a video."),
        MediaKind::Audio => (FileKind::Audio, "This media is not an audio file."),
        MediaKind::Pdf => (FileKind::Pdf, "This media is not a PDF."),
    };
    if kind_for_name(path) != expected {
        return Err(message);
    }
    Ok(())
}

fn check_file(metadata: &fs::Metadata, kind: AssetKind) -> Result<(), &'static str> {
    if !metadata.is_file() {
        return Err("This media path is not a file.");
    }
    if metadata.len() == 0 {
        return Err(EMPTY_FILE);
    }
    if kind == AssetKind::Captions && metadata.len() > CAPTION_LIMIT {
        return Err(CAPTIONS_TOO_LARGE);
    }
    if kind == AssetKind::Media(MediaKind::Image) && metadata.len() > IMAGE_LIMIT {
        return Err(IMAGE_TOO_LARGE);
    }
    if metadata.len() > MAX_FILE_BYTES {
        return Err(FILE_TOO_LARGE);
    }
    Ok(())
}

fn local_path(src: &str) -> Result<String, &'static str> {
    validate_media_source(src)?;
    if media_is_remote(src) {
        return Err("External media requires an explicit download.");
    }
    let mut input = src.strip_prefix("file://").unwrap_or(src).as_bytes();
    let mut decoded = Vec::with_capacity(input.len());
    while let [first, rest @ ..] = input {
        if let [b'%', hi, lo, tail @ ..] = input {
            if let (Some(a), Some(b)) = (char::from(*hi).to_digit(16), char::from(*lo).to_digit(16))
            {
                decoded.push(u8::try_from(a * 16 + b).map_err(|_| INVALID_PATH)?);
                input = tail;
                continue;
            }
        }
        decoded.push(*first);
        input = rest;
    }
    let path = String::from_utf8(decoded).map_err(|_| INVALID_PATH)?;
    validate_media_source(&path)?;
    if media_is_remote(&path) {
        return Err(INVALID_PATH);
    }
    Ok(path)
}

fn media_at(
    store: &RichStore,
    src: &str,
    project: Option<&str>,
    kind: impl Into<AssetKind>,
) -> Result<Vec<u8>, String> {
    let kind = kind.into();
    let path = local_path(src)?;
    check_kind(&path, kind)?;
    let raw = Path::new(&path);
    let input = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        let root = project
            .filter(|p| !p.is_empty())
            .ok_or("Open a project to capture relative media.")?;
        Path::new(root).join(raw)
    };
    match input.canonicalize() {
        Ok(target) => {
            check_kind(&target.to_string_lossy(), kind)?;
            check_file(&target.metadata().map_err(|error| error.to_string())?, kind)?;
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.to_string()),
    }
    let asset = store
        .capture(src, project)
        .map_err(|error| error.to_string())?;
    read_media(&asset.src, kind)
}

fn read_media(path: &str, kind: impl Into<AssetKind>) -> Result<Vec<u8>, String> {
    let kind = kind.into();
    check_kind(path, kind)?;
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(path).map_err(|error| error.to_string())?;
    let metadata = file.metadata().map_err(|error| error.to_string())?;
    check_file(&metadata, kind)?;
    let size = usize::try_from(metadata.len()).map_err(|_| FILE_TOO_LARGE)?;
    let mut bytes = Vec::with_capacity(size + 1);
    file.take(metadata.len() + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() != size {
        return Err("This media changed while it was being read.".into());
    }
    if kind == AssetKind::Captions {
        let text = std::str::from_utf8(&bytes).map_err(|_| NOT_WEBVTT)?;
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let rest = text.strip_prefix("WEBVTT").ok_or(NOT_WEBVTT)?;
        if !rest.is_empty() && !rest.starts_with([' ', '\t', '\r', '\n']) {
            return Err(NOT_WEBVTT.into());
        }
    }
    Ok(bytes)
}

#[cfg(test)]
#[path = "media/external_tests.rs"]
mod external_tests;

#[cfg(test)]
#[path = "media/tests.rs"]
mod tests;
