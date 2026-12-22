#[path = "apple_text.rs"]
mod apple_text;
mod cells;
mod controls;
mod drawing;
mod editor;
mod groups;
mod style;

use crate::{App, Completion, Input, Key, Session};
use controls::Mounted;

use objc2::{define_class, msg_send, rc::Retained, ClassType, MainThreadOnly, Message};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{MainThreadMarker, NSObject, NSObjectProtocol, NSSet, NSString};
use objc2_ui_kit::*;
use std::{any::Any, cell::RefCell, collections::HashMap, io, rc::Rc};

thread_local! {
    static KEYBOARD_VISIBLE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static TEXT_SCALE: std::cell::Cell<f64> = const { std::cell::Cell::new(1.) };
}

pub(super) fn keyboard_visible() -> bool {
    KEYBOARD_VISIBLE.get()
}

pub(super) fn text_scale() -> f64 {
    TEXT_SCALE.get()
}

enum Event {
    Layout,
    Input(Key, Input),
    Edit(Key, Retained<UIView>, String),
    Drawing(Key, crate::DrawEvent),
    Local,
    Ready(Box<dyn Any>),
    Active(bool),
    OpenUrl(String),
    Alert(String),
    Disconnect,
    Focus,
}
type Handler = Rc<dyn Fn(Event) -> bool>;
thread_local! {
    static WINDOW: RefCell<Option<Retained<UIWindow>>> = const { RefCell::new(None) };
    static HANDLER: RefCell<Option<Handler>> = const { RefCell::new(None) };
}
#[cfg(feature = "test-support")]
pub(super) fn open_test_url(url: &str) -> bool {
    send(Event::OpenUrl(url.to_owned()))
}

fn open_urls(urls: &NSSet<UIOpenURLContext>) {
    for context in urls.iter() {
        if let Some(url) = context.URL().absoluteString() {
            send(Event::OpenUrl(url.to_string()));
        }
    }
}

fn send_edit(key: Key, source: &UIView, value: String) {
    send(Event::Edit(key, source.retain(), value));
}

fn send(event: Event) -> bool {
    HANDLER.with_borrow(Clone::clone).is_some_and(|f| f(event))
}

define_class!(
    // SAFETY: Stateless main-thread application delegate.
    #[unsafe(super=NSObject)]
    #[thread_kind=MainThreadOnly]
    #[name = "PeelApplicationDelegate"]
    struct Application;
    // SAFETY: NSObject provides the required methods.
    unsafe impl NSObjectProtocol for Application {}
    // SAFETY: UIKit obtains the scene configuration from the app bundle.
    unsafe impl UIApplicationDelegate for Application {}
);

define_class!(
    // SAFETY: Stateless controller using the default UIViewController lifecycle.
    #[unsafe(super=UIViewController)]
    #[name="PeelViewController"]
    struct Controller;

    impl Controller {
        #[unsafe(method(traitCollectionDidChange:))]
        fn traits_changed(&self, previous: Option<&UITraitCollection>) {
            // SAFETY: Forward UIKit's original collection to the superclass.
            let _: () = unsafe { msg_send![super(self), traitCollectionDidChange: previous] };
            send(Event::Layout);
        }

        #[unsafe(method(viewDidLoad))]
        fn loaded(&self) {
            // SAFETY: Forward UIKit's lifecycle callback before accessing the view.
            let _: () = unsafe { msg_send![super(self), viewDidLoad] };
            let Some(root) = self.view() else { return };
            let marker = UIView::new(self.mtm());
            marker.setUserInteractionEnabled(false);
            marker.setTranslatesAutoresizingMaskIntoConstraints(false);
            root.addSubview(&marker);
            marker.leadingAnchor().constraintEqualToAnchor(&root.leadingAnchor()).setActive(true);
            marker.widthAnchor().constraintEqualToConstant(0.).setActive(true);
            marker.heightAnchor().constraintEqualToConstant(0.).setActive(true);
            marker.topAnchor().constraintEqualToAnchor(&root.keyboardLayoutGuide().topAnchor()).setActive(true);
        }

        #[unsafe(method(viewDidLayoutSubviews))]
        fn layout(&self) {
            // SAFETY: Forward this lifecycle message to its standard implementation.
            let _: () = unsafe { msg_send![super(self), viewDidLayoutSubviews] };
            send(Event::Layout);
        }
    }
);

