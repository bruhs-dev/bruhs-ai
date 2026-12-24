const BOTTOM: u16 = 22;

pub(super) struct DesktopPage(pub(super) peel::DocumentId);

impl Default for DesktopPage {
    fn default() -> Self {
        Self(peel::DocumentId::with_layout(peel::DocumentLayout {
            spaces_take_room: true,
            top: crate::details::PADDING,
            bottom: BOTTOM,
        }))
    }
}
