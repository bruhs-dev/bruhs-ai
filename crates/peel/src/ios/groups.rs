use super::controls::Mounted;
use crate::{Control, Key, Node};
use objc2::{rc::Retained, runtime::AnyObject, MainThreadOnly, Message};
use objc2_foundation::{MainThreadMarker, NSArray};
use objc2_ui_kit::{
    NSObjectUIAccessibility, NSObjectUIAccessibilityContainer, UIAccessibilityContainerType,
    UIScrollView, UIView,
};
use std::collections::HashMap;

pub(super) fn view(mtm: MainThreadMarker) -> Retained<UIView> {
    let view = UIView::new(mtm);
    view.setUserInteractionEnabled(false);
    view.setIsAccessibilityElement(false, mtm);
    view.setAccessibilityContainerType(UIAccessibilityContainerType::SemanticGroup, mtm);
    view
}

fn set_elements(view: &UIView, elements: &[Retained<UIView>]) {
    let objects: Vec<&AnyObject> = elements.iter().map(|view| -> &AnyObject { view }).collect();
    let array = NSArray::from_slice(&objects);
    // SAFETY: The array contains only mounted UIKit views on their main thread.
    unsafe { view.setAccessibilityElements(Some(&array), view.mtm()) };
}

pub(super) fn sync<A>(
    nodes: &[Node<A>],
    mounted: &HashMap<Key, Mounted>,
    scrolls: &HashMap<Key, Retained<UIScrollView>>,
    root: &UIView,
) {
    let mut placed: Vec<(Option<Key>, Vec<Retained<UIView>>)> = Vec::new();
    for node in nodes {
        let (Control::Group(_), Some(group)) = (&node.control, mounted.get(node.key)) else {
            continue;
        };
        let mut members: Vec<Retained<UIView>> = Vec::new();
        for member in nodes.iter().filter(|n| n.group == Some(node.key)) {
            let view = if member.scroll == node.scroll {
                mounted.get(member.key).map(|m| Message::retain(m.view()))
            } else {
                member
                    .scroll
                    .and_then(|key| scrolls.get(key))
                    .map(|scroll| -> Retained<UIView> { Message::retain(&***scroll) })
            };
            if let Some(view) = view.filter(|view| !members.contains(view)) {
                members.push(view);
            }
        }
        set_elements(group.view(), &members);
        placed.push((node.scroll, members));
    }
    let containers = std::iter::once((None, root)).chain(
        scrolls
            .iter()
            .map(|(key, scroll)| -> (Option<Key>, &UIView) { (Some(*key), scroll) }),
    );
    for (key, container) in containers {
        let grouped: Vec<&Retained<UIView>> = placed
            .iter()
            .filter(|(scroll, _)| *scroll == key)
            .flat_map(|(_, members)| members)
            .collect();
        let mut kept: Vec<Retained<UIView>> = Vec::new();
        for node in nodes.iter().filter(|node| node.header_of.is_none()) {
            let view = if node.scroll == key {
                mounted.get(node.key).map(|m| Message::retain(m.view()))
            } else if key.is_none() {
                node.scroll
                    .and_then(|id| scrolls.get(id))
                    .map(|scroll| -> Retained<UIView> { Message::retain(&***scroll) })
            } else {
                None
            };
            if let Some(view) = view.filter(|v| !grouped.contains(&v) && !kept.contains(v)) {
                kept.push(view);
            }
        }
        set_elements(container, &kept);
    }
}