define_class!(
    // SAFETY: This delegate is only created by UIKit on its main thread.
    #[unsafe(super=NSObject)]
    #[thread_kind=MainThreadOnly]
    #[name = "PeelSceneDelegate"]
    struct SceneDelegate;

    // SAFETY: NSObject implements the base protocol.
    unsafe impl NSObjectProtocol for SceneDelegate {}
    // SAFETY: The single scene owns its window between connection and disconnection.
    unsafe impl UISceneDelegate for SceneDelegate {
        #[unsafe(method(scene:willConnectToSession:options:))]
        fn connect(&self, scene: &UIScene, _: &UISceneSession, options: &UISceneConnectionOptions) {
            let Some(scene) = scene.downcast_ref::<UIWindowScene>() else {
                return;
            };
            let mtm = self.mtm();
            let window = UIWindow::initWithWindowScene(UIWindow::alloc(mtm), scene);
            // SAFETY: Controller inherits UIViewController's zero-argument initializer.
            let controller: Retained<Controller> =
                unsafe { msg_send![Controller::alloc(mtm), init] };
            window.setRootViewController(Some(&controller));
            WINDOW.replace(Some(window.clone()));
            window.makeKeyAndVisible();
            send(Event::Layout);
            // SAFETY: UIKit returns an NSSet of UIOpenURLContext objects or nil on a plain launch.
            let urls: Option<Retained<NSSet<UIOpenURLContext>>> =
                unsafe { msg_send![options, URLContexts] };
            if let Some(urls) = urls {
                open_urls(&urls);
            }
        }

        #[unsafe(method(scene:openURLContexts:))]
        fn open(&self, _: &UIScene, urls: &NSSet<UIOpenURLContext>) {
            open_urls(urls);
        }

        #[unsafe(method(sceneDidBecomeActive:))]
        fn active(&self, _: &UIScene) {
            send(Event::Active(true));
        }

        #[unsafe(method(sceneWillResignActive:))]
        fn inactive(&self, _: &UIScene) {
            send(Event::Active(false));
        }

        #[unsafe(method(sceneDidDisconnect:))]
        fn disconnect(&self, _: &UIScene) {
            send(Event::Disconnect);
            WINDOW.take();
        }
    }
    // SAFETY: The Info.plist opts in to a single window.
    unsafe impl UIWindowSceneDelegate for SceneDelegate {
        #[unsafe(method_id(window))]
        fn window(&self) -> Option<Retained<UIWindow>> {
            WINDOW.with_borrow(Clone::clone)
        }
    }
);

struct Host<M: App> {
    ui: Session<M>,
    mounted: HashMap<Key, Mounted>,
    suspended: Option<style::Suspended>,
    fills: Vec<(Retained<UIView>, Retained<UIView>)>,
    scrolls: HashMap<Key, Retained<UIScrollView>>,
    bounds: Option<CGRect>,
}

impl<M: App> Host<M> {
    fn field_results(&self, field: Key) -> Option<(&UITableView, &crate::Node<M::Action>)> {
        let crate::Control::Field {
            target: Some(list), ..
        } = &self.ui.node(field)?.control
        else {
            return None;
        };
        let input = self
            .mounted
            .get(field)?
            .view()
            .downcast_ref::<UITextField>()?;
        if input.markedTextRange().is_some() {
            return None;
        }
        let table = self
            .mounted
            .get(list)?
            .view()
            .downcast_ref::<UITableView>()?;
        Some((table, self.ui.node(list)?))
    }

    fn visible_result(&self) -> Option<(Key, Key, u64, usize)> {
        let field = self.ui.focused()?;
        let (table, node) = self.field_results(field)?;
        if !self.mounted.get(field)?.view().isFirstResponder()
            || table.isTracking()
            || table.isDragging()
            || table.isDecelerating()
        {
            return None;
        }
        let path = table.indexPathForSelectedRow()?;
        let rect = table.rectForRowAtIndexPath(&path);
        let top = rect.origin.y - table.bounds().origin.y;
        if top < -0.5 || top + rect.size.height > table.bounds().size.height + 0.5 {
            return None;
        }
        Some((
            field,
            node.key,
            node.selected?,
            usize::try_from(path.row()).ok()?,
        ))
    }

