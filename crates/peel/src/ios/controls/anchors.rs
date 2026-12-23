use super::{Target, UIControlEvents};
use crate::{TextAction, TextDecoration, TextSnapshot};
use objc2::{rc::Retained, sel, MainThreadOnly};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSRange, NSString};
use objc2_ui_kit::{
    NSObjectUIAccessibility, UIButton, UIButtonType, UIImage, UIImageView, UITextInput, UITextView,
    UIView, UIViewContentMode,
};
use std::cell::{Cell, RefCell};

#[derive(Default)]
pub(super) struct Anchors {
    caption_scale: Cell<f64>,
    controls: RefCell<Vec<Retained<UIButton>>>,
    expanded: RefCell<std::collections::BTreeSet<usize>>,
    headers: RefCell<Vec<super::snippets::Header>>,
    fills: RefCell<Vec<Retained<UIView>>>,
    marks: RefCell<Vec<Retained<UIImageView>>>,
    labels: RefCell<Vec<Retained<UIView>>>,
}

impl Anchors {
    pub(super) fn sync<A>(
        &self,
        view: &UITextView,
        target: &Target,
        actions: &[TextAction<A>],
        text: &TextSnapshot,
        layout_changed: bool,
    ) {
        let mut buttons = self.controls.borrow_mut();
        let unchanged = buttons.len() == actions.len()
            && buttons
                .iter()
                .zip(actions)
                .all(|(button, a)| u64::try_from(button.tag()) == Ok(a.id()));
        let scale = super::super::text_scale().clamp(1., 2.2);
        let rescaled = (self.caption_scale.replace(scale) - scale).abs() > f64::EPSILON;
        if unchanged && !layout_changed && !rescaled {
            return;
        }
        let spacing_changed = super::super::style::fit_buttons(
            view,
            text,
            actions,
            &mut self.expanded.borrow_mut(),
            layout_changed,
        );
        let layout_changed = layout_changed || spacing_changed;
        let accessible = actions.is_empty() && !text.has_snippets();
        view.setIsAccessibilityElement(accessible, view.mtm());
        if !unchanged || rescaled {
            let retained = actions.len().min(buttons.len());
            for button in buttons.drain(retained..) {
                button.removeFromSuperview();
            }
            let mtm = view.mtm();
            for (index, a) in actions.iter().enumerate() {
                if let Some(previous) = buttons.get(index) {
                    if u64::try_from(previous.tag()) == Ok(a.id()) {
                        if rescaled {
                            scale_caption(previous, a, scale);
                        }
                        continue;
                    }
                    previous.removeFromSuperview();
                }
                let button = UIButton::buttonWithType(UIButtonType::Custom, mtm);
                super::transcript_button(&button);
                button.setTag(isize::try_from(a.id()).expect("action ID fits NSInteger"));
                let mut label = a.name.as_str();
                if let Some(b) = &a.button {
                    super::super::style::button(&button, &a.name, &b.style);
                    if scale > 1. {
                        scale_caption(&button, a, scale);
                    }
                    label = b.style.accessibility_label.as_deref().unwrap_or(label);
                }
                button.setAccessibilityLabel(Some(&NSString::from_str(label)), mtm);
                if let Some(open) = a.expanded {
                    super::super::cells::set_expansion(&button, Some(open));
                    let value = NSString::from_str(if open { "Expanded" } else { "Collapsed" });
                    button.setAccessibilityValue(Some(&value), mtm);
                }
                // SAFETY: Mounted retains this delegate, which implements
                // peelTextPress: for UIButton senders, while the view is live.
                unsafe {
                    button.addTarget_action_forControlEvents(
                        Some(target),
                        sel!(peelTextPress:),
                        UIControlEvents::TouchUpInside,
                    )
                };
                view.addSubview(&button);
                if let Some(slot) = buttons.get_mut(index) {
                    *slot = button;
                } else {
                    buttons.push(button);
                }
            }
        }

        view.layoutIfNeeded();
        let start = view.beginningOfDocument();
        let caret = |unit| {
            let position = view.positionFromPosition_offset(&start, isize::try_from(unit).ok()?)?;
            Some(view.caretRectForPosition(&position))
        };
        let width = view.bounds().size.width;
        let mut labels = self.labels.borrow_mut();
        for old in labels.drain(..) {
            old.removeFromSuperview();
        }
        if !accessible {
            let source = view.textStorage().string();
            for range in crate::text::uncovered(actions, text.utf16_len()) {
                let name = source.substringWithRange(NSRange::new(range.start, range.len()));
                let name = name.to_string();
                if name.trim().is_empty() {
                    continue;
                }
                let (Some(first), Some(last)) = (caret(range.start), caret(range.end)) else {
                    continue;
                };
                let label = UIView::new(view.mtm());
                label.setUserInteractionEnabled(false);
                label.setIsAccessibilityElement(true, view.mtm());
                label.setAccessibilityLabel(Some(&NSString::from_str(name.trim())), view.mtm());
                let h = last.origin.y + last.size.height - first.origin.y;
                label.setFrame(CGRect::new(
                    CGPoint::new(0., first.origin.y),
                    CGSize::new(width, h.max(1.)),
                ));
                view.addSubview(&label);
                labels.push(label);
            }
        }
        drop(labels);
        if layout_changed {
            let mut fills = self.fills.borrow_mut();
            let mut marks = self.marks.borrow_mut();
            let mut used = 0;
            let mut marked = 0;
            let spans = crate::text::decorated_spans(&text.suffix_runs(0));
            for (range, p) in spans {
                let Some(decoration) = p.decoration else {
                    continue;
                };
                let end = if p.header_height != 0 {
                    let Some(block) = text.snippet_at(range.start) else {
                        continue;
                    };
                    if range.start != block.utf16.start {
                        continue;
                    }
                    block.utf16.end
                } else {
                    text_end(&view.textStorage().string(), range.clone())
                };
                let (Some(first), Some(last)) = (caret(range.start), caret(end)) else {
                    continue;
                };
                if let TextDecoration::Image {
                    image,
                    height,
                    gap,
                    fill,
                } = decoration
                {
                    let x = 5. + crate::text::least_inset(width - 10., p);
                    let w = (width - 5. - f64::from(p.end_inset) - x).max(0.);
                    let h = f64::from(height);
                    let frame = CGRect::new(
                        CGPoint::new(x, last.origin.y + last.size.height + f64::from(gap)),
                        CGSize::new(w, h),
                    );
                    if marked == marks.len() {
                        let mark = UIImageView::new(view.mtm());
                        mark.setUserInteractionEnabled(false);
                        view.addSubview(&mark);
                        marks.push(mark);
                    }
                    let mark = &marks[marked];
                    mark.setContentMode(UIViewContentMode::ScaleAspectFit);
                    mark.setImage(picture(image).as_deref());
                    mark.setBackgroundColor(fill.map(super::color).as_deref());
                    mark.layer().setCornerRadius(6.);
                    mark.setClipsToBounds(true);
                    mark.setFrame(frame);
                    marked += 1;
                    continue;
                }
                let glyph = match decoration {
                    TextDecoration::RasterIcon(png, size, gap, color) => {
                        let icon = super::super::style::image(crate::Raster {
                            png,
                            scale: std::num::NonZeroU8::MIN,
                        })
                        .map(|i| {
                            i.imageWithRenderingMode(
                                objc2_ui_kit::UIImageRenderingMode::AlwaysTemplate,
                            )
                        });
                        Some((
                            icon,
                            color,
                            first,
                            first.origin.x - f64::from(gap) - f64::from(size),
                            size,
                        ))
                    }
                    TextDecoration::Disclosure {
                        color,
                        gap,
                        size,
                        open,
                    } => {
                        let name = if open {
                            "chevron.down"
                        } else {
                            "chevron.right"
                        };
                        let icon = UIImage::systemImageNamed(&NSString::from_str(name));
                        Some((icon, color, last, last.origin.x + f64::from(gap), size))
                    }
                    _ => None,
                };
                if let Some((icon, tint, line, x, size)) = glyph {
                    let size = f64::from(size);
                    let frame = CGRect::new(
                        CGPoint::new(x, line.origin.y + (line.size.height - size) * 0.5),
                        CGSize::new(size, size),
                    );
                    if marked == marks.len() {
                        let mark = UIImageView::new(view.mtm());
                        mark.setUserInteractionEnabled(false);
                        mark.setContentMode(UIViewContentMode::ScaleAspectFit);
                        view.addSubview(&mark);
                        marks.push(mark);
                    }
                    let mark = &marks[marked];
                    mark.setContentMode(UIViewContentMode::ScaleAspectFit);
                    mark.setBackgroundColor(None);
                    mark.layer().setCornerRadius(0.);
                    mark.setImage(icon.as_deref());
                    // SAFETY: UIImageView retains the color for template rendering.
                    unsafe { mark.setTintColor(Some(&super::color(tint))) };
                    mark.setFrame(frame);
                    marked += 1;
                    continue;
                }
                let (frame, color, radius, border) = match decoration {
                    TextDecoration::Rule { color, gap } => {
                        let x = last.origin.x + f64::from(gap);
                        let y = (last.origin.y + last.size.height * 0.5).round();
                        (
                            CGRect::new(
                                CGPoint::new(x, y),
                                CGSize::new((width - x - 5.).max(0.), 1.),
                            ),
                            color,
                            0.,
                            None,
                        )
                    }
                    TextDecoration::Background {
                        color,
                        radius,
                        padding_x,
                        padding_y,
                        border,
                    } => {
                        let scale = super::super::style::bubble_scale(p, width - 10.);
                        let start =
                            5. + crate::text::least_inset(width - 10., p) - f64::from(padding_x);
                        let x = if p.right_aligned {
                            (first.origin.x - f64::from(padding_x) * scale).max(start)
                        } else {
                            start
                        };
                        let right =
                            (width - 5. - f64::from(p.end_inset) + f64::from(padding_x)).min(width);
                        let padding = f64::from(padding_y) * scale;
                        let y = first.origin.y - padding - f64::from(p.header_height);
                        let h = last.origin.y + last.size.height + padding - y;
                        (
                            CGRect::new(
                                CGPoint::new(x.max(0.), y),
                                CGSize::new((right - x.max(0.)).max(0.), h),
                            ),
                            color,
                            f64::from(radius) * scale,
                            border,
                        )
                    }
                    TextDecoration::Disclosure { .. }
                    | TextDecoration::RasterIcon(..)
                    | TextDecoration::Icon { .. }
                    | TextDecoration::Image { .. } => continue,
                };
                if used == fills.len() {
                    let fill = UIView::new(view.mtm());
                    fill.setUserInteractionEnabled(false);
                    view.insertSubview_atIndex(&fill, 0);
                    fills.push(fill);
                }
                let fill = &fills[used];
                fill.setFrame(frame);
                fill.setBackgroundColor(Some(&super::color(color)));
                corners(fill, radius, p.right_aligned && border.is_none());
                fill.layer()
                    .setBorderWidth(if border.is_some() { 1. } else { 0. });
                if let Some(ink) = border {
                    // SAFETY: The color is created and read on the UIKit thread.
                    let stroke = unsafe { super::color(ink).CGColor() };
                    fill.layer().setBorderColor(Some(&stroke));
                }
                used += 1;
            }
            for old in fills.drain(used..) {
                old.removeFromSuperview();
            }
            for old in marks.drain(marked..) {
                old.removeFromSuperview();
            }
        }
        for (button, a) in buttons.iter().zip(actions) {
            let (Some(first), Some(last)) = (caret(a.utf16.start), caret(a.utf16.end)) else {
                button.setHidden(true);
                continue;
            };
            button.setHidden(false);
            let frame = if let Some(b) = &a.button {
                let inset = 5. + f64::from(b.offset);
                let available = (width - 2. * inset).max(0.);
                let mut w = b.width.map_or(available, f64::from);
                if scale > 1. && b.width.is_some() && !b.style.icon_only {
                    let needed = button.intrinsicContentSize().width.ceil() + 8.;
                    w = w.max(needed).min(available);
                }
                let x = if b.trailing { width - inset - w } else { inset };
                let y = first.origin.y + (first.size.height - 44.) / 2.;
                CGRect::new(CGPoint::new(x, y), CGSize::new(w, 44.))
            } else {
                let h = last.origin.y + last.size.height - first.origin.y;
                CGRect::new(
                    CGPoint::new(0., first.origin.y),
                    CGSize::new(width, h.max(1.)),
                )
            };
            button.setFrame(frame);
        }
        let mut headers = self.headers.borrow_mut();
        let mut count = 0;
        text.visit_snippets(0..text.utf16_len(), |index, block| {
            let Some(first) = caret(block.utf16.start) else {
                return;
            };
            if headers.len() == count {
                headers.push(super::snippets::Header::new(view, index, block.clone()));
            }
            headers[count].place(view, &block, first.origin.y);
            count += 1;
        });
        headers.truncate(count);
    }
}

