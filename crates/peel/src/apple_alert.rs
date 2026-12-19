use crate::{Alert, Delivery};
use block2::{DynBlock, RcBlock};
use objc2::{
    define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, Bool, ProtocolObject},
    AnyThread,
};
use objc2_foundation::{NSBundle, NSDictionary, NSError, NSObject, NSObjectProtocol, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification,
    UNNotificationDefaultActionIdentifier, UNNotificationPresentationOptions,
    UNNotificationRequest, UNNotificationResponse, UNNotificationSound, UNUserNotificationCenter,
    UNUserNotificationCenterDelegate,
};
use std::{
    cell::RefCell,
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT: AtomicU64 = AtomicU64::new(0);
const TARGET: &str = "peel-target";

type Activate = Box<dyn Fn(String)>;

thread_local! {
    static ACTIVATE: RefCell<Option<Activate>> = const { RefCell::new(None) };
    static DELEGATE: RefCell<Option<Retained<Delegate>>> = const { RefCell::new(None) };
}

define_class!(
    // SAFETY: The delegate holds no state, so the notification center may call it on any thread.
    #[unsafe(super(NSObject))]
    #[name = "PeelAlertDelegate"]
    struct Delegate;

    // SAFETY: NSObject implements the base protocol.
    unsafe impl NSObjectProtocol for Delegate {}

    // SAFETY: Each method calls its completion handler exactly once and
    // reads only the objects the notification center passes in.
    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn present(
            &self,
            _: &UNUserNotificationCenter,
            notification: &UNNotification,
            done: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            done.call((presentation(notification),));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn respond(
            &self,
            _: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            done: &DynBlock<dyn Fn()>,
        ) {
            if let Some(target) = clicked(response) {
                dispatch2::DispatchQueue::main().exec_async(move || activate(target));
            }
            done.call(());
        }
    }
);

fn bundled() -> bool {
    let bundle = NSBundle::mainBundle();
    bundle.bundleIdentifier().is_some() && bundle.bundlePath().to_string().ends_with(".app")
}

fn presentation(notification: &UNNotification) -> UNNotificationPresentationOptions {
    let content = notification.request().content();
    let mut options = UNNotificationPresentationOptions::empty();
    if content.sound().is_some() {
        options |= UNNotificationPresentationOptions::Sound;
    }
    if content.title().length() > 0 {
        options |=
            UNNotificationPresentationOptions::Banner | UNNotificationPresentationOptions::List;
    }
    options
}

fn clicked(response: &UNNotificationResponse) -> Option<String> {
    // SAFETY: The framework owns this immutable identifier for the process lifetime.
    let default = unsafe { UNNotificationDefaultActionIdentifier };
    if !response.actionIdentifier().isEqualToString(default) {
        return None;
    }
    let info = response.notification().request().content().userInfo();
    let key = NSString::from_str(TARGET);
    let key: &AnyObject = &key;
    let value = info.objectForKey(key)?;
    value
        .downcast::<NSString>()
        .ok()
        .map(|target| target.to_string())
}

fn activate(target: String) {
    ACTIVATE.with_borrow(|activate| {
        if let Some(activate) = activate {
            activate(target);
        }
    });
}

pub(crate) fn listen(activate: impl Fn(String) + 'static) {
    ACTIVATE.replace(Some(Box::new(activate)));
    if !bundled() {
        return;
    }
    // SAFETY: The class has no instance variables and inherits NSObject's initializer.
    let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(), init] };
    UNUserNotificationCenter::currentNotificationCenter()
        .setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    DELEGATE.replace(Some(delegate));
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
    if !bundled() || (!alert.banner && cfg!(target_os = "macos")) {
        return sound_only(alert);
    }
    let content = UNMutableNotificationContent::new();
    if alert.banner {
        content.setTitle(&NSString::from_str(&alert.title));
        content.setBody(&NSString::from_str(&alert.body));
        if let Some(target) = &alert.target {
            let key = NSString::from_str(TARGET);
            let value = NSString::from_str(target);
            let info = NSDictionary::from_slices(&[&*key], &[&*value]);
            // SAFETY: Strings are property-list values, as the user info dictionary requires.
            unsafe { content.setUserInfo(info.cast_unchecked()) };
        }
    }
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
    if alert.banner {
        Delivery::Banner
    } else {
        Delivery::Sound
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    #[test]
    fn unbundled_builds_route_clicks_to_the_listener_and_skip_silent_banners() {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let log = seen.clone();
        listen(move |target| log.borrow_mut().push(target));
        assert!(DELEGATE.with_borrow(Option::is_none));
        activate("thread-1".into());
        assert_eq!(*seen.borrow(), ["thread-1"]);
        let silent = Alert {
            title: "Thread completed".into(),
            body: "Fix the build".into(),
            banner: true,
            sound: false,
            target: Some("thread-1".into()),
        };
        assert_eq!(post(&silent), Delivery::Unsupported);
        ACTIVATE.take();
        activate("thread-2".into());
        assert_eq!(seen.borrow().len(), 1);
    }
}
