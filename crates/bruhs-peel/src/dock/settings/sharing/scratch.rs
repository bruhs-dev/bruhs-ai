use super::*;
use peel::{document, TextBuffer};

pub(super) fn enabled(status: &Status, device: &MobileDevice) -> Option<bool> {
    let devices = status.scratch.as_ref()?;
    [
        MobileScope::Read,
        MobileScope::Prompt,
        MobileScope::LinkedDrafts,
    ]
    .iter()
    .all(|s| device.scopes.contains(s))
    .then(|| devices.contains(&device.id))
}

pub(super) fn panel(device: &MobileDevice, enabled: bool, busy: bool, width: f64) -> View<Action> {
    let mut warning = TextBuffer::default();
    warning.push(&format!(
        "{} can read project chats and send prompts.\n\n",
        device.name
    ));
    if enabled {
        warning.push("This device can create and use its own scratch chats. Turning this off hides those chats from the phone. They stay on this computer.");
    } else {
        warning.push("Allow this device to create scratch chats and run agents outside a project? Other phones cannot see these chats. Scratch folders do not restrict agent access to your files. Access ends when you stop phone access.");
    }
    warning.push("\n\nRevoking access disconnects this device and requires pairing again.");
    let keep = button(KEEP, "Keep access", change(Change::Keep));
    let revoke = button(
        "sharing-revoke",
        "Revoke access",
        change(Change::Send(Command::Revoke(device.id))),
    )
    .enabled(!busy);
    let buttons = if width < 300. {
        column([keep.height(34), revoke.height(34)])
            .gap(6)
            .height(74)
    } else {
        row([keep, revoke]).gap(8).height(34)
    };
    column([
        heading("sharing-title", "Device access").height(28),
        document(
            "sharing-warning",
            "Phone access and scratch chat permissions",
            warning.snapshot(),
        ),
        button(
            "sharing-scratch",
            if enabled {
                "Disable scratch chats"
            } else {
                "Allow scratch chats"
            },
            change(Change::Send(Command::Scratch {
                device: device.id,
                enabled: !enabled,
            })),
        )
        .enabled(!busy)
        .height(34),
        buttons,
    ])
    .gap(8)
}
