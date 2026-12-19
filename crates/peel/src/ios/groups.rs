use super::controls::Mounted;
use crate::{Control, Key, Node};
use objc2::{msg_send, rc::Retained, runtime::AnyObject, Message};
use objc2_foundation::{MainThreadMarker, NSArray};
use objc2_ui_kit::{NSObjectUIAccessibility, UIAccessibilityContainerType, UIScrollView, UIView};
use std::collections::HashMap;

pub(super) fn view(mtm: MainThreadMarker) -> Retained<UIView> {
    let view = UIView::new(mtm);
    view.setUserInteractionEnabled(false);
    view.setIsAccessibilityElement(false, mtm);
    // SAFETY: Every UIView accepts the container type on the main thread.
    unsafe {
        let _: () = msg_send![&*view, setAccessibilityContainerType: UIAccessibilityContainerType::SemanticGroup];
    }
    view
}

fn set_elements(view: &UIView, elements: Option<&[Retained<UIView>]>) {
    let array = elements.map(|views| {
        let objects: Vec<&AnyObject> = views.iter().map(|view| -> &AnyObject { view }).collect();
        NSArray::from_slice(&objects)
    });
    // SAFETY: UIKit retains the array of live views on the main thread.
    unsafe {
        let _: () = msg_send![view, setAccessibilityElements: array.as_deref()];
    }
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
        set_elements(group.view(), Some(&members));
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
        if grouped.is_empty() {
            set_elements(container, None);
            continue;
        }
        let kept: Vec<Retained<UIView>> = container
            .subviews()
            .to_vec()
            .into_iter()
            .filter(|view| !grouped.contains(&view))
            .collect();
        set_elements(container, Some(&kept));
    }
}
