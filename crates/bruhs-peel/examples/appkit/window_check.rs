use super::mac::{save_view, schedule_driver, test_window};
use objc2::{rc::Retained, sel, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSBitmapImageRep, NSButton, NSColor, NSFont, NSTextField, NSTextView,
    NSView, NSWindow, NSWindowOrderingMode, NSWindowStyleMask,
};
use objc2_foundation::{NSData, NSNumber, NSPoint, NSRect, NSSize, NSString};
use objc2_quartz_core::{CABasicAnimation, CALayer, CAMediaTiming};
use std::path::{Path, PathBuf};

const WORDS: &str = "Hamburg illicit 0O8B";
const LINE: NSSize = NSSize::new(200., 18.);
const RADIUS: f64 = 10.;
const BORDER: f64 = 2.;

pub fn run(folder: PathBuf) -> std::io::Result<()> {
    std::fs::create_dir_all(&folder)?;
    schedule_driver(true, move || {
        let passed = std::panic::catch_unwind(|| check(&folder)).is_ok();
        std::process::exit(i32::from(!passed));
    });
    peel::run("Peel checks", 480, 300, bruhs_peel::sidebar())
}

fn color(level: u8) -> Retained<NSColor> {
    let part = f64::from(level) / 255.;
    NSColor::colorWithSRGBRed_green_blue_alpha(part, part, part, 1.)
}

struct Shot(Retained<NSBitmapImageRep>);

impl Shot {
    fn take(content: &NSView, path: &Path) -> Self {
        save_view(content, path);
        let data = NSData::with_bytes(&std::fs::read(path).expect("saved capture"));
        Self(NSBitmapImageRep::imageRepWithData(&data).expect("readable capture"))
    }

    fn level(&self, x: usize, y: usize) -> f64 {
        let place = |value: usize| isize::try_from(value).expect("pixel");
        let color = self.0.colorAtX_y(place(x), place(y)).expect("pixel color");
        color.greenComponent() * 255.
    }

    fn ink(&self, y: usize, background: u8) -> f64 {
        let rows = y * 2..(y + 18) * 2;
        rows.flat_map(|y| (40..440).map(move |x| (x, y)))
            .map(|(x, y)| (self.level(x, y) - f64::from(background)).abs())
            .sum()
    }
}

fn scene(
    content: &NSView,
    background: u8,
    ink: u8,
) -> (Retained<NSView>, Retained<NSTextField>, Retained<CALayer>) {
    let mtm = content.mtm();
    let height = content.bounds().size.height;
    let panel = NSView::initWithFrame(NSView::alloc(mtm), content.bounds());
    panel.setWantsLayer(true);
    let layer = panel.layer().expect("panel layer");
    layer.setBackgroundColor(Some(&color(background).CGColor()));
    let place = |view: &NSView, top: f64, size: NSSize| {
        let y = height - top - size.height;
        view.setFrame(NSRect::new(NSPoint::new(20., y), size));
        panel.addSubview(view);
    };
    let (words, font) = (NSString::from_str(WORDS), NSFont::systemFontOfSize(13.));
    let label = NSTextField::labelWithString(&words, mtm);
    label.setFont(Some(&font));
    label.setTextColor(Some(&color(ink)));
    place(&label, 60., LINE);
    // SAFETY: The button has no target, and the inert action takes one argument.
    let button =
        unsafe { NSButton::buttonWithTitle_target_action(&words, None, Some(sel!(display:)), mtm) };
    button.setBordered(false);
    button.setFont(Some(&font));
    button.setContentTintColor(Some(&color(ink)));
    place(&button, 90., LINE);
    let editor =
        NSTextView::initWithFrame(NSTextView::alloc(mtm), NSRect::new(NSPoint::ZERO, LINE));
    editor.setString(&words);
    editor.setFont(Some(&font));
    editor.setTextColor(Some(&color(ink)));
    editor.setDrawsBackground(false);
    place(&editor, 120., LINE);
    let box_ = NSView::new(mtm);
    box_.setWantsLayer(true);
    let layer = box_.layer().expect("box layer");
    layer.setCornerRadius(RADIUS);
    layer.setBorderWidth(BORDER);
    layer.setBorderColor(Some(&color(ink).CGColor()));
    layer.setBackgroundColor(Some(&color(background).CGColor()));
    place(&box_, 160., NSSize::new(120., 50.));
    let pulse = CABasicAnimation::animationWithKeyPath(Some(&NSString::from_str("opacity")));
    // SAFETY: Opacity takes a number.
    unsafe { pulse.setToValue(Some(&NSNumber::new_f64(0.))) };
    pulse.setDuration(0.3);
    pulse.setRepeatCount(f32::INFINITY);
    layer.addAnimation_forKey(&pulse, Some(&NSString::from_str("pulse")));
    content.addSubview(&panel);
    (panel, label, layer)
}

