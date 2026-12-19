use super::*;

pub fn runtime_setup(folder: std::path::PathBuf) -> std::io::Result<()> {
    use bruhs_models::logic::cli_login::CliSetupStep;
    use bruhs_peel::chat::{desktop_with_setup, Account, AccountCheck, AccountStatus};
    let root = bruhs_os::temp::tempdir()?;
    let project = root.path().join("Orchard");
    std::fs::create_dir(&project)?;
    let account = Account::new(|_, _| {
        std::future::ready(AccountCheck {
            status: AccountStatus::Needs(CliSetupStep::TerminalSetup),
            command: Some(r#""$HOME/.local/bin/cursor-agent" login"#.into()),
            error: None,
        })
    });
    let model = desktop_with_setup(
        &project,
        "cursor/auto".into(),
        |_| panic!("unexpected catalog request"),
        Some(account),
        |_| panic!("unexpected submission"),
    )?;
    schedule_driver(true, move || {
        let result = std::panic::catch_unwind(|| {
            let window = test_window();
            let label = |key| {
                control(&window, key)
                    .downcast::<NSTextField>()
                    .expect("setup label")
                    .stringValue()
                    .to_string()
            };
            assert_eq!(label("setup-title"), "Set up Cursor");
            assert_eq!(
                label("setup-detail"),
                "Sign in from Terminal on this computer, then check again."
            );
            assert_eq!(
                label("setup-command"),
                r#""$HOME/.local/bin/cursor-agent" login"#
            );
            let copy = control(&window, "setup-copy");
            assert_eq!(
                NSAccessibility::accessibilityLabel(&*copy)
                    .expect("copy command label")
                    .to_string(),
                "Copy command"
            );
            check_send(&window, false);
            focus_workspace(&window);
            save_window(&window, &folder.join("runtime-setup-cursor.png"));
            window.setContentSize(objc2_foundation::NSSize::new(390., 760.));
            assert_eq!(label("setup-title"), "Set up Cursor");
            save_window(&window, &folder.join("runtime-setup-cursor-narrow.png"));
            press(&window, "setup-check");
            assert_eq!(label("setup-title"), "Set up Cursor");
            println!("AppKit Cursor setup banner, command, copy label and send gate passed");
        });
        std::process::exit(i32::from(result.is_err()));
    });
    peel::run("Peel checks", 1280, 900, model)
}
