use block2::RcBlock;
use objc2::{class, msg_send, rc::Retained, runtime::AnyObject, sel, AnyThread, Message};
use objc2_app_kit::{
    NSBitmapImageRep, NSColorSpace, NSCompositingOperation, NSGraphicsContext, NSView, NSWindow,
};
use objc2_core_graphics::{kCGColorSpaceSRGB, CGImage};
use objc2_foundation::{NSArray, NSError, NSInteger, NSRect, NSSize, NSString};
use objc2_quartz_core::{CAAnimation, CALayer, CATransaction};
use std::{
    cell::{Cell, RefCell},
    sync::mpsc,
    time::{Duration, Instant},
};

#[link(name = "ScreenCaptureKit", kind = "framework")]
extern "C" {}

const TWO_FRAMES: Duration = Duration::from_millis(40);
const MENU_FADE: Duration = Duration::from_millis(250);
const REPLY: Duration = Duration::from_secs(10);
const SETTLE: Duration = Duration::from_secs(5);

type Reply<T> = Result<T, String>;

struct Handed<T>(Retained<T>);
// SAFETY: ScreenCaptureKit hands over an object that nothing changes afterward, and only
// the waiting main thread uses it.
unsafe impl<T> Send for Handed<T> {}

pub(super) fn requested() -> bool {
    std::env::var_os("PEEL_CAPTURE_WINDOW").is_some_and(|value| value == "1")
}

fn reason(error: *mut NSError) -> String {
    // SAFETY: ScreenCaptureKit passes nil or an error that lives through the callback.
    unsafe { error.as_ref() }.map_or_else(
        || "no result and no reason".into(),
        |error| error.localizedDescription().to_string(),
    )
}

fn wait<T>(replies: &mpsc::Receiver<Reply<Handed<T>>>) -> Reply<Retained<T>> {
    replies
        .recv_timeout(REPLY)
        .map_err(|_| "ScreenCaptureKit did not answer".to_owned())?
        .map(|handed| handed.0)
}

thread_local! {
    static CAMERA: RefCell<Option<Camera>> = const { RefCell::new(None) };
    static TIMED_SCENE: Cell<bool> = const { Cell::new(false) };
}

struct Camera {
    window: NSInteger,
    pixels: NSSize,
    filter: Retained<AnyObject>,
    options: Retained<AnyObject>,
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "A window's pixel size is a small positive whole number"
)]
fn whole(pixels: f64) -> usize {
    pixels as usize
}

impl Camera {
    fn new(window: &NSWindow, pixels: NSSize) -> Reply<Self> {
        let shareable = class!(SCShareableContent);
        let method = sel!(getCurrentProcessShareableContentWithCompletionHandler:);
        // SAFETY: Every class answers this NSObject query.
        let available: bool = unsafe { msg_send![shareable, respondsToSelector: method] };
        if !available {
            return Err("it needs macOS 14.4".into());
        }
        let (send, replies) = mpsc::channel();
        let done = RcBlock::new(move |content: *mut AnyObject, error: *mut NSError| {
            // SAFETY: The callback owns nothing. Retain the content that outlives it.
            let content = unsafe { Retained::retain(content) };
            let _ = send.send(content.map(Handed).ok_or_else(|| reason(error)));
        });
        // SAFETY: The block takes the content and error that this method documents.
        let () = unsafe {
            msg_send![shareable, getCurrentProcessShareableContentWithCompletionHandler: &*done]
        };
        let content = wait(&replies)?;
        let number = window.windowNumber();
        // SAFETY: These selectors and their types come from ScreenCaptureKit's headers, and
        // the configuration retains the color space name.
        unsafe {
            let windows: Retained<NSArray<AnyObject>> = msg_send![&content, windows];
            let shared = windows
                .to_vec()
                .into_iter()
                .find(|shared| {
                    let id: u32 = msg_send![&**shared, windowID];
                    NSInteger::try_from(id) == Ok(number)
                })
                .ok_or("the window is not on screen")?;
            let filter: Retained<AnyObject> = msg_send![
                msg_send![class!(SCContentFilter), alloc],
                initWithDesktopIndependentWindow: &*shared
            ];
            let options: Retained<AnyObject> = msg_send![class!(SCStreamConfiguration), new];
            let () = msg_send![&options, setWidth: whole(pixels.width)];
            let () = msg_send![&options, setHeight: whole(pixels.height)];
            let () = msg_send![&options, setShowsCursor: false];
            let () = msg_send![&options, setIgnoreShadowsSingleWindow: true];
            let () = msg_send![&options, setIncludeChildWindows: false];
            let () = msg_send![&options, setCaptureResolution: 1 as NSInteger];
            let () = msg_send![&options, setColorSpaceName: kCGColorSpaceSRGB];
            Ok(Self {
                window: number,
                pixels,
                filter,
                options,
            })
        }
    }

    fn shoot(&self) -> Reply<Retained<NSBitmapImageRep>> {
        let (send, replies) = mpsc::channel();
        let done = RcBlock::new(move |image: *mut CGImage, error: *mut NSError| {
            // SAFETY: The image is nil or lives through the callback, and the bitmap retains it.
            let image = unsafe { image.as_ref() }.map(|image| {
                Handed(NSBitmapImageRep::initWithCGImage(
                    NSBitmapImageRep::alloc(),
                    image,
                ))
            });
            let _ = send.send(image.ok_or_else(|| reason(error)));
        });
        // SAFETY: The block takes the image and error that this method documents.
        let () = unsafe {
            msg_send![
                class!(SCScreenshotManager),
                captureImageWithFilter: &*self.filter,
                configuration: &*self.options,
                completionHandler: &*done
            ]
        };
        wait(&replies)
    }
}