fn cover(window: &NSWindow) -> Retained<NSWindow> {
    let corner = window.frame().origin;
    let area = NSRect::new(
        NSPoint::new(corner.x + 320., corner.y + 20.),
        NSSize::new(60., 60.),
    );
    // SAFETY: The window is released by this handle alone.
    let tip = unsafe {
        let tip = NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(window.mtm()),
            area,
            NSWindowStyleMask::Borderless,
            NSBackingStoreType::Buffered,
            false,
        );
        tip.setReleasedWhenClosed(false);
        tip
    };
    tip.setBackgroundColor(Some(&color(120)));
    // SAFETY: Both windows live until the child is removed.
    unsafe { window.addChildWindow_ordered(&tip, NSWindowOrderingMode::Above) };
    tip
}

fn smoothed(shot: &Shot, background: u8, ink: u8) -> usize {
    let between = |level: f64| {
        (level - f64::from(background)).abs() > 12. && (level - f64::from(ink)).abs() > 12.
    };
    let corner = (20. + RADIUS, 160. + RADIUS);
    (320..340)
        .flat_map(|y| (40..60).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            let middle = |pixel: usize| f64::from(u32::try_from(pixel).expect("pixel")) / 2. + 0.25;
            let from = (middle(x) - corner.0).hypot(middle(y) - corner.1);
            (from - (RADIUS - BORDER)).abs() < 0.5 && between(shot.level(x, y))
        })
        .count()
}

fn check(folder: &Path) {
    let window = test_window();
    let content = window.contentView().expect("window content");
    // SAFETY: The attached content view keeps its superview alive during this call.
    let frame = unsafe { content.superview() }.expect("window frame");
    let visible = || {
        frame
            .subviews()
            .iter()
            .filter(|view| !view.isHidden())
            .count()
    };
    let controls = visible();
    assert!(window.makeFirstResponder(None));
    let started = window.colorSpace();
    Shot::take(&content, &folder.join("first.png"));
    assert!(
        started == window.colorSpace(),
        "text drawn before the first capture keeps the display's colors"
    );
    super::window_image::redraw_for_new_color_space(&content);
    Shot::take(&content, &folder.join("redrawn.png"));
    let saved = |name: &str| std::fs::read(folder.join(format!("{name}.png"))).expect("capture");
    assert!(
        saved("first") == saved("redrawn"),
        "the first capture has colors from before the window's color space was set"
    );
    for (name, background, ink) in [("light", 250, 34), ("dark", 27, 234)] {
        let (panel, label, layer) = scene(&content, background, ink);
        let tip = cover(&window);
        let shot = Shot::take(&content, &folder.join(format!("{name}.png")));
        let again = Shot::take(&content, &folder.join(format!("{name}-again.png")));
        assert!(
            saved(name) == saved(&format!("{name}-again")),
            "an unchanged window was captured twice with different pixels"
        );
        assert!(
            layer.animationKeys().is_some_and(|keys| !keys.is_empty()),
            "the capture did not put the animation back"
        );
        let plain = shot.level(700, 500);
        assert!(
            (plain - f64::from(background)).abs() < 0.5,
            "{name} fill came out {plain}, or a menu or tooltip window was captured too"
        );
        window.removeChildWindow(&tip);
        tip.close();
        let editor = shot.ink(120, background);
        let (text, title) = (
            shot.ink(60, background) / editor,
            shot.ink(90, background) / editor,
        );
        let edge = smoothed(&shot, background, ink);
        println!("{name}: label ink {text:.3}, button {title:.3} of the editor's, {edge} smoothed border pixels");
        assert!(
            (text - 1.).abs() < 0.02 && (title - 1.).abs() < 0.02,
            "{name} label or button text is not as heavy as the same text in an editor"
        );
        assert!(
            edge > 8,
            "the inside of a {name} rounded border is not smoothed"
        );
        label.setStringValue(&NSString::from_str(""));
        let cleared = Shot::take(&content, &folder.join(format!("{name}-cleared.png")));
        assert!(
            cleared.ink(60, background) < 1.,
            "the capture shows an older {name} window"
        );
        assert!(again.ink(60, background) > 1.);
        panel.removeFromSuperview();
    }
    assert_eq!(
        visible(),
        controls,
        "the window's own controls were not put back"
    );
    println!("AppKit window capture passed");
}
