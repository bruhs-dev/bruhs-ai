use super::*;

define_class!(
    // SAFETY: Each button belongs to a template cell on AppKit's main thread.
    #[unsafe(super=NSButton)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelTemplateButton"]
    #[ivars=rows::Command]
    struct Button;
    impl Button {
        #[unsafe(method(accessibilityPerformPress))]
        fn press(&self) -> bool {
            self.activate()
        }

        #[unsafe(method(peelTemplatePress:))]
        fn click(&self, _: &NSButton) {
            self.activate();
        }
    }
);

impl Button {
    fn activate(&self) -> bool {
        self.isEnabled()
            && self.window().is_some()
            && !self.isHiddenOrHasHiddenAncestor()
            && self.ivars().invoke()
    }
}

pub(super) struct Buttons<'a> {
    row: Option<(&'a Target, &'a crate::Item)>,
    frames: Vec<(&'a crate::RowCommand, Option<crate::Rect>)>,
}

impl<'a> Buttons<'a> {
    pub(super) fn new(row: Option<(&'a Target, &'a crate::Item)>) -> Self {
        let frames = row
            .and_then(|(_, item)| item.cell_commands.as_deref())
            .unwrap_or_default()
            .iter()
            .filter(|cmd| !cmd.is_separator())
            .map(|cmd| (cmd, None))
            .collect();
        Self { row, frames }
    }

    pub(super) fn visit(&mut self, key: Key, b: crate::Rect) {
        if b.width <= 0. || b.height <= 0. {
            return;
        }
        let Some((_, frame)) = self.frames.iter_mut().find(|(cmd, _)| cmd.key == key) else {
            return;
        };
        let Some(prev) = frame else {
            *frame = Some(b);
            return;
        };
        let right = (prev.x + prev.width).max(b.x + b.width);
        let bottom = (prev.y + prev.height).max(b.y + b.height);
        prev.x = prev.x.min(b.x);
        prev.y = prev.y.min(b.y);
        prev.width = right - prev.x;
        prev.height = bottom - prev.y;
    }

    pub(super) fn mount(self, cell: &Cell) {
        let Some((target, item)) = self.row else {
            return;
        };
        if item.cell_commands.is_none() {
            return;
        }
        // SAFETY: This is an AppKit accessibility role for the lifetime of the process.
        cell.setAccessibilityRole(Some(unsafe { NSAccessibilityGroupRole }));
        let height = cell.bounds().size.height;
        for (command, frame) in self.frames {
            let Some(b) = frame else {
                continue;
            };
            let y = (b.y - (24. - b.height).max(0.) / 2.).max(0.);
            let h = b.height.max(24.).min(height - y);
            if h <= 0. {
                continue;
            }
            let frame = NSRect::new(NSPoint::new(b.x, height - y - h), NSSize::new(b.width, h));
            let object =
                Button::alloc(cell.mtm()).set_ivars(rows::Command::new(target, item, command.key));
            // SAFETY: The subclass has initialized ivars and accepts the button sender.
            let button: Retained<Button> = unsafe { msg_send![super(object),initWithFrame:frame] };
            button.setBordered(false);
            button.setTitle(&NSString::new());
            button.setAccessibilityElement(true);
            // SAFETY: The accessibility role is an AppKit constant.
            button.setAccessibilityRole(Some(unsafe { NSAccessibilityButtonRole }));
            button.setAccessibilityLabel(Some(&NSString::from_str(&command.label)));
            button.setAccessibilityIdentifier(Some(&NSString::from_str(command.key)));
            button.setEnabled(item.command_enabled(command.key));
            // SAFETY: The button is its own weak target and implements this selector.
            unsafe {
                button.setTarget(Some(&button));
                button.setAction(Some(objc2::sel!(peelTemplatePress:)));
            }
            cell.addSubview(&button);
        }
        let subviews = cell.subviews().to_vec();
        let children: Vec<&AnyObject> = subviews
            .iter()
            .filter(|view| view.isAccessibilityElement())
            .map(|view| &**view as &AnyObject)
            .collect();
        // SAFETY: All referenced children belong to this cell, including after reuse.
        unsafe { cell.setAccessibilityChildren(Some(&NSArray::from_slice(&children))) };
    }
}
