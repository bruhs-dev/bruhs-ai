use super::*;
use std::cell::Cell;

fn fixture() -> SecretSources {
    let mut saved = SecretSources::default();
    saved.sources.insert(
        "first".into(),
        Source {
            name: "Garden".into(),
            account: "".into(),
        },
    );
    saved.bindings.push(Binding {
        source: "first".into(),
        target: "codex".into(),
        variable: "ORCHARD_KEY".into(),
        reference: "op://fixture/garden/key".into(),
    });
    saved
}

#[test]
fn secret_providers_refuse_a_changed_binding_with_the_same_source_before_any_mutation() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let file = root.path().join("fixture.json");
    let reviewed = fixture();
    let mut current = fixture();
    current.bindings[0].reference = "op://fixture/other/key".into();
    persist(&file, &current).unwrap();
    let before = fs::read(&file).unwrap();
    let called = Cell::new(false);
    let result = update_reviewed(
        &file,
        Some(&reviewed),
        Some(Change::RemoveSource("first".into())),
        |_| {
            called.set(true);
            Ok(())
        },
    );
    assert!(
        result.is_err() && !called.get() && fs::read(&file).unwrap() == before,
        "A stale provider review changed a binding or its consumers"
    );
}

#[test]
fn secret_providers_refuse_account_changes_and_pending_cleanup_before_any_side_effect() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let file = root.path().join("fixture.json");
    let reviewed = fixture();
    let mut changed = fixture();
    changed.sources.get_mut("first").unwrap().account = "alternate".into();
    let mut pending = fixture();
    pending.pending_generator_reset = Some("other".into());
    for current in [changed, pending] {
        persist(&file, &current).unwrap();
        let before = fs::read(&file).unwrap();
        let result = update_reviewed(
            &file,
            Some(&reviewed),
            Some(Change::Unbind {
                target: "codex".into(),
                variable: "ORCHARD_KEY".into(),
            }),
            |_| panic!("unexpected cleanup"),
        );
        assert!(matches!(result,Err(e) if e.kind()==io::ErrorKind::WouldBlock));
        assert!(fs::read(&file).unwrap() == before);
    }
}

#[test]
fn secret_providers_apply_only_the_reviewed_changes_and_validate_new_references() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let file = root.path().join("fixture.json");
    let called = Cell::new(0);
    let apply = |data: &SecretSources, edit: Change| {
        update_reviewed(&file, Some(data), Some(edit), |id| {
            assert!(id == "first");
            called.set(called.get() + 1);
            Ok(())
        })
    };
    let reviewed = fixture();
    let mut data = apply(
        &SecretSources::default(),
        Change::SaveSource("first".into(), reviewed.sources["first"].clone()),
    )
    .unwrap();
    let mut invalid = reviewed.bindings[0].clone();
    invalid.reference = "op://fixture/garden/key/too/many".into();
    assert!(apply(&data, Change::Bind(invalid)).is_err());
    data = apply(&data, Change::Bind(reviewed.bindings[0].clone())).unwrap();
    assert!(data == reviewed);
    data = apply(
        &data,
        Change::Unbind {
            target: "codex".into(),
            variable: "ORCHARD_KEY".into(),
        },
    )
    .unwrap();
    assert!(data.bindings.is_empty() && called.get() == 0);
    data = apply(&data, Change::RemoveSource("first".into())).unwrap();
    assert!(data == SecretSources::default() && called.get() == 1);
}
