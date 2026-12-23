use super::style;
use crate::{Control, Item, Rect, Theme, View};
use objc2::{define_class, msg_send, rc::Retained, sel, MainThreadOnly};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSObjectProtocol, NSString};
use objc2_ui_kit::*;

define_class!(
    // SAFETY: Stateless UIKit cell queried on the main thread.
    #[unsafe(super=UITableViewCell)]
    #[name="PeelTemplateCell"]
    struct TemplateCell;

    impl TemplateCell {
        #[unsafe(method(accessibilityTraits))]
        fn traits(&self) -> UIAccessibilityTraits {
            // SAFETY: UIKit returns the base traits and owns the selected bit.
            let (traits, selected): (UIAccessibilityTraits, _) = unsafe {
                (msg_send![super(self), accessibilityTraits], UIAccessibilityTraitSelected)
            };
            if self.current_selection() {
                traits | selected
            } else {
                traits & !selected
            }
        }
    }
);

impl TemplateCell {
    fn current_selection(&self) -> bool {
        if !self.isSelected() || self.selectionStyle() == UITableViewCellSelectionStyle::None {
            return false;
        }
        let mut parent = self.superview();
        while let Some(view) = parent {
            if let Some(table) = view.downcast_ref::<UITableView>() {
                return table.indexPathForSelectedRow().is_some_and(|selected| {
                    table.indexPathForCell(self).as_ref() == Some(&selected)
                });
            }
            parent = view.superview();
        }
        false
    }
}

pub(super) fn set_expansion(view: &UIView, open: Option<bool>) {
    if view.respondsToSelector(sel!(setAccessibilityExpandedStatus:)) {
        let status = match open {
            Some(true) => UIAccessibilityExpandedStatus::Expanded,
            Some(false) => UIAccessibilityExpandedStatus::Collapsed,
            None => UIAccessibilityExpandedStatus::Unsupported,
        };
        if view.accessibilityExpandedStatus(view.mtm()) != status {
            view.setAccessibilityExpandedStatus(status, view.mtm());
        }
    }
}

pub(super) fn accessibility(cell: &UITableViewCell, item: &Item) {
    let mtm = cell.mtm();
    let label = if item.is_header() {
        item.label.as_ref().into()
    } else {
        item.display_text(", ")
    };
    let value = item
        .disclosure
        .map(|open| NSString::from_str(if open { "Expanded" } else { "Collapsed" }));
    // SAFETY: UIKit owns these process-lifetime accessibility traits.
    let traits = unsafe {
        if item.is_disclosure() {
            UIAccessibilityTraitButton
        } else if item.heading {
            UIAccessibilityTraitHeader
        } else {
            UIAccessibilityTraitNone
        }
    };
    cell.setIsAccessibilityElement(true, mtm);
    cell.setAccessibilityLabel(Some(&NSString::from_str(&label)), mtm);
    cell.setAccessibilityValue(value.as_deref(), mtm);
    cell.setAccessibilityTraits(traits, mtm);
    set_expansion(cell, item.disclosure);
}

pub(super) fn render(
    table: &UITableView,
    layout: View<()>,
    item: &Item,
    theme: Theme,
    height: f64,
    shows_selection: bool,
    selection: Option<crate::SelectionStyle>,
) -> Retained<UITableViewCell> {
    let mtm = table.mtm();
    let key = NSString::from_str("PeelTemplate");
    let cell = table
        .dequeueReusableCellWithIdentifier(&key)
        .unwrap_or_else(|| {
            // SAFETY: TemplateCell inherits UITableViewCell’s designated initializer.
            let cell: Retained<TemplateCell> = unsafe {
                msg_send![TemplateCell::alloc(mtm), initWithStyle: UITableViewCellStyle::Default, reuseIdentifier: &*key]
            };
            cell.into_super()
        });
    if shows_selection && !item.is_header() {
        const SELECTION: isize = 105;
        cell.setSelectionStyle(UITableViewCellSelectionStyle::Default);
        let selected = cell
            .selectedBackgroundView()
            .filter(|view| view.tag() == SELECTION)
            .unwrap_or_else(|| {
                let view = UIView::new(mtm);
                view.setTag(SELECTION);
                view
            });
        let highlight = selection.unwrap_or(crate::SelectionStyle {
            fill: theme.selection,
            radius: 0,
        });
        selected.setBackgroundColor(Some(&style::color(highlight.fill)));
        selected
            .layer()
            .setCornerRadius(f64::from(highlight.radius));
        cell.setSelectedBackgroundView(Some(&selected));
    } else {
        cell.setSelectionStyle(UITableViewCellSelectionStyle::None);
        cell.setSelectedBackgroundView(None);
    }
    accessibility(&cell, item);
    cell.setBackgroundColor(Some(&style::color(theme.window)));
    let content = cell.contentView();
    let children = content.subviews().to_vec();
    let mut old = children.iter().filter(|child| child.tag() == 101);
    let mut backgrounds = Vec::new();
    let rect = Rect {
        width: table.bounds().size.width,
        height,
        ..Rect::default()
    };
    layout.place(
        rect,
        &mut backgrounds,
        None,
        Default::default(),
        &mut Vec::new(),
        &mut |_, control, b, _| {
            let Control::Label {
                text,
                rich,
                style: hints,
                ..
            } = control
            else {
                return;
            };
            let hints = hints.unwrap_or_default();
            let frame = CGRect::new(CGPoint::new(b.x, b.y), CGSize::new(b.width, b.height));
            let previous = old.next();
            let view: Retained<UIView> = if let Some(icon) = hints.image {
                let image = previous
                    .and_then(|v| v.clone().downcast::<UIImageView>().ok())
                    .unwrap_or_else(|| UIImageView::new(mtm));
                image.setContentMode(UIViewContentMode::ScaleAspectFit);
                let template = style::image(icon)
                    .map(|i| i.imageWithRenderingMode(UIImageRenderingMode::AlwaysTemplate));
                image.setImage(template.as_deref());
                // SAFETY: The UIKit setter retains its tint.
                unsafe { image.setTintColor(hints.text.foreground.map(style::color).as_deref()) };
                image.into_super()
            } else {
                let label = previous
                    .and_then(|v| v.clone().downcast::<UILabel>().ok())
                    .unwrap_or_else(|| UILabel::new(mtm));
                style::label(
                    &label,
                    &NSString::from_str(&text),
                    rich.as_ref(),
                    &hints,
                    Some(theme),
                );
                label.setNumberOfLines(isize::from(hints.cell_lines.unwrap_or(1).max(1)));
                label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
                label.into_super()
            };
            if let Some(prev) = previous.filter(|v| !std::ptr::eq(&***v, &*view)) {
                prev.removeFromSuperview();
            }
            if view.superview().is_none() {
                view.setTag(101);
                content.addSubview(&view);
            }
            view.setFrame(frame);
        },
    );
    for excess in old {
        excess.removeFromSuperview();
    }
    let mut reused = children.iter().filter(|child| child.tag() == 102);
    for (index, background) in backgrounds.iter().enumerate() {
        let view = reused.next().cloned().unwrap_or_else(|| {
            let view = UIView::new(mtm);
            view.setTag(102);
            view.setUserInteractionEnabled(false);
            view.setIsAccessibilityElement(false, mtm);
            content.insertSubview_atIndex(
                &view,
                isize::try_from(index).expect("cell layer count fits NSInteger"),
            );
            view
        });
        super::place_background(&view, background, CGPoint::default());
    }
    for excess in reused {
        excess.removeFromSuperview();
    }
    cell
}
