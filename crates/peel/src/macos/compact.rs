use super::*;
use crate::CompactPanel;
use dispatch2::{DispatchQueue, DispatchTime};
use std::{sync::Arc, time::Duration};

const WIDTH: f64 = 280.;
const HEIGHT: f64 = 52.;

define_class!(
    // SAFETY: This panel and its control identifiers stay on the AppKit main thread.
    #[unsafe(super=NSPanel)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelCompactPanel"]
    #[ivars=Key]
    struct Window;
    impl Window {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self)->bool {true}

        #[unsafe(method(performClose:))]
        fn close_panel(&self,_:Option<&AnyObject>){
            send(Event::Input(self.ivars(),Input::Activate));
        }

        #[unsafe(method(sendEvent:))]
        fn handle(&self, event: &NSEvent) {
            if event.r#type() == NSEventType::KeyDown && self.handle_key(event) {
                return;
            }
            // SAFETY: Unhandled events belong to the same live NSPanel.
            unsafe{let _:()=msg_send![super(self),sendEvent:event];}
        }
    }
);

define_class!(
    // SAFETY: The grip only handles mouse events sent to its own main-thread window.
    #[unsafe(super=NSTextField)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelCompactGrip"]
    struct Grip;
    impl Grip {
        #[unsafe(method(mouseDown:))]
        fn begin_move(&self, event: &NSEvent) {
            if let Some(window) = self.window() {
                window.performWindowDragWithEvent(event);
            }
        }
    }
);

impl Window {
    fn handle_key(&self, event: &NSEvent) -> bool {
        let flags = event.modifierFlags();
        let key = event.keyCode();
        if key == 53 || (key == 13 && flags.contains(NSEventModifierFlags::Command)) {
            send(Event::Input(self.ivars(), Input::Activate));
            return true;
        }
        if flags.intersects(
            NSEventModifierFlags::Command
                | NSEventModifierFlags::Control
                | NSEventModifierFlags::Option,
        ) {
            return false;
        }
        if key == 48 {
            let Some(body) = self.contentView() else {
                return false;
            };
            let mut buttons: Vec<_> = body
                .subviews()
                .to_vec()
                .into_iter()
                .filter_map(|v| v.downcast::<NSButton>().ok())
                .filter(|b| b.isEnabled())
                .collect();
            if flags.contains(NSEventModifierFlags::Shift) {
                buttons.reverse();
            }
            let focus = self.firstResponder();
            let first = buttons
                .iter()
                .position(|b| focus.as_deref() == Some(&**b))
                .map_or(0, |i| i + 1);
            if let Some(next) = buttons.get(first).or_else(|| buttons.first()) {
                self.makeFirstResponder(Some(next));
            }
            return true;
        }
        if matches!(key, 36 | 49 | 76) {
            if !event.isARepeat() {
                if let Some(button) = self
                    .firstResponder()
                    .and_then(|r| r.downcast::<NSButton>().ok())
                    .filter(|b| b.isEnabled())
                {
                    // SAFETY: The live panel owns this button and its action accepts a nil sender.
                    unsafe {
                        button.performClick(None);
                    }
                }
            }
            return true;
        }
        let mut point = self.frame().origin;
        match key {
            123 => point.x -= 10.,
            124 => point.x += 10.,
            125 => point.y -= 10.,
            126 => point.y += 10.,
            _ => return false,
        }
        if let Some(screen) = self.screen() {
            let frame = screen.visibleFrame();
            let clamp = |v: f64, origin: f64, extent: f64, size: f64| {
                v.clamp(origin, origin + (extent - size).max(0.))
            };
            point.x = clamp(point.x, frame.origin.x, frame.size.width, WIDTH);
            point.y = clamp(point.y, frame.origin.y, frame.size.height, HEIGHT);
        }
        self.setFrameOrigin(point);
        true
    }
}

#[derive(Default)]
pub(super) struct State {
    shown: Option<Panel>,
}

struct Panel {
    window: Retained<Window>,
    clock: Retained<NSTextField>,
    status: Retained<NSTextField>,
    action: Retained<NSButton>,
    _targets: [Retained<Target>; 2],
    descriptor: CompactPanel,
    minimized: bool,
    lifetime: Arc<()>,
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}