    fn handle(&mut self, event: Event) -> bool {
        let Some(root) = WINDOW
            .with_borrow(Clone::clone)
            .and_then(|w| w.rootViewController())
            .and_then(|c| c.view())
        else {
            return false;
        };
        let mtm = root.mtm();
        let mut rescale = false;
        let mut navigated = None;
        let old_limit = self.ui.model().bottom_safe_area_limit();
        match event {
            Event::Active(active) => self.ui.set_active(active),
            Event::OpenUrl(url) => {
                if !self.ui.open_url(&url) {
                    return false;
                }
            }
            Event::Alert(target) => {
                if !self.ui.activate_alert(&target) {
                    return false;
                }
            }
            Event::Disconnect => {
                self.ui.set_active(false);
                self.mounted.clear();
                self.fills.clear();
                self.scrolls.clear();
                KEYBOARD_VISIBLE.set(false);
                self.bounds = None;
                return true;
            }
            Event::Layout => {
                let area = root.bounds();
                let inset = root.safeAreaInsets();
                let safe =
                    old_limit.map_or(inset.bottom, |limit| inset.bottom.min(f64::from(limit)));
                let mut bottom = area.size.height - safe;
                let keyboard = root.keyboardLayoutGuide().layoutFrame();
                let visible = keyboard.size.height > 0.
                    && keyboard.origin.y > 0.
                    && keyboard.origin.y < area.size.height - inset.bottom - 0.5;
                let keyboard_changed = KEYBOARD_VISIBLE.replace(visible) != visible;
                if visible {
                    bottom = bottom.min(keyboard.origin.y);
                }
                let bounds = CGRect::new(
                    CGPoint::new(inset.left, inset.top),
                    CGSize::new(
                        (area.size.width - inset.left - inset.right).max(0.),
                        (bottom - inset.top).max(0.),
                    ),
                );
                let traits = root.traitCollection();
                let scale = UIFontMetrics::defaultMetrics()
                    .scaledValueForValue_compatibleWithTraitCollection(100., Some(&traits))
                    / 100.;
                rescale = (TEXT_SCALE.replace(scale) - scale).abs() > f64::EPSILON;
                // SAFETY: UIKit returned this scene’s current traits.
                let style = unsafe { traits.userInterfaceStyle() };
                let changed = style != UIUserInterfaceStyle::Unspecified
                    && self.ui.set_system_dark(style == UIUserInterfaceStyle::Dark);
                if !changed && !rescale && !keyboard_changed && self.bounds == Some(bounds) {
                    return true;
                }
                if (rescale || keyboard_changed) && self.bounds == Some(bounds) {
                    self.ui.redraw();
                }
                if visible
                    && self
                        .bounds
                        .is_some_and(|old| old.size.height > bounds.size.height)
                {
                    navigated = self.mounted.iter().find_map(|(&key, control)| {
                        control.view().isFirstResponder().then_some(key)
                    });
                }
                self.bounds = Some(bounds);
                self.ui.resize(bounds.size.width, bounds.size.height);
            }
            Event::Local => {}
            Event::Ready(result) => {
                let before = self.visible_result();
                if !result.downcast::<Completion<M::Action>>().is_ok_and(|r| {
                    self.ui.complete_with_focus(*r, |key| {
                        self.mounted
                            .get(key)
                            .is_some_and(|control| control.view().isFirstResponder())
                    })
                }) {
                    return false;
                }
                navigated = before.and_then(|(field, list, id, old)| {
                    let (_, node) = self.field_results(field)?;
                    let crate::Control::List { rows, .. } = &node.control else {
                        return None;
                    };
                    (node.key == list && node.selected == Some(id) && rows.position(id)? != old)
                        .then_some(field)
                });
            }
            Event::Drawing(key, event) => {
                if !self.ui.draw_input(key, event) {
                    return false;
                }
            }
            Event::Edit(key, source, value) => {
                if !self
                    .mounted
                    .get(key)
                    .is_some_and(|control| std::ptr::eq(control.view(), &*source))
                    || !self.ui.input(key, Input::Edit(value))
                {
                    return false;
                }
            }
            Event::Input(key, input) => {
                if matches!(input, Input::Up | Input::Down | Input::Edit(_)) {
                    navigated = Some(key);
                }
                if !self.ui.input(key, input) {
                    return false;
                }
            }
            Event::Focus => {
                let focus = self
                    .mounted
                    .iter()
                    .find_map(|(&key, control)| control.view().isFirstResponder().then_some(key));
                if !self.ui.set_focus(focus) {
                    return false;
                }
            }
        }
        self.ui.poll_frame(|| {
            dispatch2::DispatchQueue::main().exec_async(|| {
                send(Event::Local);
            });
        });
        if old_limit != self.ui.model().bottom_safe_area_limit() {
            root.setNeedsLayout();
        }
        let Some(bounds) = self.bounds else {
            return false;
        };
        let theme = self.ui.model().theme();
        if let Some(t) = theme {
            root.setBackgroundColor(Some(&style::color(t.window)));
        }
        self.scrolls.retain(|key, scroll| {
            let keep = self.ui.scroll_areas().iter().any(|area| area.key == *key);
            if !keep {
                scroll.removeFromSuperview();
            }
            keep
        });
        for area in self.ui.scroll_areas() {
            let view = self.scrolls.entry(area.key).or_insert_with(|| {
                let view = UIScrollView::new(mtm);
                view.setContentInsetAdjustmentBehavior(
                    UIScrollViewContentInsetAdjustmentBehavior::Never,
                );
                view.setKeyboardDismissMode(UIScrollViewKeyboardDismissMode::OnDrag);
                view.setClipsToBounds(true);
                root.addSubview(&view);
                view
            });
            let b = area.viewport;
            let frame = CGRect::new(
                CGPoint::new(bounds.origin.x + b.x, bounds.origin.y + b.y),
                CGSize::new(b.width, b.height),
            );
            if view.frame() != frame {
                view.setFrame(frame);
            }
            let size = CGSize::new(b.width, area.content_height);
            if view.contentSize() != size {
                view.setContentSize(size);
            }
        }
        let suspended = self.ui.model().suspended_document();
        let returning = if let Some(id) = &suspended {
            if self
                .suspended
                .as_ref()
                .is_some_and(|saved| !saved.matches(id))
            {
                self.suspended = None;
            }
            None
        } else {
            self.suspended.take()
        };
        self.mounted.retain(|key, mounted| {
            let keep = self
                .ui
                .node(key)
                .is_some_and(|node| mounted.matches(&node.control));
            if !keep {
                if let Some(saved) = suspended.as_ref().and_then(|id| mounted.suspend(id)) {
                    self.suspended = Some(saved);
                }
                mounted.view().removeFromSuperview();
            }
            keep
        });
        for node in self.ui.nodes() {
            self.mounted
                .entry(node.key)
                .or_insert_with(|| Mounted::new(mtm, node.key, &node.control));
        }
        let container = |key: Option<Key>, owner: Option<Key>| -> (&UIView, CGPoint) {
            if let Some(owner) = owner {
                let frame = self.ui.node(owner).expect("document header owner").bounds;
                return (self.mounted[owner].view(), CGPoint::new(-frame.x, -frame.y));
            }
            match key {
                Some(k) => (&self.scrolls[k], CGPoint::new(0., 0.)),
                None => (&root, bounds.origin),
            }
        };
        let retained = self
            .fills
            .iter()
            .zip(self.ui.backgrounds())
            .take_while(|((parent, _), fill)| {
                std::ptr::eq(&**parent, container(fill.scroll, fill.header_of).0)
            })
            .count();
        for (_, old) in self.fills.drain(retained..) {
            old.removeFromSuperview();
        }
        for (index, fill) in self.ui.backgrounds().iter().enumerate() {
            let (parent, origin) = container(fill.scroll, fill.header_of);
            if index == self.fills.len() {
                let view = UIView::new(mtm);
                view.setUserInteractionEnabled(false);
                let slot = self
                    .fills
                    .iter()
                    .filter(|(current, _)| std::ptr::eq(&**current, parent))
                    .count();
                parent.insertSubview_atIndex(
                    &view,
                    isize::try_from(slot).expect("background count fits NSInteger"),
                );
                self.fills.push((objc2::Message::retain(parent), view));
            }
            place_background(&self.fills[index].1, fill, origin);
        }
        for node in self.ui.nodes() {
            let (parent, origin) = container(node.scroll, node.header_of);
            let control = &self.mounted[node.key];
            let view = control.view();
            if view
                .superview()
                .as_deref()
                .is_none_or(|current| !std::ptr::eq(current, parent))
            {
                parent.addSubview(view);
            }
            control.sync(node, origin, theme, rescale, returning.as_ref());
            if let Some(key) = node.scroll.filter(|_| view.isFirstResponder()) {
                self.scrolls[key].scrollRectToVisible_animated(view.frame(), false);
            }
        }
        groups::sync(self.ui.nodes(), &self.mounted, &self.scrolls, &root);
        if let Some((table, node)) = navigated.and_then(|field| self.field_results(field)) {
            focus_row(table, node);
        }
        if let Some((key, range)) = self.ui.take_editor_selection() {
            if let Some(control) = self.mounted.get(key) {
                let view = control.view();
                if view.downcast_ref::<UIButton>().is_some()
                    || view.downcast_ref::<UILabel>().is_some()
                {
                    if let Some(scroll) = self.ui.node(key).and_then(|node| node.scroll) {
                        self.scrolls[scroll].scrollRectToVisible_animated(view.frame(), false);
                    }
                }
                if !view.becomeFirstResponder() && view.downcast_ref::<UIButton>().is_some() {
                    root.endEditing(false);
                }
                if let (Some(table), Some(node)) =
                    (view.downcast_ref::<UITableView>(), self.ui.node(key))
                {
                    focus_row(table, node);
                }
                if let (Some(range), Some(editor), Some(crate::Control::Editor { value, .. })) = (
                    range,
                    view.downcast_ref::<UITextView>(),
                    self.ui.node(key).map(|node| &node.control),
                ) {
                    if editor.markedTextRange().is_none() && editor.text().to_string() == *value {
                        if let Some(selection) = editor::native_range(editor, value, range) {
                            editor.setSelectedTextRange(Some(&selection));
                        }
                    }
                }
            }
        }
        for request in self.ui.take_requests() {
            request.dispatch_on_apple(|result| {
                send(Event::Ready(Box::new(result)));
            });
        }
        true
    }
}

