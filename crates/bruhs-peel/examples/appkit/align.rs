use objc2::rc::Retained;
use objc2_app_kit::{
    NSAccessibility, NSButton, NSFont, NSFontAttributeName, NSLinkAttributeName, NSTextView, NSView,
};
use objc2_foundation::{NSPoint, NSRange, NSRect, NSString};

const SLACK: f64 = 1.;
const GPUI_CHEVRON_DROP: f64 = 0.5;

pub(super) struct Press {
    pub button: Retained<NSButton>,
    pub at: usize,
}

fn glyph_box(view: &NSTextView, at: usize) -> NSRect {
    // SAFETY: The attached view owns these objects and the caller passes a character it contains.
    let (layout, container) = unsafe {
        (
            view.layoutManager().expect("layout"),
            view.textContainer().expect("container"),
        )
    };
    let glyph = layout.glyphIndexForCharacterAtIndex(at);
    let mut rect =
        layout.boundingRectForGlyphRange_inTextContainer(NSRange::new(glyph, 1), &container);
    let origin = view.textContainerOrigin();
    rect.origin.x += origin.x;
    rect.origin.y += origin.y;
    rect
}

pub(super) fn line_y(view: &NSTextView, at: usize) -> f64 {
    glyph_box(view, at).origin.y
}

pub(super) fn find(view: &NSTextView, needle: &str) -> usize {
    let text = view.string().to_string();
    let at = text
        .find(needle)
        .unwrap_or_else(|| panic!("missing {needle:?} in {text:?}"));
    text[..at].encode_utf16().count()
}

pub(super) fn presses(view: &NSTextView) -> Vec<Press> {
    // SAFETY: The attached view owns its storage on this thread.
    let storage = unsafe { view.textStorage() }.expect("storage");
    let mut links = std::collections::HashMap::new();
    let mut at = 0;
    while at < storage.length() {
        let mut range = NSRange::new(0, 0);
        // SAFETY: The index is in bounds and the range outlives the call.
        let link = unsafe {
            storage.attribute_atIndex_effectiveRange(NSLinkAttributeName, at, &mut range)
        };
        if let Some(link) = link.and_then(|v| v.downcast::<NSString>().ok()) {
            links.entry(link.to_string()).or_insert(at);
        }
        at = (range.location + range.length).max(at + 1);
    }
    view.subviews()
        .to_vec()
        .into_iter()
        .filter_map(|child| child.downcast::<NSButton>().ok())
        .filter(|button| !button.isHidden())
        .filter_map(|button| {
            let id = u64::from_ne_bytes(button.tag().to_ne_bytes());
            let at = *links.get(&format!("peel:{id}"))?;
            Some(Press { button, at })
        })
        .collect()
}

pub(super) fn check(view: &NSTextView, stage: &str) {
    let window = view.window().expect("window");
    let content = window.contentView().expect("content");
    content.displayIfNeeded();
    let all = presses(view);
    let mut worst = 0f64;
    for Press { button, at } in &all {
        let name = button
            .accessibilityLabel()
            .map(|name| name.to_string())
            .unwrap_or_default();
        let text = glyph_box(view, *at);
        let frame = button.frame();
        let off = (frame.origin.y - text.origin.y)
            .abs()
            .max((frame.origin.x - text.origin.x).abs());
        worst = worst.max(off);
        assert!(
            off <= SLACK,
            "{name:?} left its text at {stage}: button {frame:?}, text {text:?}"
        );
        let spoken = button.accessibilityFrame();
        let shown = window.convertRectToScreen(button.convertRect_toView(button.bounds(), None));
        assert!(
            (spoken.mid().y - shown.mid().y).abs() <= SLACK
                && (spoken.mid().x - shown.mid().x).abs() <= SLACK
                && (spoken.size.height - shown.size.height).abs() <= 2. * SLACK + 0.01,
            "{name:?} is announced at {spoken:?} but shown at {shown:?} at {stage}"
        );
        if button.isAccessibilityElement() {
            let middle = NSPoint::new(
                text.origin.x + text.size.width / 2.,
                text.origin.y + text.size.height / 2.,
            );
            let visible = view.visibleRect();
            let seen = middle.y > visible.origin.y + 1.
                && middle.y < visible.origin.y + visible.size.height - 1.;
            if seen {
                let hit = content.hitTest(view.convertPoint_toView(middle, None));
                assert!(
                    hit.is_some_and(|hit| hit.isDescendantOf(button)
                        || hit
                            .accessibilityIdentifier()
                            .is_some_and(|id| id.to_string() == "scroll-to-end")),
                    "clicking the {name:?} text missed its action at {stage}"
                );
            }
        }
    }
    println!(
        "Aligned {} document actions at {stage}, worst {worst:.2} pt",
        all.len()
    );
}

fn cap_middle(view: &NSTextView, at: usize) -> f64 {
    // SAFETY: The attached view owns its text system and the caller passes a character it contains.
    unsafe {
        let layout = view.layoutManager().expect("layout");
        let glyph = layout.glyphIndexForCharacterAtIndex(at);
        let line =
            layout.lineFragmentRectForGlyphAtIndex_effectiveRange(glyph, std::ptr::null_mut());
        let font = view
            .textStorage()
            .expect("storage")
            .attribute_atIndex_effectiveRange(NSFontAttributeName, at, std::ptr::null_mut())
            .expect("font")
            .downcast::<NSFont>()
            .expect("font type");
        view.textContainerOrigin().y + line.origin.y + layout.locationForGlyphAtIndex(glyph).y
            - font.capHeight() / 2.
    }
}

pub(super) fn check_chevrons(view: &NSTextView, stage: &str) {
    for Press { button, at } in presses(view) {
        let name = button
            .accessibilityLabel()
            .map(|name| name.to_string())
            .unwrap_or_default();
        if !name.ends_with(" activity") {
            continue;
        }
        let Some(middle) = chevron_middle(&button) else {
            panic!("{name:?} has no chevron at {stage}")
        };
        let painted = button.frame().origin.y + middle;
        let label = cap_middle(view, at) + GPUI_CHEVRON_DROP;
        println!("Chevron {name:?} at {stage}: {painted:.2}, expected {label:.2}");
        assert!(
            (painted - label).abs() <= 0.5,
            "{name:?} chevron missed its label at {stage}: {painted} beside {label}"
        );
    }
}

fn chevron_middle(button: &NSView) -> Option<f64> {
    let bounds = button.bounds();
    let image = button.bitmapImageRepForCachingDisplayInRect(bounds)?;
    button.cacheDisplayInRect_toBitmapImageRep(bounds, &image);
    let (width, height) = (image.pixelsWide(), image.pixelsHigh());
    let scale = f64::from(i32::try_from(height).ok()?) / bounds.size.height;
    let mut total = 0f64;
    let mut weighted = 0f64;
    for y in 0..height {
        for x in (width - 26).max(0)..width {
            let ink = image.colorAtX_y(x, y).map_or(0., |c| c.alphaComponent());
            total += ink;
            weighted += ink * (f64::from(i32::try_from(y).ok()?) + 0.5);
        }
    }
    (total > 0.).then(|| weighted / total / scale)
}