fn button(
    target: &Target,
    key: Key,
    title: &str,
    description: &str,
    frame: NSRect,
) -> Retained<NSButton> {
    // SAFETY: The panel retains the target implementing peelPress: until both controls are removed.
    let button = unsafe {
        NSButton::buttonWithTitle_target_action(
            &NSString::from_str(title),
            Some(target),
            Some(sel!(peelPress:)),
            target.mtm(),
        )
    };
    button.setFrame(frame);
    button.setBordered(false);
    button.setAccessibilityIdentifier(Some(&NSString::from_str(key)));
    button.setAccessibilityLabel(Some(&NSString::from_str(description)));
    button.setToolTip(Some(&NSString::from_str(description)));
    button
}

impl Panel {
    fn new(owner: &NSWindow, d: CompactPanel, theme: Option<Theme>) -> Self {
        let mtm = owner.mtm();
        let area = owner
            .screen()
            .map_or_else(|| owner.frame(), |s| s.visibleFrame());
        let origin = NSPoint::new(
            area.origin.x + (area.size.width - WIDTH) / 2.,
            area.origin.y + (area.size.height - HEIGHT) / 2.,
        );
        let bounds = NSRect::new(origin, NSSize::new(WIDTH, HEIGHT));
        let window = Window::alloc(mtm).set_ivars(d.expand);
        // SAFETY: This is the designated initializer of the allocated NSPanel subclass.
        let window: Retained<Window> = unsafe {
            msg_send![super(window),initWithContentRect:bounds,styleMask:NSWindowStyleMask::NonactivatingPanel,backing:NSBackingStoreType::Buffered,defer:false]
        };
        // SAFETY: The panel's retained Rust owner controls its lifetime.
        unsafe {
            window.setReleasedWhenClosed(false);
        }
        window.setTitle(&NSString::from_str(d.title));
        window.setOpaque(false);
        window.setBackgroundColor(Some(&NSColor::clearColor()));
        window.setHasShadow(false);
        window.setHidesOnDeactivate(false);
        window.setFloatingPanel(true);
        window.setLevel(NSFloatingWindowLevel);
        window.setMovable(true);
        window.setMovableByWindowBackground(false);
        if let Some(theme) = theme {
            host::apply_theme(&window, Some(theme));
        }
        let body = NSView::initWithFrame(NSView::alloc(mtm), rect(0., 0., WIDTH, HEIGHT));
        window.setContentView(Some(&body));
        body.setWantsLayer(true);
        body.setAccessibilityIdentifier(Some(&NSString::from_str("compact-panel")));
        body.setAccessibilityLabel(Some(&NSString::from_str(d.title)));
        if let Some(layer) = body.layer() {
            let surface =
                theme.map_or_else(NSColor::windowBackgroundColor, |t| style::color(t.surface));
            layer.setBackgroundColor(Some(&surface.CGColor()));
            layer.setCornerRadius(24.);
            layer.setBorderWidth(1.);
            layer.setBorderColor(Some(&NSColor::separatorColor().CGColor()));
        }
        let label = |key: &str, value: &str, frame: NSRect, points: f64| {
            let field = NSTextField::labelWithString(&NSString::from_str(value), mtm);
            field.setFont(Some(&NSFont::systemFontOfSize(points)));
            field.setFrame(frame);
            field.setAccessibilityIdentifier(Some(&NSString::from_str(key)));
            body.addSubview(&field);
            field
        };
        // SAFETY: This is the designated NSTextField initializer on the main thread.
        let grip: Retained<Grip> =
            unsafe { msg_send![Grip::alloc(mtm),initWithFrame:rect(14.,14.,25.,24.)] };
        grip.setEditable(false);
        grip.setSelectable(false);
        grip.setBezeled(false);
        grip.setDrawsBackground(false);
        grip.setStringValue(&NSString::from_str("⠿"));
        grip.setFont(Some(&NSFont::systemFontOfSize(19.)));
        grip.setAccessibilityIdentifier(Some(&NSString::from_str("compact-move")));
        body.addSubview(&grip);
        grip.setAccessibilityLabel(Some(&NSString::from_str("Drag to move, or use arrow keys")));
        grip.setToolTip(Some(&NSString::from_str("Drag to move, or use arrow keys")));
        let dot = label("compact-indicator", "●", rect(44., 19., 14., 14.), 10.);
        dot.setTextColor(Some(&NSColor::systemOrangeColor()));
        dot.setAccessibilityElement(false);
        let clock = label("compact-elapsed", "", rect(65., 24., 86., 21.), 15.);
        let status = label("compact-status", d.status, rect(65., 8., 90., 16.), 11.);
        status.setTextColor(Some(&NSColor::secondaryLabelColor()));
        let expand_target = Target::make(mtm, d.expand, theme);
        let action_target = Target::make(mtm, d.action, theme);
        let expand = button(
            &expand_target,
            d.expand,
            "↗",
            d.expand_label,
            rect(151., 4., 44., 44.),
        );
        expand.setFont(Some(&NSFont::systemFontOfSize(20.)));
        let action = button(
            &action_target,
            d.action,
            d.action_title,
            d.action_label,
            rect(200., 4., 68., 44.),
        );
        action.setContentTintColor(Some(&NSColor::systemRedColor()));
        body.addSubview(&expand);
        body.addSubview(&action);
        window.setInitialFirstResponder(Some(&expand));
        window.makeFirstResponder(Some(&expand));
        let minimize =
            !owner.isMiniaturized() && !owner.styleMask().contains(NSWindowStyleMask::FullScreen);
        if assumed_key() {
            window.orderBack(None);
        } else {
            window.makeKeyAndOrderFront(None);
        }
        if minimize {
            owner.miniaturize(None);
        }
        let minimized = minimize;
        let mut panel = Self {
            window,
            clock,
            status,
            action,
            _targets: [expand_target, action_target],
            descriptor: d,
            minimized,
            lifetime: Arc::new(()),
        };
        panel.update(d);
        panel.time();
        panel
    }
    fn time(&self) {
        let time = self.descriptor.started.map_or_else(
            || "—".into(),
            |start| {
                let s = start.elapsed().as_secs();
                if s >= 3600 {
                    format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
                } else {
                    format!("{:02}:{:02}", s / 60, s % 60)
                }
            },
        );
        self.clock.setStringValue(&NSString::from_str(&time));
    }
    fn update(&mut self, d: CompactPanel) {
        self.descriptor = d;
        self.status.setStringValue(&NSString::from_str(d.status));
        self.action.setEnabled(!d.busy);
    }
}

