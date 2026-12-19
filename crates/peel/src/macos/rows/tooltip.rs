use objc2_app_kit::NSView;
use objc2_foundation::NSString;

pub(super) fn set(view: &NSView, rows: &crate::Rows, item: &crate::Item) {
    let tip = rows.tooltips().then(|| NSString::from_str(&item.title()));
    view.setToolTip(tip.as_deref());
}
