//! Cross-platform system-audio capture. macOS uses ScreenCaptureKit;
//! Linux and Windows are no-ops.

use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum CaptureError {
    #[error("Screen Recording permission not granted")]
    Permission,
    #[cfg_attr(
        target_os = "macos",
        expect(dead_code, reason = "constructed on non-macOS targets only")
    )]
    #[error("platform does not support system audio capture")]
    Unsupported,
    #[error("backend: {0}")]
    Backend(String),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("wav: {0}")]
    Hound(#[from] bruhs_models::logic::wav::WavError),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionStatus {
    Granted,
    NotDetermined,
    #[cfg_attr(
        target_os = "macos",
        expect(dead_code, reason = "constructed on non-macOS targets only")
    )]
    Unsupported,
}

pub trait SystemAudioRecorder: Send {
    fn stop(self: Box<Self>) -> Result<(), CaptureError>;

    /// Extract the video frame channel if this recorder was started with
    /// `video_ocr_enabled = true`. Default impl returns `None`.
    #[cfg(target_os = "macos")]
    fn take_video_frames(
        &mut self,
    ) -> Option<crate::video_ocr::FrameChannel<crate::video_ocr::SendPixelBuf>> {
        None
    }
}

/// Probe system-audio permission. Blocking: run it on a blocking thread
/// (`PermissionCache` does).
pub fn probe_permission() -> PermissionStatus {
    #[cfg(target_os = "macos")]
    {
        macos::permission_status()
    }
    #[cfg(not(target_os = "macos"))]
    {
        PermissionStatus::Unsupported
    }
}

/// `/status` answers from a cached permission probe. The probe can take
/// time in the OS, so it runs on a blocking thread,
/// at most once per [`PermissionCache::TTL`], and is abandoned after
/// [`PermissionCache::TIMEOUT`].
pub struct PermissionCache {
    probe: std::sync::Arc<dyn Fn() -> PermissionStatus + Send + Sync>,
    entry: tokio::sync::Mutex<Option<(tokio::time::Instant, PermissionStatus)>>,
}

impl PermissionCache {
    pub const TTL: std::time::Duration = std::time::Duration::from_secs(5);
    pub const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(4);

    pub fn new(probe: impl Fn() -> PermissionStatus + Send + Sync + 'static) -> Self {
        Self {
            probe: std::sync::Arc::new(probe),
            entry: tokio::sync::Mutex::new(None),
        }
    }

    /// The cached status, probing first if it is missing or stale.
    /// Concurrent callers share one probe.
    pub async fn status(&self) -> PermissionStatus {
        let mut entry = self.entry.lock().await;
        if let Some((probed_at, status)) = *entry {
            if probed_at.elapsed() < Self::TTL {
                return status;
            }
        }
        let probe = std::sync::Arc::clone(&self.probe);
        let status =
            match tokio::time::timeout(Self::TIMEOUT, tokio::task::spawn_blocking(move || probe()))
                .await
            {
                Ok(Ok(status)) => status,
                Ok(Err(error)) => {
                    tracing::warn!("permission probe failed: {error}");
                    PermissionStatus::NotDetermined
                }
                Err(_) => {
                    tracing::warn!("permission probe timed out");
                    PermissionStatus::NotDetermined
                }
            };
        *entry = Some((tokio::time::Instant::now(), status));
        status
    }
}

/// When `video_ocr_enabled` is `true` the recorder captures video frames at 2fps
/// in addition to audio and exposes them via `SystemAudioRecorder::take_video_frames`.
pub fn start_with_opts(
    out_path: &Path,
    video_ocr_enabled: bool,
) -> Result<Box<dyn SystemAudioRecorder>, CaptureError> {
    #[cfg(target_os = "macos")]
    {
        Ok(Box::new(macos::MacSystemRecorder::start(
            out_path,
            video_ocr_enabled,
        )?))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (out_path, video_ocr_enabled);
        Err(CaptureError::Unsupported)
    }
}

#[cfg(target_os = "macos")]
pub mod macos;

#[cfg(test)]
mod tests;
