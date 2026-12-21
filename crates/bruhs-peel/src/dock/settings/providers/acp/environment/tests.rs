use super::*;
use crate::{VaultProblem, VaultReply, VaultRequest};
use peel::{Control, Input, Session, Shortcut};
use std::sync::Mutex;

const MARKER: &str = "synthetic-only-value";
#[derive(Default)]
struct Fixture {
    instance: Mutex<Option<AcpInstance>>,
    writes: Mutex<Vec<usize>>,
    source: Mutex<Option<Source>>,
}

impl RuntimeHost for Fixture {
    fn disabled(&self) -> std::io::Result<HashSet<AgentProvider>> {
        Ok(Default::default())
    }
    fn set_enabled(&self, _: AgentProvider, _: bool) -> std::io::Result<()> {
        unreachable!()
    }
    fn check(&self) -> Vec<RuntimeCheck> {
        vec![]
    }
    fn inventory(&self) -> RuntimeInventory {
        RuntimeInventory {
            builtin: vec![],
            custom: Some(Ok(self
                .instance
                .lock()
                .unwrap()
                .iter()
                .cloned()
                .map(|instance| CustomRuntime {
                    instance,
                    status: None,
                })
                .collect())),
        }
    }
    fn supports_device_values(&self) -> bool {
        true
    }
    fn edit_instance_with_values(
        &self,
        before: Option<&AcpInstance>,
        after: Option<&AcpInstance>,
        values: BTreeMap<Uuid, SecretText>,
    ) -> std::io::Result<()> {
        let mut current = self.instance.lock().unwrap();
        if current.as_ref() != before {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        assert!(!format!("{after:?}").contains(MARKER));
        for (key, value) in &values {
            assert!(value.expose() == MARKER);
            assert!(after
                .unwrap()
                .environment
                .values()
                .any(|v| matches!(v,AcpVariable::Device{revision} if key==revision)));
        }
        self.writes.lock().unwrap().push(values.len());
        *current = after.cloned();
        drop(current);
        Ok(())
    }
}
impl VaultHost for Fixture {
    fn vault(&self, _: &VaultRequest) -> Result<VaultReply, VaultProblem> {
        unreachable!()
    }
    fn providers(&self, request: &Request) -> crate::secret_sources::Outcome {
        assert!(matches!(request.op, Operation::Load));
        let source = self
            .source
            .lock()
            .unwrap()
            .clone()
            .ok_or(crate::secret_sources::Error::Unavailable)?;
        Ok(Reply::Loaded(Data {
            sources: BTreeMap::from([("fruit".into(), source)]),
            ..Default::default()
        }))
    }
}

fn press(ui: &mut Session<Sidebar>, key: Key) {
    assert!(ui.input(key, Input::Activate), "{key}");
}
fn text(ui: &mut Session<Sidebar>, key: Key, value: &str) {
    assert!(ui.input(key, Input::Edit(value.into())), "{key}");
}
fn first(ui: &mut Session<Sidebar>, key: Key) {
    let Control::List { rows, .. } = &ui.node(key).unwrap().control else {
        panic!()
    };
    let id = rows.items()[0].id;
    assert!(ui.input(key, Input::Open(id)));
}
fn run(ui: &mut Session<Sidebar>) {
    for request in ui.take_requests() {
        if request.delay().is_none() {
            if let Some(done) = request.run() {
                assert!(ui.complete(done));
            }
        }
    }
}
fn open(read_only: bool) -> (Arc<Fixture>, Session<Sidebar>) {
    let host = Arc::new(Fixture::default());
    let mut model = Sidebar::fixture();
    model.dock.vault.host = Some(host.clone());
    model.dock.runtimes.host = Some(host.clone());
    if read_only {
        model.dock.library.source = Some("readonly".into());
    }
    let mut ui = Session::new(model, 1100., 820.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    press(&mut ui, "settings-providers");
    run(&mut ui);
    if !read_only {
        press(&mut ui, "acp-add-provider");
        text(&mut ui, "acp-command", "/fixtures/fruit");
        press(&mut ui, ADD);
        text(&mut ui, NAME, "FRUIT_TOKEN");
    }
    (host, ui)
}
fn masked(ui: &Session<Sidebar>) {
    for node in ui.nodes() {
        assert!(!node.control.name().contains(MARKER));
        match &node.control {
            Control::Field { value, .. } => assert!(!value.contains(MARKER)),
            Control::List { rows, .. } => {
                assert!(rows.items().iter().all(|item| !item.label.contains(MARKER)))
            }
            _ => {}
        }
    }
}
fn submit(ui: &mut Session<Sidebar>) {
    press(ui, "acp-next");
    press(ui, "acp-save");
    run(ui);
    run(ui);
}
fn secret(ui: &mut Session<Sidebar>) {
    assert!(ui.node(SECRET).unwrap().control.is_secure());
    assert!(ui.input(SECRET, Input::Secret(MARKER.into())));
    masked(ui);
}
#[test]
fn providers_device_values_move_once_and_reopen_without_readback() {
    let (host, mut ui) = open(false);
    press(&mut ui, "acp-variable-done");
    assert!(ui.node("acp-variable-error").is_some());
    secret(&mut ui);
    press(&mut ui, "acp-variable-done");
    assert_eq!(ui.take_focus(), Some(ADD));
    assert!(host.writes.lock().unwrap().is_empty());
    masked(&ui);
    submit(&mut ui);
    let first_key =
        host.instance.lock().unwrap().as_ref().unwrap().environment["FRUIT_TOKEN"].clone();
    assert!(matches!(first_key, AcpVariable::Device { .. }));
    first(&mut ui, "acp-providers");
    first(&mut ui, LIST);
    masked(&ui);
    assert!(ui.node(SECRET).unwrap().control.is_secure());
    text(&mut ui, NAME, "NEW_NAME");
    press(&mut ui, "acp-variable-done");
    assert!(ui.node("acp-variable-error").is_some());
    text(&mut ui, NAME, "FRUIT_TOKEN");
    press(&mut ui, "acp-variable-done");
    submit(&mut ui);
    assert_eq!(
        host.instance.lock().unwrap().as_ref().unwrap().environment["FRUIT_TOKEN"],
        first_key
    );
    first(&mut ui, "acp-providers");
    first(&mut ui, LIST);
    secret(&mut ui);
    press(&mut ui, "acp-variable-done");
    submit(&mut ui);
    assert_ne!(
        host.instance.lock().unwrap().as_ref().unwrap().environment["FRUIT_TOKEN"],
        first_key
    );
    assert_eq!(*host.writes.lock().unwrap(), [1, 0, 1]);
}

#[test]
fn providers_switching_to_plain_never_reveals_values_and_removing_discards_staged_secrets() {
    let (host, mut ui) = open(false);
    secret(&mut ui);
    press(&mut ui, "acp-variable-plain");
    masked(&ui);
    let Control::Field { value, .. } = &ui.node(VALUE).unwrap().control else {
        panic!()
    };
    assert!(value.is_empty());
    press(&mut ui, "acp-variable-device");
    press(&mut ui, "acp-variable-done");
    assert!(ui.node("acp-variable-error").is_some());
    secret(&mut ui);
    press(&mut ui, "acp-variable-done");
    first(&mut ui, LIST);
    press(&mut ui, "acp-variable-delete");
    press(&mut ui, "acp-variable-cancel");
    assert_eq!(ui.take_focus(), Some(LIST));
    first(&mut ui, LIST);
    press(&mut ui, "acp-variable-delete");
    press(&mut ui, "acp-variable-done");
    assert!(ui.node(LIST).is_none());
    submit(&mut ui);
    assert!(host
        .instance
        .lock()
        .unwrap()
        .as_ref()
        .unwrap()
        .environment
        .is_empty());
    assert_eq!(*host.writes.lock().unwrap(), [0]);
}

#[test]
fn providers_require_owner_metadata_and_recheck_the_reviewed_account_before_any_write() {
    let (host, mut ui) = open(false);
    press(&mut ui, "acp-variable-vault");
    run(&mut ui);
    assert!(ui.node(REFERENCE).is_none());
    assert!(ui.node("acp-variable-error").is_some());
    *host.source.lock().unwrap() = Some(Source {
        name: "Orchard".into(),
        account: "fruit".into(),
    });
    press(&mut ui, "acp-variable-vault");
    run(&mut ui);
    first(&mut ui, SOURCES);
    text(&mut ui, REFERENCE, "invalid");
    press(&mut ui, "acp-variable-done");
    assert!(ui.node("acp-variable-error").is_some());
    text(&mut ui, REFERENCE, "op://vault/item/field");
    press(&mut ui, "acp-variable-done");
    host.source.lock().unwrap().as_mut().unwrap().account = "another".into();
    submit(&mut ui);
    assert!(ui.node("acp-error").is_some());
    assert!(host.writes.lock().unwrap().is_empty());
    press(&mut ui, "acp-back");
    first(&mut ui, LIST);
    run(&mut ui);
    press(&mut ui, "acp-variable-done");
    submit(&mut ui);
    assert_eq!(
        host.instance.lock().unwrap().as_ref().unwrap().environment["FRUIT_TOKEN"],
        AcpVariable::OnePassword {
            source: "fruit".into(),
            reference: "op://vault/item/field".into()
        }
    );
    assert_eq!(*host.writes.lock().unwrap(), [0]);
}

#[test]
fn providers_read_only_windows_hide_custom_provider_edits() {
    let (host, ui) = open(true);
    assert!(ui.node("acp-add-provider").is_none());
    assert!(host.writes.lock().unwrap().is_empty());
}

#[test]
fn providers_kiro_shortcut_keeps_the_key_private_and_the_preset_intact() {
    let (host, mut ui) = open(false);
    press(&mut ui, "acp-variable-cancel");
    press(&mut ui, "acp-source-kiro");
    press(&mut ui, "acp-next");
    assert!(ui.node("acp-modes").is_none());
    press(&mut ui, KIRO_ADD);
    assert!(ui.node("acp-variable-plain").is_none());
    assert_eq!(ui.take_focus(), Some(SECRET));
    secret(&mut ui);
    press(&mut ui, "acp-variable-cancel");
    assert_eq!(ui.take_focus(), Some(KIRO_ADD));
    press(&mut ui, KIRO_ADD);
    secret(&mut ui);
    press(&mut ui, "acp-variable-done");
    assert!(ui.node(KIRO_ADD).is_none());
    press(&mut ui, "acp-save");
    run(&mut ui);
    let mut saved = host.instance.lock().unwrap().clone().unwrap();
    assert!(matches!(
        saved.environment[KIRO_KEY],
        AcpVariable::Device { .. }
    ));
    saved.environment.clear();
    assert_eq!(saved, AcpInstance::kiro("kiro".into(), "Kiro".into(), ""));
    assert_eq!(*host.writes.lock().unwrap(), [1]);
}

#[test]
fn providers_stale_vault_lookup_does_not_replace_the_active_variable_form() {
    let (host, mut ui) = open(false);
    *host.source.lock().unwrap() = Some(Source {
        name: "Orchard".into(),
        account: "fruit".into(),
    });
    press(&mut ui, "acp-variable-vault");
    let load = ui
        .take_requests()
        .into_iter()
        .find(|req| req.delay().is_none())
        .unwrap();
    press(&mut ui, "acp-variable-cancel");
    press(&mut ui, ADD);
    press(&mut ui, "acp-variable-plain");
    text(&mut ui, VALUE, "existing draft");
    if let Some(response) = load.run() {
        assert!(!ui.complete(response));
    }
    assert!(ui.node(SOURCES).is_none());
    let Control::Field { value, .. } = &ui.node(VALUE).unwrap().control else {
        panic!()
    };
    assert_eq!(value, "existing draft");
    assert!(host.writes.lock().unwrap().is_empty());
}

#[test]
fn providers_renaming_variables_keeps_their_order_and_preserves_unknown_modes() {
    let (host, mut ui) = open(false);
    press(&mut ui, "acp-variable-plain");
    text(&mut ui, NAME, "FIRST");
    text(&mut ui, VALUE, "one");
    press(&mut ui, "acp-variable-done");
    press(&mut ui, ADD);
    press(&mut ui, "acp-variable-plain");
    text(&mut ui, NAME, "SECOND");
    text(&mut ui, VALUE, "two");
    press(&mut ui, "acp-variable-done");
    submit(&mut ui);
    {
        let mut stored = host.instance.lock().unwrap();
        let instance = stored.as_mut().unwrap();
        instance.modes.insert("plan".into(), "inspect".into());
        instance.modes.insert("native".into(), "custom".into());
        instance.mode_config_id = Some("choice".into());
        instance.model_config_id = Some("models".into());
        drop(stored);
    }
    press(&mut ui, "provider-health-check");
    run(&mut ui);
    first(&mut ui, "acp-providers");
    first(&mut ui, LIST);
    text(&mut ui, NAME, "RENAMED");
    press(&mut ui, "acp-variable-done");
    press(&mut ui, "acp-next");
    press(&mut ui, "acp-modes");
    text(&mut ui, "acp-plan", "");
    text(&mut ui, "acp-mode-option", "  ");
    press(&mut ui, "acp-save");
    run(&mut ui);
    let updated = host.instance.lock().unwrap().clone().unwrap();
    assert_eq!(
        updated
            .environment
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        ["RENAMED", "SECOND"]
    );
    assert_eq!(
        updated.environment["RENAMED"],
        AcpVariable::Plain {
            value: "one".into()
        }
    );
    assert_eq!(updated.modes.len(), 1);
    assert_eq!(updated.modes["native"], "custom");
    assert_eq!(updated.mode_config_id, None);
    assert_eq!(updated.model_config_id.as_deref(), Some("models"));
}
