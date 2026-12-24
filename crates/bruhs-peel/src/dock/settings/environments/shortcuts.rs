use super::linking::{act, Change, Kind};
use super::view::{control, Row};
use super::*;
use crate::dock::keyboard::{linked, menu_key};
use crate::dock::settings::parts::{buttons, card, page_style, Setting, Style, SMALL};
use linked::Links;

pub(super) const OPEN: Key = "environment-shortcuts-link";

pub(super) fn leave_key(at: usize) -> Key {
    menu_key("environment-shortcuts-leave-", at + 1)
}

fn entry(keys: (Key, Key), (title, detail): (&str, &str), controls: Vec<Row>, s: &Style) -> Row {
    let (view, width) = buttons(controls);
    Setting::new(keys, title, detail).view(Some(view), (width, SMALL), s)
}

pub(super) fn rows(links: &Links, s: &Style) -> Vec<Row> {
    let idle = !links.busy();
    let view = |key, name: &str, id| {
        let (view, width) = control(
            key,
            "View shortcuts",
            (act(Change::ViewShortcuts(id)), idle),
            s,
        );
        (view.accessibility(format!("View shortcuts, {name}")), width)
    };
    let mut rows = Vec::new();
    if !links.computers().is_empty() {
        rows.push(entry(
            (
                "environment-shortcuts-local",
                "environment-shortcuts-local-detail",
            ),
            ("This computer", ""),
            vec![view(
                "environment-shortcuts-view-local",
                "this computer",
                None,
            )],
            s,
        ));
    }
    for (at, computer) in links.computers().iter().enumerate() {
        let key = |prefix| menu_key(prefix, at + 1);
        let (id, name) = (computer.source.id, computer.source.title.as_str());
        let access = computer.problem.as_deref().unwrap_or(if computer.editable {
            "Can edit shortcuts"
        } else {
            "Read-only shortcuts"
        });
        let (leave, width) = control(
            leave_key(at),
            "Disconnect…",
            (act(Change::LeaveShortcuts(id)), idle),
            s,
        );
        let leave = leave.accessibility(format!("Disconnect shortcuts, {name}"));
        rows.push(entry(
            (
                key("environment-shortcuts-name-"),
                key("environment-shortcuts-access-"),
            ),
            (name, access),
            vec![
                view(key("environment-shortcuts-view-"), name, Some(id)),
                (leave, width),
            ],
            s,
        ));
    }
    let (link, width) = control(
        OPEN,
        "Link",
        (
            act(Change::Open(Kind::Shortcuts)),
            idle && !links.retrying(),
        ),
        s,
    );
    rows.push(entry(
        ("environment-shortcuts", "environment-shortcuts-detail"),
        ("Shared keyboard shortcuts", ""),
        vec![(link.accessibility("Link keyboard shortcuts"), width)],
        s,
    ));
    rows
}

pub(in crate::dock) fn status(links: &Links, width: f64) -> Option<Row> {
    let detail = links.status()?;
    let s = &page_style(width);
    let idle = !links.busy();
    let press = |key, name, change| control(key, name, (linked::act(change), idle), s);
    let mut controls = Vec::new();
    if links.retrying() {
        controls.push(press(
            "keyboard-linked-retry",
            "Retry",
            linked::Change::Retry,
        ));
        controls.push(press(
            "keyboard-linked-dismiss",
            "Dismiss",
            linked::Change::Dismiss,
        ));
    } else if links.computers().is_empty() {
        controls.push(press(
            "keyboard-linked-dismiss",
            "Dismiss",
            linked::Change::Dismiss,
        ));
    } else {
        controls.push(press(
            "keyboard-linked-refresh",
            "Refresh",
            linked::Change::Refresh,
        ));
    }
    if !links.computers().is_empty() {
        controls.push(control(
            "keyboard-linked-environments",
            "Environments",
            (edit(Edit::Section(ENVIRONMENTS)), true),
            s,
        ));
    }
    let keys = ("keyboard-linked", "keyboard-linked-detail");
    let row = entry(keys, ("Linked environments", &detail), controls, s);
    Some(card(vec![row], s))
}
