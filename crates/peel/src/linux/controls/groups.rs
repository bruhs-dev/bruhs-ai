use super::Mounted;
use crate::{AccessGroup, Key, Node};
use gtk::{atk, prelude::*};
use std::{cell::Cell, collections::HashMap};

thread_local! {
    static SYNCING: Cell<bool> = const { Cell::new(false) };
}

fn role(alert: bool) -> atk::Role {
    if alert {
        atk::Role::Alert
    } else {
        atk::Role::Grouping
    }
}

pub(super) fn widget(alert: bool) -> gtk::Box {
    let group = gtk::Box::new(gtk::Orientation::Vertical, 0);
    if let Some(accessible) = group.accessible() {
        atk::prelude::AtkObjectExt::set_role(&accessible, role(alert));
    }
    group
}

pub(super) fn same(widget: &gtk::Widget, group: &AccessGroup) -> bool {
    widget.accessible().is_some_and(|accessible| {
        atk::prelude::AtkObjectExt::role(&accessible) == role(group.alert)
    })
}

pub(super) fn syncing() -> bool {
    SYNCING.with(Cell::get)
}

pub(super) fn press(button: &gtk::Button, pressed: Option<bool>) {
    let (Some(pressed), Some(toggle)) = (pressed, button.downcast_ref::<gtk::ToggleButton>())
    else {
        return;
    };
    if toggle.is_active() != pressed {
        SYNCING.with(|flag| flag.set(true));
        toggle.set_active(pressed);
        SYNCING.with(|flag| flag.set(false));
    }
}

pub(in crate::linux) fn relate<A>(nodes: &[Node<A>], mounted: &HashMap<Key, Mounted>) {
    for node in nodes {
        let Some(member) = mounted
            .get(node.key)
            .and_then(|m| m.responder().accessible())
        else {
            continue;
        };
        let group = node
            .group
            .and_then(|key| mounted.get(key))
            .and_then(|group| group.responder().accessible());
        let previous = atk::prelude::AtkObjectExt::ref_relation_set(&member)
            .and_then(|set| {
                atk::prelude::RelationSetExt::relation_by_type(&set, atk::RelationType::MemberOf)
            })
            .map(|relation| atk::prelude::RelationExt::target(&relation))
            .unwrap_or_default();
        for old in previous {
            let peel_group =
                [role(false), role(true)].contains(&atk::prelude::AtkObjectExt::role(&old));
            if peel_group && group.as_ref() != Some(&old) {
                atk::prelude::AtkObjectExt::remove_relationship(
                    &member,
                    atk::RelationType::MemberOf,
                    &old,
                );
            }
        }
        if let Some(group) = group {
            atk::prelude::AtkObjectExt::add_relationship(
                &member,
                atk::RelationType::MemberOf,
                &group,
            );
        }
    }
}
