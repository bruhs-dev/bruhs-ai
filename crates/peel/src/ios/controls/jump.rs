use super::*;

pub(super) struct Jump {
    button: Retained<UIButton>,
    spec: &'static crate::ScrollToEnd,
}

impl Jump {
    fn position(&self, view: &UIScrollView) {
        let bounds = view.bounds();
        let y = bounds.origin.y.max(0.);
        let distance = view.contentSize().height - bounds.size.height - y;
        let hidden = distance <= f64::from(self.spec.distance)
            || bounds.size.height < 44.
            || bounds.size.width < 44.;
        if self.button.isHidden() != hidden {
            self.button.setHidden(hidden);
        }
        if !hidden {
            self.button.setFrame(CGRect::new(
                CGPoint::new(
                    bounds.origin.x + (bounds.size.width - 44.) / 2.,
                    bounds.origin.y + bounds.size.height - 44.,
                ),
                CGSize::new(44., 44.),
            ));
        }
    }
}

impl Target {
    pub(super) fn position_jump(&self, view: &UIScrollView) {
        if let Some(jump) = self.ivars().jump.borrow().as_ref() {
            jump.position(view);
        }
    }

    pub(super) fn sync_jump(
        &self,
        view: &UITextView,
        spec: Option<&'static crate::ScrollToEnd>,
        restyle: bool,
    ) {
        let slot = &self.ivars().jump;
        let Some(spec) = spec else {
            if let Some(old) = slot.take() {
                old.button.removeFromSuperview();
            }
            return;
        };
        if restyle
            || slot
                .borrow()
                .as_ref()
                .is_none_or(|old| !std::ptr::eq(spec, old.spec))
        {
            if let Some(old) = slot.take() {
                old.button.removeFromSuperview();
            }
            let button = UIButton::buttonWithType(UIButtonType::Custom, self.mtm());
            super::transcript_button(&button);
            button.setAccessibilityIdentifier(Some(&NSString::from_str("scroll-to-end")));
            button.setAccessibilityLabel(Some(&NSString::from_str(spec.name)), self.mtm());
            let theme = self.ivars().theme.get();
            super::super::style::button(
                &button,
                spec.name,
                &crate::ControlStyle {
                    text: theme.map(|t| t.body).unwrap_or_default(),
                    image: Some(spec.icon),
                    icon_only: true,
                    fill: theme.map(|t| t.surface),
                    border: theme.and_then(|t| t.secondary.foreground),
                    radius: 22,
                    ..Default::default()
                },
            );
            // SAFETY: Mounted retains the delegate while the button is live.
            unsafe {
                button.addTarget_action_forControlEvents(
                    Some(self),
                    sel!(peelScrollToEnd:),
                    UIControlEvents::TouchUpInside,
                );
            }
            view.addSubview(&button);
            slot.replace(Some(Jump { button, spec }));
        }
        if let Some(jump) = slot.borrow().as_ref() {
            view.bringSubviewToFront(&jump.button);
            jump.position(view);
        }
    }
}
