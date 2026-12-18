use super::*;

fn item(kind: OutboxKind, title: &str) -> OutboxItem {
    OutboxItem {
        id: title.into(),
        agent_id: "a".into(),
        run_id: title.into(),
        kind,
        title: title.into(),
        message: "Body".into(),
        created_at: EpochMs::now(),
        read_at: None,
        resolved_at: None,
        answer: None,
        system: SystemDelivery::Pending,
        approval: None,
    }
}

#[test]
fn one_item_is_shown_alone_and_bursts_become_a_digest() {
    assert_eq!(
        digest(&[item(OutboxKind::Ask, "Approve the invoice?")]).0,
        "Question: Approve the invoice?"
    );
    let (title, body) = digest(&[
        item(OutboxKind::Notify, "Invoice due"),
        item(OutboxKind::Ask, "Which card?"),
    ]);
    assert_eq!(title, "2 agent updates (1 need an answer)");
    assert_eq!(body, "Invoice due\nWhich card?");
}

#[test]
fn windows_toast_passes_text_through_env_never_as_script() {
    let untrusted_title = "Done $(calc.exe) \0 <tag>";
    let untrusted_body = "Body '; Start-Process calc; \0 &";
    let command = windows_notification_command(untrusted_title, untrusted_body);
    assert_eq!(command.get_program(), "powershell.exe");
    let args: Vec<_> = command
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        args,
        vec![
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            WINDOWS_TOAST_SCRIPT,
        ]
    );
    assert!(args.iter().all(|arg| !arg.contains("calc.exe")));
    assert!(args.iter().all(|arg| !arg.contains("Start-Process")));
    let envs: std::collections::BTreeMap<String, Option<String>> = command
        .get_envs()
        .map(|(key, value)| {
            (
                key.to_string_lossy().into_owned(),
                value.map(|val| val.to_string_lossy().into_owned()),
            )
        })
        .collect();
    assert_eq!(
        envs.get(WINDOWS_TOAST_TITLE_ENV),
        Some(&Some("Done $(calc.exe)  <tag>".into()))
    );
    assert_eq!(
        envs.get(WINDOWS_TOAST_BODY_ENV),
        Some(&Some("Body '; Start-Process calc;  &".into()))
    );
}