fn corners(fill: &UIView, radius: f64, bubble: bool) {
    use objc2_quartz_core::CACornerMask;
    const SMALL: f64 = 6.;
    let layer = fill.layer();
    layer.setCornerRadius(radius);
    if !bubble || radius <= SMALL {
        if fill.maskView().is_some() {
            fill.setMaskView(None);
            layer.setMaskedCorners(CACornerMask::all());
        }
        return;
    }
    let bounds = fill.bounds();
    if let Some(mask) = fill.maskView() {
        if mask.frame() != bounds {
            mask.setFrame(bounds);
        }
        return;
    }
    let corner = CACornerMask::LayerMaxXMaxYCorner;
    layer.setMaskedCorners(CACornerMask::all() - corner);
    let mask = UIView::new(fill.mtm());
    mask.setUserInteractionEnabled(false);
    mask.setIsAccessibilityElement(false, fill.mtm());
    mask.setBackgroundColor(Some(&objc2_ui_kit::UIColor::blackColor()));
    mask.setFrame(bounds);
    mask.layer().setMaskedCorners(corner);
    mask.layer().setCornerRadius(SMALL);
    fill.setMaskView(Some(&mask));
}

fn scale_caption<A>(button: &UIButton, action: &TextAction<A>, scale: f64) {
    let Some(b) = &action.button else { return };
    if b.width.is_none() || b.style.icon_only {
        return;
    }
    if let Some(title) = button.titleLabel() {
        let face = super::super::style::font(b.style.text);
        let size = f64::from(b.style.text.size.max(1)) * scale;
        // SAFETY: The button owns its title on the UIKit thread and the label retains the font.
        unsafe { title.setFont(Some(&face.fontWithSize(size))) };
        button.invalidateIntrinsicContentSize();
    }
}

fn picture(image: crate::DocumentImage) -> Option<Retained<UIImage>> {
    thread_local! {
        static PICTURES: RefCell<std::collections::HashMap<u32, Option<Retained<UIImage>>>> =
            RefCell::default();
    }
    PICTURES.with_borrow_mut(|pictures| {
        if let Some(known) = pictures.get(&image.index()) {
            return known.clone();
        }
        pictures.retain(|known, _| crate::DocumentImage::from_index(*known).is_some());
        let decoded = image.bytes().and_then(|bytes| {
            UIImage::imageWithData_scale(&objc2_foundation::NSData::with_bytes(&bytes), 1.)
        });
        pictures.insert(image.index(), decoded.clone());
        decoded
    })
}

fn text_end(source: &NSString, range: std::ops::Range<usize>) -> usize {
    let mut end = range.end.min(source.length());
    while end > range.start && source.characterAtIndex(end - 1) == u16::from(b'\n') {
        end -= 1;
    }
    end
}
