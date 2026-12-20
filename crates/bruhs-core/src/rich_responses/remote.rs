//! User-triggered downloads use a resolver that passes only public addresses
//! to the connector, including every redirect. No check/connect DNS race.
use super::{private_directory, RichError, RichStore};
use crate::net::public_ip;
use bruhs_models::logic::attachments::{file_extension, safe_upload_filename, MAX_FILE_BYTES};
use futures_core::Stream;
use std::{
    net::{IpAddr, SocketAddr},
    sync::{Arc, OnceLock},
};
use tokio::io::AsyncWriteExt;

struct PublicResolver;
impl reqwest::dns::Resolve for PublicResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let name = name.as_str().to_owned();
        Box::pin(async move {
            let addresses: Vec<SocketAddr> =
                tokio::net::lookup_host((name.as_str(), 0)).await?.collect();
            if addresses.is_empty() || addresses.iter().any(|address| !public_ip(address.ip())) {
                return Err(std::io::Error::other(
                    "Downloads cannot reach private, local, or reserved addresses.",
                )
                .into());
            }
            Ok(Box::new(addresses.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

pub(crate) fn validate_url(url: &url::Url) -> Result<(), RichError> {
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.host().is_none()
    {
        return Err(RichError::Invalid(
            "Downloads require an HTTP(S) URL without embedded credentials.".into(),
        ));
    }
    match url.host() {
        Some(url::Host::Ipv4(ip)) if !public_ip(IpAddr::V4(ip)) => {
            return Err(RichError::Invalid(
                "Use the scoped media route for local files, not the external download route."
                    .into(),
            ))
        }
        Some(url::Host::Ipv6(ip)) if !public_ip(IpAddr::V6(ip)) => {
            return Err(RichError::Invalid(
                "External downloads cannot target local addresses.".into(),
            ))
        }
        _ => {}
    }
    Ok(())
}

pub(crate) fn client() -> Result<&'static reqwest::Client, RichError> {
    static CLIENT: OnceLock<Result<reqwest::Client, String>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            crate::http_client::builder()
                .no_proxy()
                // Match the existing native API request budget for connection
                // and stalled reads, without timing out an active transfer.
                .connect_timeout(std::time::Duration::from_secs(20))
                .read_timeout(std::time::Duration::from_secs(20))
                .dns_resolver(Arc::new(PublicResolver))
                .redirect(reqwest::redirect::Policy::custom(|attempt| {
                    if validate_url(attempt.url()).is_err() {
                        attempt.error("Redirect targeted a local or unsupported address.")
                    } else {
                        reqwest::redirect::Policy::default().redirect(attempt)
                    }
                }))
                .build()
                .map_err(|error| error.to_string())
        })
        .as_ref()
        .map_err(|message| RichError::Invalid(format!("Could not initialize downloads: {message}")))
}

pub async fn download(store: &RichStore, raw: &str) -> Result<super::CapturedMedia, RichError> {
    download_with_limit(store, raw, MAX_FILE_BYTES).await
}

fn check_length(bytes: u64, limit: u64) -> Result<(), RichError> {
    if bytes > MAX_FILE_BYTES {
        return Err(RichError::Invalid(
            "External media exceeds the 50 MiB attachment budget.".into(),
        ));
    }
    if bytes > limit {
        return Err(RichError::Invalid(
            "External media exceeds the preview size limit.".into(),
        ));
    }
    Ok(())
}

/// Apply a caller's smaller byte budget to both declared and streamed lengths.
pub async fn download_with_limit(
    store: &RichStore,
    raw: &str,
    limit: u64,
) -> Result<super::CapturedMedia, RichError> {
    let url = url::Url::parse(raw)
        .map_err(|error| RichError::Invalid(format!("Invalid download URL: {error}")))?;
    validate_url(&url)?;
    let response = client()?
        .get(url.clone())
        .send()
        .await
        .map_err(|error| RichError::Invalid(format!("Media download failed: {error}")))?
        .error_for_status()
        .map_err(|error| RichError::Invalid(format!("Media download failed: {error}")))?;
    if let Some(length) = response.content_length() {
        check_length(length, limit)?;
    }
    let mime = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("");
    let source_ext = file_extension(url.path());
    let suffix = match mime {
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/svg+xml" => "svg",
        "image/avif" => "avif",
        "video/mp4" => "mp4",
        "video/webm" => "webm",
        "audio/mpeg" => "mp3",
        "audio/wav" | "audio/x-wav" => "wav",
        "audio/ogg" => "ogg",
        "audio/mp4" => "m4a",
        "application/pdf" => "pdf",
        "text/vtt" => "vtt",
        _ => source_ext
            .as_deref()
            .filter(|ext| {
                matches!(
                    *ext,
                    "png"
                        | "jpg"
                        | "jpeg"
                        | "gif"
                        | "webp"
                        | "svg"
                        | "mp4"
                        | "webm"
                        | "mp3"
                        | "wav"
                        | "m4a"
                        | "pdf"
                        | "vtt"
                )
            })
            .unwrap_or(""),
    }
    .to_owned();
    if suffix.is_empty() {
        return Err(RichError::Invalid(
            "The remote response is not a supported media type.".into(),
        ));
    }
    let store = store.clone();
    let media = store.media.clone();
    let temp = tokio::task::spawn_blocking(move || {
        private_directory(&media)?;
        bruhs_os::temp::Builder::new()
            .prefix("download-")
            .suffix(&format!(".{suffix}"))
            .tempfile_in(media)
    })
    .await
    .map_err(|e| RichError::Invalid(e.to_string()))??;
    let mut file = tokio::fs::File::from_std(temp.reopen()?);
    let mut bytes = 0_u64;
    let stream = response.bytes_stream();
    tokio::pin!(stream);
    while let Some(chunk) = std::future::poll_fn(|cx| Stream::poll_next(stream.as_mut(), cx)).await
    {
        let chunk = chunk
            .map_err(|e| RichError::Invalid(format!("Media download was interrupted: {e}")))?;
        bytes = bytes.saturating_add(
            u64::try_from(chunk.len()).map_err(|e| RichError::Invalid(e.to_string()))?,
        );
        check_length(bytes, limit)?;
        file.write_all(&chunk).await?;
    }
    file.sync_all().await?;
    drop(file);
    tokio::task::spawn_blocking(move || store.capture(&temp.path().to_string_lossy(), None))
        .await
        .map_err(|e| RichError::Invalid(e.to_string()))?
}

pub fn download_name(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|url| {
            url.path_segments()
                .and_then(Iterator::last)
                .map(safe_upload_filename)
        })
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "media".into())
}

#[cfg(test)]
mod tests;