fn bytes(image: &NSBitmapImageRep) -> &[u8] {
    let length = image.bytesPerRow() * image.pixelsHigh();
    // SAFETY: An interleaved bitmap owns this many initialized bytes.
    unsafe { std::slice::from_raw_parts(image.bitmapData(), length.unsigned_abs()) }
}

struct HiddenWindowFrame(Vec<Retained<NSView>>);

impl HiddenWindowFrame {
    fn hide(content: &NSView) -> Self {
        // SAFETY: The attached content view keeps its superview alive during this call.
        let frame = unsafe { content.superview() }.expect("window frame");
        let shown: Vec<_> = frame
            .subviews()
            .to_vec()
            .into_iter()
            .filter(|view| &**view != content && !view.isHidden())
            .collect();
        for view in &shown {
            view.setHidden(true);
        }
        Self(shown)
    }
}

impl Drop for HiddenWindowFrame {
    fn drop(&mut self) {
        for view in &self.0 {
            view.setHidden(false);
        }
    }
}

type Held = Vec<(Retained<CALayer>, Retained<NSString>, Retained<CAAnimation>)>;

struct PausedAnimations(Held);

impl PausedAnimations {
    fn hold(layer: &CALayer) -> Self {
        let (mut layers, mut held) = (vec![layer.retain()], Held::new());
        while let Some(layer) = layers.pop() {
            // SAFETY: Nothing else changes these sublayers on the main thread meanwhile.
            let inner = unsafe { layer.sublayers() };
            for key in layer.animationKeys().iter().flat_map(|keys| keys.to_vec()) {
                // SAFETY: The animation is only stored, to be put back unchanged.
                if let Some(animation) = unsafe { layer.animationForKey(&key) } {
                    layer.removeAnimationForKey(&key);
                    held.push((layer.clone(), key, animation));
                }
            }
            layers.extend(inner.iter().flat_map(|inner| inner.to_vec()));
        }
        Self(held)
    }
}

impl Drop for PausedAnimations {
    fn drop(&mut self) {
        for (layer, key, animation) in &self.0 {
            layer.addAnimation_forKey(animation, Some(key));
        }
    }
}

pub(super) fn redraw_for_new_color_space(view: &NSView) {
    view.setNeedsDisplay(true);
    for child in view.subviews().iter() {
        redraw_for_new_color_space(&child);
    }
}

pub(super) fn match_color_space(window: &NSWindow) {
    let srgb = NSColorSpace::sRGBColorSpace();
    if requested()
        && std::env::args_os().any(|arg| arg == "--srgb")
        && window.colorSpace().as_deref() != Some(&*srgb)
    {
        window.setColorSpace(Some(&srgb));
        if let Some(content) = window.contentView() {
            redraw_for_new_color_space(&content);
        }
    }
}

fn prepare(window: &NSWindow) -> Reply<()> {
    let content = window.contentView().ok_or("the window has no content")?;
    match_color_space(window);
    let pixels = content.convertSizeToBacking(content.frame().size);
    CAMERA.with_borrow_mut(|camera| {
        let same = |held: &Camera| held.window == window.windowNumber() && held.pixels == pixels;
        if !camera.as_ref().is_some_and(same) {
            *camera = Some(Camera::new(window, pixels)?);
        }
        Ok(())
    })
}

pub(super) fn prepare_timed_scene(window: &NSWindow) {
    if requested() {
        TIMED_SCENE.set(true);
        let _ = prepare(window).and_then(|()| shoot());
    }
}

fn shoot() -> Reply<Retained<NSBitmapImageRep>> {
    CAMERA.with_borrow(|camera| camera.as_ref().ok_or("no window")?.shoot())
}

fn settled() -> Reply<Retained<NSBitmapImageRep>> {
    let quiet = if TIMED_SCENE.get() {
        TWO_FRAMES
    } else {
        MENU_FADE
    };
    let start = Instant::now();
    let mut taken = start;
    let mut last = shoot()?;
    loop {
        std::thread::sleep(quiet.saturating_sub(taken.elapsed()));
        taken = Instant::now();
        let next = shoot()?;
        if bytes(&next) == bytes(&last) {
            return Ok(next);
        }
        if start.elapsed() > SETTLE {
            return Err("the window kept changing".into());
        }
        last = next;
    }
}

pub(super) fn show(content: &NSView, drawing: &NSBitmapImageRep) -> Reply<()> {
    let window = content.window().ok_or("the view has no window")?;
    prepare(&window)?;
    let _frame = HiddenWindowFrame::hide(content);
    content.displayIfNeeded();
    let layer = content.layer().ok_or("the view has no layer")?;
    let _paused = PausedAnimations::hold(&layer);
    CATransaction::flush();
    let shown = settled()?;
    let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(drawing)
        .ok_or("no context for the bitmap")?;
    NSGraphicsContext::saveGraphicsState_class();
    NSGraphicsContext::setCurrentContext(Some(&context));
    let area = NSRect::new(objc2_foundation::NSPoint::ZERO, drawing.size());
    // SAFETY: The source is the whole image and there are no hints.
    let drawn = unsafe {
        shown.drawInRect_fromRect_operation_fraction_respectFlipped_hints(
            area,
            NSRect::ZERO,
            NSCompositingOperation::SourceOver,
            1.,
            false,
            None,
        )
    };
    NSGraphicsContext::restoreGraphicsState_class();
    drawn
        .then_some(())
        .ok_or_else(|| "could not copy the window".into())
}
