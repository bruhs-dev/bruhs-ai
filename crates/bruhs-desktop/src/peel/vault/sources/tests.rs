use super::*;

fn fixture() -> SecretSources {
    let mut saved = SecretSources::default();
    saved.sources.insert(
        "first".into(),
        core::Source {
            name: "Orchard".into(),
            account: String::new(),
        },
    );
    saved.bindings.push(core::Binding {
        source: "first".into(),
        reference: "op://fixture/garden/key".into(),
        target: "codex".into(),
        variable: "ORCHARD_KEY".into(),
    });
    saved
}

#[test]
fn settings_vault_provider_review_rejects_stale_configuration_and_rechecks_consumers() {
    let mut saved = fixture();
    let expected = snapshot(&saved);
    let request = Request {
        expected,
        op: Op::Remove("first".into(), vec!["Example".into()]),
    };
    let result = execute_with(
        |_| panic!("unexpected CLI invocation"),
        &request,
        &saved,
        |_| Ok(vec!["Other".into()]),
        |_, _| panic!("stale consumer list"),
    );
    assert!(matches!(result, Err(Error::Changed)));
    let result = execute_with(
        |_| panic!("unexpected CLI invocation"),
        &request,
        &saved,
        |_| Ok(vec!["Example".into()]),
        |current, change| {
            assert!(current == &saved);
            assert!(matches!(change,Change::RemoveSource(id) if id=="first"));
            Ok(SecretSources::default())
        },
    );
    assert!(matches!(result,Ok(Reply::Loaded(data)) if data==Data::default()));
    saved.bindings[0].reference = "op://fixture/other/key".into();
    let result = execute_with(
        |_| panic!("unexpected CLI invocation"),
        &request,
        &saved,
        |_| panic!("stale snapshot"),
        |_, _| panic!("stale snapshot"),
    );
    assert!(matches!(result, Err(Error::Changed)));
}
#[test]
fn settings_vault_provider_refuses_a_stale_check_before_reading_a_field() {
    let mut saved = fixture();
    let request = Request {
        expected: snapshot(&saved),
        op: Op::Check {
            source: "first".into(),
            reference: "op://fixture/garden/key".into(),
        },
    };
    saved.sources.get_mut("first").unwrap().account = "alternate".into();
    let result = execute_with(
        |_| panic!("unexpected CLI invocation"),
        &request,
        &saved,
        |_| panic!("unexpected consumer read"),
        |_, _| panic!("unexpected write"),
    );
    assert!(matches!(result, Err(Error::Changed)));
}
