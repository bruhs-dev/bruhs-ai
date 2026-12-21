use super::{
    local_inbox::type_field,
    mac::{
        control, enter, find_control, press, save_view, schedule_driver, send_key, shortcut,
        test_window,
    },
};
use bruhs_models::{
    secrets::SavedCredentialState,
    vault::{
        CredentialScope, LoginFields, LoginMeta, VaultBruh, VaultEntry, VaultKind, VaultListing,
    },
};
use bruhs_peel::{
    chat::{desktop_with_files, DesktopServices, FileStore},
    secret_sources::{self as sources, Operation, Reply},
    VaultHost, VaultOperation, VaultProblem, VaultReply, VaultRequest,
};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSAccessibility, NSEventModifierFlags as Mod, NSTableView, NSTextField};
use objc2_foundation::{NSObjectProtocol, NSString};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

struct Fixture;

impl VaultHost for Fixture {
    fn providers(&self, request: &sources::Request) -> sources::Outcome {
        match &request.op {
            Operation::Load => Ok(Reply::Loaded(sources::Data {
                sources: [(
                    "fixture".into(),
                    sources::Source {
                        name: "Orchard".into(),
                        account: "orchard.example.invalid".into(),
                    },
                )]
                .into(),
                bindings: vec![sources::Binding {
                    target: "codex".into(),
                    variable: "ORCHARD_KEY".into(),
                    source: "fixture".into(),
                    reference: "op://fixture/example/key".into(),
                }],
            })),
            Operation::Consumers(id) if id == "fixture" => {
                Ok(Reply::Consumers(vec!["Demo generator (API key)".into()]))
            }
            _ => panic!("Unexpected provider change or field check"),
        }
    }
    fn vault(&self, request: &VaultRequest) -> Result<VaultReply, VaultProblem> {
        assert!(
            matches!(request.operation, VaultOperation::List),
            "Unexpected credential operation"
        );
        Ok(VaultReply::Listed(VaultListing {
            entries: vec![VaultEntry {
                id: "garden".into(),
                name: "Orchard".into(),
                scope: CredentialScope::Bruh {
                    agent_id: "garden".into(),
                },
                kind: VaultKind::Login(LoginMeta {
                    url: "https://garden.example.invalid/".into(),
                    fields: LoginFields::Saved {
                        username: String::new(),
                        totp: false,
                    },
                }),
                state: SavedCredentialState::Saved,
                attention: None,
            }],
            bruhs: vec![VaultBruh {
                agent_id: "garden".into(),
                name: "Gardener".into(),
            }],
            one_password: false,
        }))
    }
}

