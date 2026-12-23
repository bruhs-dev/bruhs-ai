use super::{
    creation::{capture, row_name},
    local_inbox::type_field,
    mac::{
        control, draft, enter, find_control, press, schedule_driver, send_key, shortcut,
        test_window,
    },
};
use bruhs_models::{
    apps::{AppAccount, AppsBruh, AppsListing},
    crew::{set_listing_grant, APPS_PROTOCOL},
    secrets::SavedCredentialState,
    vault::CredentialScope,
};
use bruhs_peel::chat::{
    desktop_with_files,
    plugins::{Failure, Host, Operation, Outcome},
    DesktopServices, FileStore,
};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{NSAccessibility, NSEventModifierFlags as Mod, NSTableView, NSView};
use objc2_foundation::NSObjectProtocol;
use std::{
    fs,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const VALUE: &str = "orchard-synthetic-token";
#[derive(Clone)]
pub(super) struct Fake(pub(super) Arc<Mutex<AppsListing>>);
impl Host for Fake {
    fn list(&self) -> Result<AppsListing, Failure> {
        Ok(self.0.lock().expect("fake").clone())
    }
    fn apply(&self, operation: &Operation) -> Result<Outcome, Failure> {
        let mut listing = self.0.lock().expect("fake");
        match operation {
            Operation::Grant { agent, grant, on } => {
                assert_eq!(agent, "hazel");
                assert!(*on);
                set_listing_grant(&mut listing, agent, grant, *on);
            }
            Operation::Test(id) => {
                assert_eq!(id, "one");
                return Ok(Outcome::Tested(false));
            }
            Operation::Replace(id, form) => {
                assert_eq!(id, "one");
                assert!(form.token == VALUE);
            }
            Operation::Connect(form) => {
                assert!(form.token == VALUE);
                assert_eq!(form.app, "linear");
                listing.accounts.push(account("new", "linear", "Design"));
            }
            Operation::Disconnect(_) => panic!("cancelled disconnect"),
        }
        drop(listing);
        Ok(Outcome::Changed)
    }
}
fn account(id: &str, app: &str, name: &str) -> AppAccount {
    AppAccount {
        id: id.into(),
        app: app.into(),
        name: name.into(),
        account: "orchard-lab".into(),
        scope: CredentialScope::Global,
        state: SavedCredentialState::Saved,
        attention: None,
    }
}

fn labelled(view: &NSView, expected: &str) -> bool {
    view.accessibilityLabel()
        .is_some_and(|value| value.to_string().contains(expected))
        || view
            .subviews()
            .to_vec()
            .iter()
            .any(|child| labelled(child, expected))
}
struct Scene {
    _root: bruhs_os::temp::TempDir,
    host: Fake,
    dir: PathBuf,
    deadline: Instant,
}
impl Scene {
    fn advance(&self, step: usize) -> Option<usize> {
        let window = test_window();
        let w = &*window;
        let ready = [
            "draft",
            "settings-search",
            "plugins-list",
            "plugin-grants",
            "plugin-review",
            "plugin-grants",
            "plugin-attention",
            "plugin-token",
            "plugin-test",
            "plugin-review",
            "plugin-test",
            "plugins-list",
            "plugin-token",
            "plugins-list",
            "plugins-list",
            "draft",
        ];
        if find_control(w, ready[step]).is_none() {
            return Some(step);
        }
        let snap = |name| capture(w, &self.dir, name);
        let escape = || send_key(w, "\u{1b}", 53, Mod::empty());
        let open = |key: &str, index, name: &str| {
            let table = control(w, key)
                .downcast::<NSTableView>()
                .expect("plugin rows");
            if key == "plugin-grants" {
                let cell = table
                    .viewAtColumn_row_makeIfNecessary(0, index, true)
                    .expect("grant cell");
                assert!(labelled(&cell, "Review access for Hazel"));
            } else {
                assert!(row_name(&table, index).contains(name));
            }
            assert!(w.makeFirstResponder(Some(&table)));
            enter(w);
        };
        let token = || {
            assert!(control(w, "plugin-token").isKindOfClass(objc2::class!(NSSecureTextField)));
            type_field(w, "plugin-token", VALUE);
        };
        match step {
            0 => {
                assert!(w.makeFirstResponder(Some(&draft(w))));
                assert!(shortcut(w, ",", 43, false));
            }
            1 => {
                type_field(w, "settings-search", "plugins");
                enter(w);
            }
            2 => {
                snap("groups");
                type_field(w, "plugins-filter", "github");
                open("plugins-list", 1, "GitHub");
            }
            3 => {
                snap("account");
                open("plugin-grants", 0, "Hazel");
            }
            4 => {
                snap("grant");
                assert!(w.firstResponder().as_deref() == Some(&*control(w, "plugin-back")));
                press(w, "plugin-confirm");
            }
            5 => {
                assert_eq!(self.host.0.lock().expect("fake").bruhs[0].apps, ["one"]);
                snap("granted");
                press(w, "plugin-test");
            }
            6 => {
                snap("failed-test");
                press(w, "plugin-replace");
            }
            7 => {
                token();
                snap("replace");
                press(w, "plugin-submit");
            }
            8 => {
                assert!(find_control(w, "plugin-attention").is_none());
                press(w, "plugin-disconnect");
            }
            9 => {
                snap("disconnect");
                escape();
            }
            10 => escape(),
            11 => {
                type_field(w, "plugins-filter", "linear");
                open("plugins-list", 1, "Linear");
            }
            12 => {
                type_field(w, "plugin-name", "Design");
                token();
                snap("connect");
                press(w, "plugin-submit");
            }
            13 => {
                assert_eq!(self.host.0.lock().expect("fake").accounts.len(), 3);
                snap("connected");
                press(w, "settings-inbox");
                assert!(find_control(w, "plugins-list").is_none());
                press(w, "settings-plugins");
            }
            14 => escape(),
            15 => {
                assert!(find_control(w, "settings-plugins").is_none());
                assert!(w.firstResponder().as_deref() == Some(&*draft(w)));
                return None;
            }
            _ => unreachable!(),
        }
        Some(step + 1)
    }
    fn drive(self, step: usize) {
        let result = std::panic::catch_unwind(|| {
            assert!(Instant::now() < self.deadline, "Plugins stalled at {step}");
            self.advance(step)
        });
        if let Ok(Some(next)) = result {
            DispatchQueue::main()
                .after(
                    DispatchTime::try_from(Duration::from_millis(110)).expect("step delay"),
                    move || self.drive(next),
                )
                .expect("schedule plugins");
            return;
        }
        drop(self);
        if result.is_ok() {
            println!("AppKit Plugins passed");
        }
        std::process::exit(i32::from(result.is_err()));
    }
}
pub(super) fn run(dir: PathBuf) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let project = root.path().join("Orchard");
    fs::create_dir(&project)?;
    fs::create_dir_all(&dir)?;
    let listing = AppsListing {
        protocol: APPS_PROTOCOL,
        accounts: vec![
            account("one", "github", "Engineering"),
            AppAccount {
                state: SavedCredentialState::NeedsAttention,
                ..account("two", "stripe", "Billing")
            },
        ],
        bruhs: vec![AppsBruh {
            agent_id: "hazel".into(),
            name: "Hazel".into(),
            apps: vec![],
            mail: vec![],
            unavailable: None,
            look: Default::default(),
        }],
        ..Default::default()
    };
    let host = Fake(Arc::new(Mutex::new(listing)));
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_desktop_workspace(root.path().join("desktop.json"))
        .with_about(bruhs_peel::chat::About {
            version: "fixture",
            load: || unreachable!(),
            open: Arc::new(|_| unreachable!()),
        })
        .with_plugins(host.clone());
    let model = desktop_with_files(
        None,
        Some(&project),
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        services,
        |_| unreachable!(),
    )?;
    peel::assume_key_window(true);
    schedule_driver(false, move || {
        Scene {
            _root: root,
            host,
            dir,
            deadline: Instant::now() + Duration::from_secs(16),
        }
        .drive(0)
    });
    peel::run("Peel checks", 1280, 820, model)
}
