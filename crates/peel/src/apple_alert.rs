use crate::{Alert, Delivery};
use block2::RcBlock;
use objc2::runtime::Bool;
use objc2_foundation::{NSBundle, NSError, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotificationRequest,
    UNNotificationSound, UNUserNotificationCenter,
};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);

fn bundled() -> bool {
    let bundle = NSBundle::mainBundle();
    bundle.bundleIdentifier().is_some() && bundle.bundlePath().to_string().ends_with(".app")
}

#[cfg(target_os = "macos")]
fn beep() -> bool {
    objc2_app_kit::NSBeep();
    true
}

#[cfg(not(target_os = "macos"))]
fn beep() -> bool {
    false
}

fn sound_only(alert: &Alert) -> Delivery {
    if alert.sound && beep() {
        Delivery::Sound
    } else {
        Delivery::Unsupported
    }
}

pub(crate) fn post(alert: &Alert) -> Delivery {
    if !alert.banner || !bundled() {
        return sound_only(alert);
    }
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(&alert.title));
    content.setBody(&NSString::from_str(&alert.body));
    if alert.sound {
        content.setSound(Some(&UNNotificationSound::defaultSound()));
    }
    let id = NSString::from_str(&format!("peel-{}", NEXT.fetch_add(1, Ordering::Relaxed)));
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(&id, &content, None);
    let center = UNUserNotificationCenter::currentNotificationCenter();
    let sound = alert.sound;
    let target = center.clone();
    let answer = RcBlock::new(move |granted: Bool, _: *mut NSError| {
        if granted.as_bool() {
            target.addNotificationRequest_withCompletionHandler(&request, None);
        } else if sound {
            dispatch2::DispatchQueue::main().exec_async(|| {
                beep();
            });
        }
    });
    center.requestAuthorizationWithOptions_completionHandler(
        UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
        &answer,
    );
    Delivery::Banner
}
