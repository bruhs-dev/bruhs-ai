use super::*;
use bruhs_models::apps::AppsListing;
use bruhs_models::crew::AppGrant;
use creation::vault_profile;

#[derive(Default)]
pub(super) struct PluginHost {
    pub(super) listed: Mutex<Option<AppsListing>>,
    fail_after: AtomicBool,
}

impl Host {
    pub(super) fn plugin_accounts(&self) -> Result<AppsListing, String> {
        if let Some(listed) = self.plugins.listed.lock().unwrap().as_ref() {
            return Ok(listed.clone());
        }
        Ok(orchard_apps(&self.snapshot()?))
    }

    pub(super) fn plugin_grant(
        &self,
        id: &str,
        grant: &AppGrant,
        granted: bool,
    ) -> Result<(), String> {
        let mut state = self.state.lock().unwrap();
        let b = state.bruhs.iter_mut().find(|b| b.agent_id == id).unwrap();
        self.writes
            .lock()
            .unwrap()
            .push(ReactiveCommand::SetAppGrant {
                agent_id: id.into(),
                grant: grant.clone(),
                granted,
            });
        let (list, key, max) = match grant {
            AppGrant::Token { entry_id } => (&mut b.apps, entry_id, MAX_APP_GRANTS),
            AppGrant::Mailbox { mailbox_id } => (&mut b.mail, mailbox_id, MAX_MAIL_GRANTS),
        };
        *list = toggle_grant(list, key, granted, max).unwrap();
        drop(state);
        if self.plugins.fail_after.load(Ordering::SeqCst) {
            return Err("synthetic transport failure".into());
        }
        Ok(())
    }
}

#[test]
fn crew_plugin_grants_refuse_stale_token_scope_and_mailbox_owner_and_stale_bruh() {
    for case in 0..5 {
        let (mut ui, host) = vault_profile();
        let mut list = orchard_apps(&host.snapshot().unwrap());
        match case {
            0 => list.accounts[0].name = "Different".into(),
            1 => {
                list.accounts[0].scope = bruhs_models::vault::CredentialScope::Bruh {
                    agent_id: "sol".into(),
                }
            }
            2 => list.mailboxes[0].account = "different@example.test".into(),
            3 => host.state.lock().unwrap().bruhs[0].access.level = AccessLevel::Full,
            _ => host.untrusted.store(true, Ordering::SeqCst),
        }
        *host.plugins.listed.lock().unwrap() = Some(list);
        assert!(ui.input(
            "crew-plugins",
            Input::Check(if case == 2 { 2 } else { 1 }, true)
        ));
        finish(&mut ui);
        assert!(host.writes.lock().unwrap().is_empty());
        assert!(ui.node("crew-plugins-retry").is_some());
    }
}

#[test]
fn crew_plugin_grants_read_back_ambiguous_delivery_and_allow_explicit_revoke() {
    let (mut ui, host) = vault_profile();
    host.plugins.fail_after.store(true, Ordering::SeqCst);
    assert!(ui.input("crew-plugins", Input::Check(1, true)));
    finish(&mut ui);
    assert!(!ui.input("crew-plugins", Input::Check(1, true)));
    assert_eq!(host.writes.lock().unwrap().len(), 1);
    host.untrusted.store(true, Ordering::SeqCst);
    assert!(ui.input("crew-plugins", Input::Check(1, false)));
    finish(&mut ui);
    assert_eq!(host.writes.lock().unwrap().len(), 2);
    assert!(host.snapshot().unwrap().bruhs[0].apps.is_empty());
}

#[test]
fn crew_plugin_grants_ignore_duplicate_and_incompatible_listings_before_a_switch() {
    for case in 0..3 {
        let (mut ui, host) = open(data(), false);
        let mut list = orchard_apps(&host.snapshot().unwrap());
        match case {
            0 => list.protocol = 0,
            1 => list.accounts.push(list.accounts[0].clone()),
            _ => list.bruhs.clear(),
        }
        *host.plugins.listed.lock().unwrap() = Some(list);
        press(&mut ui, "crew-edit");
        finish(&mut ui);
        assert!(!ui.input("crew-plugins", Input::Check(1, true)));
        assert!(host.writes.lock().unwrap().is_empty());
    }
}
fn orchard_apps(
    state: &bruhs_models::reactive::ReactiveSnapshot,
) -> bruhs_models::apps::AppsListing {
    use bruhs_models::{
        apps::{AppAccount, AppMailbox, AppsBruh, AppsListing},
        connections::ServiceProvider,
        secrets::SavedCredentialState,
        vault::CredentialScope,
    };
    let account = |id: &str, app: &str, name: &str, scope| AppAccount {
        id: id.into(),
        app: app.to_owned(),
        name: name.into(),
        account: "Garden team".into(),
        scope,
        state: SavedCredentialState::Saved,
        attention: None,
    };
    let own = |name: &str| CredentialScope::Bruh {
        agent_id: name.into(),
    };
    AppsListing {
        accounts: vec![
            account("v1-figma", "figma", "Figma", CredentialScope::Global),
            account("v1-own", "github", "GitHub", own("ada")),
            account("v1-other", "github", "Hidden", own("sol")),
        ],
        mailboxes: vec![AppMailbox {
            mailbox_id: "mailbox-v1-gmail".into(),
            account: "garden@example.test".into(),
            provider: ServiceProvider::Gmail,
        }],
        bruhs: state
            .bruhs
            .iter()
            .map(|b| AppsBruh {
                agent_id: b.agent_id.clone(),
                name: b.name.clone(),
                apps: b.apps.clone(),
                mail: b.mail.clone(),
                unavailable: None,
                look: b.look.clone(),
            })
            .collect(),
        protocol: state.protocol,
    }
}
