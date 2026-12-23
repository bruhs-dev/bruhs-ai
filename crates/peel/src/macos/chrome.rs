use super::*;

pub(super) fn layout(window: &NSWindow, bar: crate::TitleBar, scale: f64) {
    if window.styleMask().contains(NSWindowStyleMask::FullScreen) {
        return;
    }
    let [Some(close), Some(mini), Some(zoom)] = [
        NSWindowButton::CloseButton,
        NSWindowButton::MiniaturizeButton,
        NSWindowButton::ZoomButton,
    ]
    .map(|kind| window.standardWindowButton(kind)) else {
        return;
    };
    let buttons = [close, mini, zoom];
    // SAFETY: The window and its current controls are retained throughout
    // this main-thread layout. AppKit can replace them between transitions.
    let Some((strip, container)) = (unsafe {
        buttons[0]
            .superview()
            .and_then(|strip| strip.superview().map(|parent| (strip, parent)))
    }) else {
        return;
    };
    let half = buttons[0].frame().size.height / 2.;
    let top = ((f64::from(bar.buttons.1) + half) * scale - half).max(0.);
    let start = f64::from(bar.buttons.0);
    let step = buttons[1].frame().origin.x - buttons[0].frame().origin.x;
    let height = buttons[0].frame().size.height + 2. * top;
    let mut frame = container.frame();
    frame.origin.y = window.frame().size.height - height;
    frame.size.height = height;
    if frame != container.frame() {
        container.setFrame(frame);
        container.layoutSubtreeIfNeeded();
    }
    let y = strip.bounds().size.height - top - buttons[0].frame().size.height;
    for (index, button) in (0u16..).zip(buttons) {
        let origin = NSPoint::new(start + f64::from(index) * step, y);
        if button.frame().origin != origin {
            button.setFrameOrigin(origin);
        }
    }
}