pub(super) fn run<M: App>(_: &str, width: u16, height: u16, model: M) -> io::Result<()> {
    let mtm =
        MainThreadMarker::new().ok_or_else(|| io::Error::other("UIKit needs the main thread"))?;
    if HANDLER.with_borrow(Option::is_some) {
        return Err(io::Error::other("Peel is already running"));
    }
    let mut ui = Session::with_scroll_areas(model, width.into(), height.into());
    ui.set_clipboard_writer(|text| {
        crate::copy_text(text);
        true
    });
    ui.set_alert_sink(crate::apple_alert::post);
    ui.set_announcer(|text| {
        let text = objc2_foundation::NSString::from_str(text);
        // SAFETY: UIKit owns the announcement constant, and the argument is a string as documented.
        unsafe {
            objc2_ui_kit::UIAccessibilityPostNotification(
                objc2_ui_kit::UIAccessibilityAnnouncementNotification,
                Some(&text),
            );
        }
    });
    let host = RefCell::new(Host {
        ui,
        mounted: HashMap::new(),
        suspended: None,
        fills: Vec::new(),
        scrolls: HashMap::new(),
        bounds: None,
    });
    let pending_layout = std::cell::Cell::new(false);
    HANDLER.replace(Some(Rc::new(move |event| {
        let Ok(mut host) = host.try_borrow_mut() else {
            if matches!(event, Event::Layout) {
                pending_layout.set(true);
            }
            return false;
        };
        let handled = host.handle(event);
        if pending_layout.take() {
            dispatch2::DispatchQueue::main().exec_async(|| {
                send(Event::Layout);
            });
        }
        handled
    })));
    crate::apple_alert::listen(|target| {
        send(Event::Alert(target));
    });
    Application::class();
    SceneDelegate::class();
    UIApplication::main(
        None,
        Some(&NSString::from_str("PeelApplicationDelegate")),
        mtm,
    )
}

