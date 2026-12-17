//! Platform services used by the native companion.
pub struct DeviceStore;
#[cfg(target_vendor = "apple")]
mod apple;
#[cfg(not(target_vendor = "apple"))]
mod unsupported {
    use super::DeviceStore;
    use bruhs_mobile_client::{vault::SecretStore, ClientResult, Failure, FailureKind};
    fn unavailable() -> Failure {
        Failure::new(
            FailureKind::Storage,
            "Secure storage is unavailable on this device.",
        )
    }
    impl SecretStore for DeviceStore {
        fn get(&self, _: &str) -> ClientResult<Option<Vec<u8>>> {
            Err(unavailable())
        }
        fn set(&self, _: &str, _: &[u8]) -> ClientResult<()> {
            Err(unavailable())
        }
        fn remove(&self, _: &str) -> ClientResult<()> {
            Err(unavailable())
        }
    }
}

#[derive(Clone, Copy)]
pub enum Picker {
    Document,
    Photo,
}
pub struct PickedFile {
    pub name: String,
    pub bytes: Vec<u8>,
}

#[cfg(target_os = "ios")]
mod picker;
#[cfg(target_os = "ios")]
pub use picker::{
    enter_pairing_link, pick_file, scan_pairing_code, start_pairing_input, text_scale,
    PairingInput, PendingPairing,
};
#[cfg(not(target_os = "ios"))]
pub fn text_scale() -> f32 {
    1.0
}
#[cfg(not(target_os = "ios"))]
pub async fn pick_file(_: Picker) -> bruhs_mobile_client::ClientResult<Option<PickedFile>> {
    Err(bruhs_mobile_client::Failure::new(
        bruhs_mobile_client::FailureKind::Invalid,
        "This device has no mobile picker.",
    ))
}
#[cfg(not(target_os = "ios"))]
pub async fn scan_pairing_code() -> bruhs_mobile_client::ClientResult<Option<String>> {
    Err(bruhs_mobile_client::Failure::new(
        bruhs_mobile_client::FailureKind::Invalid,
        "Camera scanning is unavailable on this device. Paste the pairing link.",
    ))
}

#[cfg(target_os = "ios")]
mod speech;
#[cfg(target_os = "ios")]
pub use speech::{authorize_dictation, Dictation};
#[cfg(not(target_os = "ios"))]
mod speech {
    use bruhs_mobile_client::{ClientResult, Failure, FailureKind};
    fn unavailable() -> Failure {
        Failure::new(
            FailureKind::Invalid,
            "Offline dictation is unavailable on this device.",
        )
    }
    pub struct Dictation;
    pub async fn authorize_dictation() -> ClientResult<()> {
        Err(unavailable())
    }
    impl Dictation {
        pub fn start() -> ClientResult<Self> {
            Err(unavailable())
        }
        pub async fn finish(self) -> ClientResult<String> {
            Err(unavailable())
        }
    }
}
#[cfg(not(target_os = "ios"))]
pub use speech::{authorize_dictation, Dictation};

/// Tactile feedback after a local selection succeeds.
pub fn selection_feedback() {
    #[cfg(target_os = "ios")]
    if let Some(main) = objc2::MainThreadMarker::new() {
        objc2_ui_kit::UISelectionFeedbackGenerator::new(main).selectionChanged();
    }
}

pub fn pairing_feedback() {
    #[cfg(target_os = "ios")]
    if let Some(main) = objc2::MainThreadMarker::new() {
        use objc2_ui_kit::{UINotificationFeedbackGenerator, UINotificationFeedbackType};
        UINotificationFeedbackGenerator::new(main)
            .notificationOccurred(UINotificationFeedbackType::Success);
    }
}

pub fn reduce_motion() -> bool {
    #[cfg(target_os = "ios")]
    return objc2_ui_kit::UIAccessibilityIsReduceMotionEnabled();
    #[cfg(not(target_os = "ios"))]
    true
}

/// Hand a tapped question link to iOS. Only absolute web URLs can leave
/// the app. Project files stay on the paired computer.
#[cfg(target_os = "ios")]
pub fn open_web_link(value: &str) -> bool {
    use objc2_foundation::{NSDictionary, NSString, NSURL};
    use objc2_ui_kit::UIApplication;

    let Some(main) = objc2::MainThreadMarker::new() else {
        return false;
    };
    let Some(url) = NSURL::URLWithString(&NSString::from_str(value)) else {
        return false;
    };
    if !url
        .scheme()
        .is_some_and(|s| matches!(s.to_string().as_str(), "https" | "http"))
        || url.host().is_none_or(|host| host.is_empty())
        || url.user().is_some()
        || url.password().is_some()
    {
        return false;
    }
    let app = UIApplication::sharedApplication(main);
    if !app.canOpenURL(&url) {
        return false;
    }
    // SAFETY: the empty dictionary contains no incorrectly typed options.
    unsafe { app.openURL_options_completionHandler(&url, &NSDictionary::new(), None) };
    true
}
