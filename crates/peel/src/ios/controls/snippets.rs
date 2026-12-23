use super::*;
use crate::{Snippet, TextStyle};
use objc2_foundation::NSObjectNSDelayedPerforming;
use std::time::{Duration, Instant};

struct State {
    block: RefCell<Snippet>,
    copied: RefCell<Option<(Instant, Retained<NSString>)>>,
    #[cfg(feature = "test-support")]
    board: RefCell<Option<Retained<UIPasteboard>>>,
}

define_class!(
    // SAFETY: UIKit owns the main-thread button. Its target reads only the attached document.
    #[unsafe(super=UIButton)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelUIKitSnippetCopy"]
    #[ivars=State]
    struct CopyButton;

    impl CopyButton {
        #[unsafe(method(peelCopySnippet:))]
        fn copy_snippet(&self, _: &UIButton) {
            let Some(parent) = self.superview() else { return };
            let Some(view) = parent.downcast_ref::<UITextView>() else { return };
            let range = self.ivars().block.borrow().utf16.clone();
            let text = view.textStorage().string();
            if range.is_empty() || range.end > text.length() { return }
            let source = text.substringWithRange(NSRange::new(range.start,range.len()));
            #[cfg(feature = "test-support")]
            let board = self.ivars().board.borrow().clone().unwrap_or_else(UIPasteboard::generalPasteboard);
            #[cfg(not(feature = "test-support"))]
            let board = UIPasteboard::generalPasteboard();
            // SAFETY: The pasteboard copies the string on the main thread.
            unsafe { board.setString(Some(&source)) };
            let delay = Duration::from_millis(1500);
            self.ivars().copied.replace(Some((Instant::now() + delay, source)));
            self.label();
            // SAFETY: UIKit gets an NSString announcement and the run loop retains this target until reset.
            unsafe {
                UIAccessibilityPostNotification(UIAccessibilityAnnouncementNotification, self.accessibilityLabel(self.mtm()).as_deref().map(|name| name.as_ref()));
                self.performSelector_withObject_afterDelay(sel!(peelResetSnippet:), None, delay.as_secs_f64());
            }
        }

        #[cfg(feature = "test-support")]
        #[unsafe(method(peelUseTestBoard:))]
        fn use_board(&self, board: &UIPasteboard) {
            use objc2::Message;
            self.ivars().board.replace(Some(board.retain()));
        }

        #[unsafe(method(peelResetSnippet:))]
        fn reset(&self, _: Option<&objc2::runtime::AnyObject>) {
            if self.ivars().copied.borrow().as_ref().is_some_and(|(until,_)| Instant::now() >= *until) {
                self.ivars().copied.take();
                self.label();
            }
        }
    }
);

impl CopyButton {
    fn label(&self) {
        let block = self.ivars().block.borrow();
        let verb = if self.ivars().copied.borrow().is_some() {
            "Copied"
        } else {
            "Copy"
        };
        let suffix = if block.partial { " so far" } else { "" };
        let name = if block.label == "Code" {
            format!("{verb} code{suffix}")
        } else {
            format!("{verb} {} code{suffix}", block.label)
        };
        self.setTitle_forState(
            Some(&NSString::from_str(&format!("{verb}{suffix}"))),
            UIControlState::Normal,
        );
        self.setAccessibilityLabel(Some(&NSString::from_str(&name)), self.mtm());
    }
}

pub(super) struct Header {
    language: Retained<UILabel>,
    copy: Retained<CopyButton>,
}

impl Header {
    pub(super) fn new(view: &UITextView, index: usize, block: Snippet) -> Self {
        let mtm = view.mtm();
        let object = CopyButton::alloc(mtm).set_ivars(State {
            block: RefCell::new(block),
            copied: RefCell::default(),
            #[cfg(feature = "test-support")]
            board: RefCell::default(),
        });
        // SAFETY: UIButton inherits initWithFrame: and the initialized button implements the action.
        let copy: Retained<CopyButton> = unsafe {
            let button: Retained<CopyButton> =
                msg_send![super(object), initWithFrame: CGRect::default()];
            button.addTarget_action_forControlEvents(
                Some(&button),
                sel!(peelCopySnippet:),
                UIControlEvents::TouchUpInside,
            );
            button
        };
        copy.setAccessibilityIdentifier(Some(&NSString::from_str(&format!(
            "copy-snippet-{index}"
        ))));
        super::transcript_button(&copy);
        copy.label();
        let language = UILabel::new(mtm);
        language.setIsAccessibilityElement(false, mtm);
        language.setUserInteractionEnabled(false);
        view.addSubview(&language);
        view.addSubview(&copy);
        Self { language, copy }
    }

    pub(super) fn place(&self, view: &UITextView, block: &Snippet, top: f64) {
        let state = self.copy.ivars();
        let replaced = state.copied.borrow().as_ref().is_some_and(|(_, copied)| {
            let current = view.textStorage().string();
            let range = &block.utf16;
            range.end > current.length()
                || current.substringWithRange(NSRange::new(range.start, range.len())) != *copied
        });
        if *state.block.borrow() != *block || replaced {
            state.block.replace(block.clone());
            state.copied.take();
            self.copy.label();
        }
        let style = TextStyle {
            size: 14,
            ..block.style
        };
        let ink = style.foreground.map_or_else(UIColor::labelColor, color);
        let pad = view.textContainer().lineFragmentPadding();
        let x = pad + f64::from(block.inset);
        let end = view.bounds().size.width - pad - f64::from(block.end_inset);
        let width = (end - x).max(0.);
        let base = if block.partial { 128. } else { 72. };
        let mut scale = super::super::text_scale().clamp(1., 2.);
        let mut face = font(style);
        self.language
            .setText(Some(&NSString::from_str(block.label)));
        // SAFETY: Both labels retain their font and color. All three are UIKit objects on this thread.
        unsafe {
            self.language.setTextColor(Some(&ink));
            self.language.setFont(Some(&face));
            if scale > 1. {
                let needed = self.language.intrinsicContentSize().width + base;
                scale = scale.min(((width - 7.) / needed).max(1.));
                face = face.fontWithSize(f64::from(style.size) * scale);
                self.language.setFont(Some(&face));
            }
            if let Some(title) = self.copy.titleLabel() {
                title.setFont(Some(&face));
            }
        }
        self.copy
            .setTitleColor_forState(Some(&ink), UIControlState::Normal);
        let height = f64::from(Snippet::HEADER_HEIGHT);
        let button = width.min((base * scale).ceil());
        let y = top - height;
        self.language.setFrame(CGRect::new(
            CGPoint::new(x, y),
            CGSize::new((width - button - 6.).max(0.), height),
        ));
        self.copy.setFrame(CGRect::new(
            CGPoint::new(end - button, y),
            CGSize::new(button, height),
        ));
        view.bringSubviewToFront(&self.copy);
    }
}

impl Drop for Header {
    fn drop(&mut self) {
        self.language.removeFromSuperview();
        self.copy.removeFromSuperview();
    }
}