fn focus_row<A>(table: &UITableView, node: &crate::Node<A>) {
    let (Some(id), crate::Control::List { rows, .. }) = (node.selected, &node.control) else {
        return;
    };
    let Some(index) = rows.position(id).and_then(|i| isize::try_from(i).ok()) else {
        return;
    };
    let path = objc2_foundation::NSIndexPath::indexPathForRow_inSection(index, 0);
    table.selectRowAtIndexPath_animated_scrollPosition(
        Some(&path),
        false,
        UITableViewScrollPosition::None,
    );
    if !node.preserve_scroll {
        table.scrollToRowAtIndexPath_atScrollPosition_animated(
            &path,
            UITableViewScrollPosition::None,
            false,
        );
    }
}

fn place_background(view: &UIView, fill: &crate::Background, origin: CGPoint) {
    let b = fill.bounds;
    view.setFrame(CGRect::new(
        CGPoint::new(origin.x + b.x, origin.y + b.y),
        CGSize::new(b.width, b.height),
    ));
    view.layer().setCornerRadius(fill.radius.into());
    view.layer().setMaskedCorners(rounded_corners(fill.square));
    view.setBackgroundColor(Some(&style::color(fill.color)));
}

fn rounded_corners(square: crate::SquareEdges) -> objc2_quartz_core::CACornerMask {
    let corner = |vertical: bool, horizontal: bool, bit| {
        if vertical || horizontal {
            0
        } else {
            bit
        }
    };
    objc2_quartz_core::CACornerMask(
        corner(square.top, square.left, 0b0001)
            | corner(square.top, square.right, 0b0010)
            | corner(square.bottom, square.left, 0b0100)
            | corner(square.bottom, square.right, 0b1000),
    )
}
