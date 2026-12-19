use objc2::{
    define_class, msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject},
    sel, AllocAnyThread,
};
use objc2_app_kit::NSView;
use objc2_foundation::{
    ns_string, NSArray, NSNotification, NSNotificationCenter, NSNumber, NSObject,
};

const VALUES: [f64; 5] = [1., 1., 0.45, 0.45, 1.];
const TIMES: [f64; 5] = [0., 0.4, 0.5, 0.9, 1.];
const PERIOD: f64 = 2.;

pub(super) fn apply(view: &NSView, pulse: bool) {
    let pulse = pulse && !reduce_motion();
    view.setWantsLayer(true);
    let Some(layer) = view.layer() else {
        return;
    };
    let key = ns_string!("peel-status-pulse");
    // SAFETY: CALayer answers animationForKey: with an optional animation.
    let running: Option<Retained<AnyObject>> = unsafe { msg_send![&layer, animationForKey: key] };
    match (pulse, running.is_some()) {
        (true, false) => {
            if let Some(animation) = animation() {
                // SAFETY: CALayer copies the animation it adds under the key.
                unsafe {
                    let _: () = msg_send![&layer, addAnimation: &*animation, forKey: key];
                }
            }
        }
        (false, true) => {
            // SAFETY: CALayer removes the animation stored under the key.
            unsafe {
                let _: () = msg_send![&layer, removeAnimationForKey: key];
            }
        }
        _ => {}
    }
}

fn animation() -> Option<Retained<AnyObject>> {
    let class = AnyClass::get(c"CAKeyframeAnimation")?;
    let numbers = |values: &[f64]| {
        let numbers: Vec<_> = values
            .iter()
            .map(|&value| NSNumber::new_f64(value))
            .collect();
        NSArray::from_retained_slice(&numbers)
    };
    // SAFETY: CAKeyframeAnimation creates an animation for a layer key path,
    // and each setter takes the type passed here.
    unsafe {
        let animation: Retained<AnyObject> =
            msg_send![class, animationWithKeyPath: ns_string!("opacity")];
        let _: () = msg_send![&animation, setValues: &*numbers(&VALUES)];
        let _: () = msg_send![&animation, setKeyTimes: &*numbers(&TIMES)];
        let _: () = msg_send![&animation, setDuration: PERIOD];
        let _: () = msg_send![&animation, setRepeatCount: f32::INFINITY];
        let _: () = msg_send![&animation, setRemovedOnCompletion: false];
        Some(animation)
    }
}

fn reduce_motion() -> bool {
    let Some(class) = AnyClass::get(c"NSWorkspace") else {
        return true;
    };
    // SAFETY: NSWorkspace's shared instance answers this accessibility
    // preference on the main thread.
    unsafe {
        let workspace: Retained<AnyObject> = msg_send![class, sharedWorkspace];
        msg_send![&workspace, accessibilityDisplayShouldReduceMotion]
    }
}

define_class!(
    // SAFETY: The observer holds no state. Its callback only queues an event
    // for the main thread, whichever thread posts the notification.
    #[unsafe(super=NSObject)]
    #[name="PeelMotionObserver"]
    struct Observer;

    impl Observer {
        #[unsafe(method(peelMotionChanged:))]
        fn changed(&self, _: &NSNotification) {
            dispatch2::DispatchQueue::main().exec_async(|| {
                crate::macos::send(crate::macos::Event::Motion);
            });
        }
    }
);

pub(in crate::macos) struct Motion {
    center: Retained<NSNotificationCenter>,
    observer: Retained<Observer>,
}

impl Drop for Motion {
    fn drop(&mut self) {
        // SAFETY: The observer was registered with this center by observe.
        unsafe { self.center.removeObserver(&self.observer) };
    }
}

pub(in crate::macos) fn observe() -> Option<Motion> {
    let class = AnyClass::get(c"NSWorkspace")?;
    // SAFETY: NSObject's initializer takes no arguments.
    let observer: Retained<Observer> = unsafe { msg_send![Observer::alloc(), init] };
    // SAFETY: NSWorkspace's shared instance owns the notification center that
    // posts its accessibility display changes. The observer implements the
    // selector and Motion unregisters it before releasing it.
    unsafe {
        let workspace: Retained<AnyObject> = msg_send![class, sharedWorkspace];
        let center: Retained<NSNotificationCenter> = msg_send![&workspace, notificationCenter];
        center.addObserver_selector_name_object(
            &observer,
            sel!(peelMotionChanged:),
            Some(ns_string!(
                "NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification"
            )),
            None,
        );
        Some(Motion { center, observer })
    }
}