struct Scene {
    dir: PathBuf,
    deadline: Instant,
}
impl Scene {
    fn advance(&self, step: usize) -> Option<usize> {
        let window = test_window();
        let w = &*window;
        let capture = |name: &str| {
            save_view(
                &w.contentView().expect("content"),
                &self.dir.join(format!("{name}.png")),
            )
        };
        let escape = || send_key(w, "\u{1b}", 53, Mod::empty());
        let ready = [
            "draft",
            "settings-search",
            "vault-search",
            "vault-edit",
            "vault-password",
            "vault-delete",
            "vault-confirm",
            "vault-back",
            "vault-new",
            "vault-name",
            "vault-options",
            "vault-name",
            "vault-providers",
            "secret-providers-list",
            "secret-provider-remove",
            "secret-provider-confirm",
            "secret-providers-back",
            "secret-provider-add",
            "secret-provider-name",
            "secret-provider-confirm",
            "secret-provider-name",
            "secret-provider-add",
            "vault-providers",
            "draft",
        ];
        if find_control(w, ready[step]).is_none() {
            return Some(step);
        }
        match step {
            0 => assert!(shortcut(w, ",", 43, false)),
            1 => {
                type_field(w, "settings-search", "Vault");
                enter(w);
            }
            2 => {
                capture("entries");
                type_field(w, "vault-search", "Orchard");
                enter(w);
            }
            3 => {
                capture("detail");
                press(w, "vault-edit");
            }
            4 => {
                capture("edit");
                assert!(find_control(w, "vault-scope").is_none());
                let field = control(w, "vault-password")
                    .downcast::<NSTextField>()
                    .expect("masked input");
                assert!(field.isKindOfClass(objc2::class!(NSSecureTextField)));
                assert!(field.stringValue().is_empty());
                let marker = "synthetic input";
                type_field(w, "vault-password", marker);
                let exposed = NSAccessibility::accessibilityValue(&*field).is_some_and(|value| {
                    let value: &AnyObject = &value;
                    value
                        .downcast_ref::<NSString>()
                        .is_some_and(|text| text.to_string().contains(marker))
                });
                assert!(!exposed, "Secret was exposed in accessibility");
                press(w, "vault-form-back");
            }
            5 => press(w, "vault-delete"),
            6 => {
                capture("delete");
                assert!(w.firstResponder().as_deref() == Some(&*control(w, "vault-keep")));
                escape();
            }
            7 => press(w, "vault-back"),
            8 => press(w, "vault-new"),
            9 => {
                assert!(control(w, "vault-password")
                    .downcast::<NSTextField>()
                    .expect("password")
                    .stringValue()
                    .is_empty());
                capture("create");
                press(w, "vault-scope");
            }
            10 => {
                capture("scope");
                escape();
            }
            11 => escape(),
            12 => press(w, "vault-providers"),
            13 => {
                let table = control(w, "secret-providers-list")
                    .downcast::<NSTableView>()
                    .expect("provider list");
                assert!(
                    w.firstResponder().as_deref() == Some(&*table),
                    "Provider list did not receive keyboard focus"
                );
                capture("providers");
                enter(w);
            }
            14 => {
                assert!(find_control(w, "secret-provider-address").is_none());
                assert!(find_control(w, "secret-provider-reference").is_none());
                capture("provider");
                press(w, "secret-provider-remove");
            }
            15 => {
                assert!(
                    w.firstResponder().as_deref() == Some(&*control(w, "secret-provider-cancel"))
                );
                capture("remove-provider");
                escape();
            }
            16 => escape(),
            17 => press(w, "secret-provider-add"),
            18 => {
                type_field(w, "secret-provider-name", "Garden");
                capture("new-provider");
                press(w, "secret-provider-save");
            }
            19 => {
                assert!(
                    w.firstResponder().as_deref() == Some(&*control(w, "secret-provider-cancel"))
                );
                escape();
            }
            20 => escape(),
            21 => escape(),
            22 => press(w, "settings-close"),
            23 => return None,
            _ => unreachable!(),
        }
        Some(step + 1)
    }
    fn drive(self, step: usize) {
        let result = std::panic::catch_unwind(|| {
            assert!(Instant::now() < self.deadline, "Vault stalled at {step}");
            self.advance(step)
        });
        if let Ok(Some(next)) = result {
            DispatchQueue::main()
                .after(
                    DispatchTime::try_from(Duration::from_millis(140)).expect("dispatch delay"),
                    move || self.drive(next),
                )
                .expect("schedule Vault step");
            return;
        }
        if result.is_ok() {
            println!("AppKit Vault settings passed");
        }
        std::process::exit(i32::from(result.is_err()));
    }
}
pub(super) fn run(dir: PathBuf) -> std::io::Result<()> {
    std::fs::create_dir_all(&dir)?;
    let services =
        DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false)).with_vault(Fixture);
    let model = desktop_with_files(
        None,
        Some(&dir),
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        services,
        |_| unreachable!(),
    )?;
    schedule_driver(true, move || {
        Scene {
            dir,
            deadline: Instant::now() + Duration::from_secs(14),
        }
        .drive(0)
    });
    peel::run("Peel checks", 1152, 814, model)
}