impl Panel {
    fn schedule(&self) {
        let lifetime = Arc::downgrade(&self.lifetime);
        DispatchQueue::main()
            .after(
                DispatchTime::try_from(Duration::from_secs(1)).expect("one second"),
                move || {
                    if lifetime.upgrade().is_some() {
                        send(Event::CompactTick);
                    }
                },
            )
            .expect("compact clock");
    }
}

impl State {
    pub(super) fn tick(&self, owner: &NSWindow) -> bool {
        if let Some(panel) = &self.shown {
            if panel.minimized && !owner.isMiniaturized() {
                let key = panel.descriptor.expand;
                let lifetime = Arc::downgrade(&panel.lifetime);
                DispatchQueue::main().exec_async(move || {
                    if lifetime.upgrade().is_some() {
                        send(Event::Input(key, Input::Activate));
                    }
                });
            } else {
                panel.time();
                panel.schedule();
            }
        }
        true
    }
    pub(super) fn sync(
        &mut self,
        owner: &NSWindow,
        next: Option<CompactPanel>,
        theme: Option<Theme>,
    ) {
        match next {
            Some(d) => {
                if let Some(panel) = &mut self.shown {
                    if panel.descriptor != d {
                        panel.update(d);
                    }
                } else {
                    let panel = Panel::new(owner, d, theme);
                    panel.schedule();
                    self.shown = Some(panel);
                }
            }
            None => {
                if let Some(panel) = self.shown.take() {
                    panel.window.orderOut(None);
                    if panel.minimized {
                        owner.deminiaturize(None);
                    }
                    if !assumed_key() {
                        owner.makeKeyAndOrderFront(None);
                    }
                }
            }
        }
    }
}
