use super::*;
use bruhs_models::{FinanceAccount, FinanceTransaction, Habit, Holding};
use bruhs_os::{state_file::acquire_lock, temp::tempdir};
use serde_json::json;
use std::sync::Arc;

fn records() -> LifeContext {
    let mut life = LifeContext::default();
    let account = FinanceAccount::manual("Checking", 9_007_199_254_740_993, 1);
    let mut transaction = FinanceTransaction::manual("Cafe", "Food", -475, 2);
    let mut holding = Holding::manual("ABC", 750, 3);
    transaction.account_id = Some(account.id.clone());
    holding.account_id = Some(account.id.clone());
    life.finance.accounts.push(account);
    life.finance.transactions.push(Arc::new(transaction));
    life.finance.holdings.push(holding);
    life.health.habits.push(Habit::weekly("Stretch", 3));
    life.health.privacy.allow_agent_context = true;
    life
}

#[test]
fn first_save_creates_a_private_workspace_and_rotates_the_previous_bytes() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("nested/workspace.json");
    let backup = path.with_file_name("workspace.json.bak");
    let empty = read(&path).unwrap();
    assert_eq!(empty, LifeContext::default());
    assert!(!path.exists());
    let first = records();
    save(&path, &empty, &first).unwrap();
    let bytes = fs::read(&path).unwrap();
    assert!(!backup.exists());
    assert_eq!(workspace(&bytes).unwrap()["threads"].get(), "[]");
    assert_eq!(read(&path).unwrap(), first);
    let mut next = first.clone();
    next.health.habits[0].toggle_day(123);
    save(&path, &first, &next).unwrap();
    assert_eq!(read(&path).unwrap(), next);
    assert_eq!(fs::read(&backup).unwrap(), bytes);
    #[cfg(unix)]
    for file in [&path, &backup] {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(file).unwrap().permissions().mode() & 0o077, 0);
    }
}

#[test]
fn concurrent_unrelated_edits_survive_and_stale_life_changes_cannot_rotate_backup() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let backup = path.with_file_name("workspace.json.bak");
    fs::write(&path, "{}").unwrap();
    let before = read(&path).unwrap();
    let original = br#"{"threads":[{"new":true}],"future":{ "amount":12345678901234567890123456,"rate":1e+003 }}"#;
    fs::write(&path, original).unwrap();
    let after = records();
    save(&path, &before, &after).unwrap();
    let saved = fs::read(&path).unwrap();
    for key in ["threads", "future"] {
        assert_eq!(
            workspace(&saved).unwrap()[key].get(),
            workspace(original).unwrap()[key].get()
        );
    }
    let mut stale = before.clone();
    stale.dismiss_insight("sleep");
    assert!(matches!(
        save(&path, &before, &stale),
        Err(SaveError::Conflict)
    ));
    let _lock = acquire_lock(&path).unwrap();
    assert!(matches!(save(&path, &after, &before), Err(SaveError::Busy)));
    assert_eq!(fs::read(&path).unwrap(), saved);
    assert_eq!(fs::read(&backup).unwrap(), original.as_slice());
}

#[test]
fn legacy_minor_units_keep_all_digits_and_missing_defaults_are_valid() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let mut before = records();
    let mut disk = json!({"life_context": before});
    let life = &mut disk["life_context"];
    life.as_object_mut()
        .unwrap()
        .remove("dismissed_insight_ids");
    life["finance"]["accounts"][0]["balance_minor"] = json!(9_007_199_254_740_993_i64);
    life["finance"]["holdings"][0]
        .as_object_mut()
        .unwrap()
        .remove("currency");
    fs::write(&path, serde_json::to_vec_pretty(&disk).unwrap()).unwrap();
    let original = read(&path).unwrap();
    assert_eq!(original, before);
    before.dismiss_insight("budget");
    save(&path, &original, &before).unwrap();
    assert_eq!(read(&path).unwrap(), before);
    assert!(fs::read_to_string(&path)
        .unwrap()
        .contains(r#""balance_minor":"9007199254740993""#));
}

#[test]
fn malformed_or_unknown_records_never_get_overwritten() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let before = records();
    let mut future = json!({"life_context":before});
    future["life_context"]["finance"]["transactions"][0]["future"] = json!(true);
    let rounded = json!({"life_context":before})
        .to_string()
        .replace(r#""quantity":0.0"#, r#""quantity":1e-400"#);
    for input in [
        "[".into(),
        "[]".into(),
        r#"{"threads":{}}"#.into(),
        r#"{"life_context":null}"#.into(),
        r#"{"life_context":{},"life_context":{}}"#.into(),
        future.to_string(),
        rounded,
    ] {
        fs::write(&path, &input).unwrap();
        assert!(read(&path).is_err());
        for original in [&before, &LifeContext::default()] {
            assert!(matches!(
                save(&path, original, &records()),
                Err(SaveError::Conflict)
            ));
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), input);
        assert!(!path.with_file_name("workspace.json.bak").exists());
    }
}

#[test]
fn account_removal_preserves_existing_links_but_new_dangling_links_fail() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let before = records();
    save(&path, &LifeContext::default(), &before).unwrap();
    let mut removed = before.clone();
    removed.finance.accounts.clear();
    save(&path, &before, &removed).unwrap();
    assert_eq!(read(&path).unwrap(), removed);
    let mut next = removed.clone();
    next.dismiss_insight("test");
    save(&path, &removed, &next).unwrap();
    for change_transaction in [true, false] {
        let mut invalid = next.clone();
        if change_transaction {
            Arc::make_mut(&mut invalid.finance.transactions[0]).account_id = Some("missing".into());
        } else {
            invalid.finance.holdings[0].account_id = Some("missing".into());
        }
        assert!(matches!(
            save(&path, &next, &invalid),
            Err(SaveError::Conflict)
        ));
    }
    assert_eq!(read(&path).unwrap(), next);
}

#[test]
fn invalid_or_colliding_ids_and_nonfinite_quantities_cannot_be_saved() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let mut duplicate = records();
    duplicate
        .finance
        .transactions
        .push(duplicate.finance.transactions[0].clone());
    let mut blank = records();
    blank.health.habits[0].id = " ".into();
    let mut nonfinite = records();
    nonfinite.finance.holdings[0].quantity = f64::NAN;
    for invalid in [duplicate, blank, nonfinite] {
        assert!(save(&path, &LifeContext::default(), &invalid).is_err());
        assert!(!path.exists());
        fs::write(&path, json!({"life_context":invalid}).to_string()).unwrap();
        assert!(read(&path).is_err());
        fs::remove_file(&path).unwrap();
    }
}

#[cfg(unix)]
#[test]
fn neither_workspace_nor_backup_may_follow_symlinks() {
    use std::os::unix::fs::symlink;
    let dir = tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let target = dir.path().join("other.json");
    fs::write(&target, "{}").unwrap();
    symlink(&target, &path).unwrap();
    assert!(read(&path).is_err());
    assert!(save(&path, &LifeContext::default(), &records()).is_err());
    fs::remove_file(&path).unwrap();
    fs::write(&path, r#"{"threads":[]}"#).unwrap();
    symlink(&target, path.with_file_name("workspace.json.bak")).unwrap();
    assert!(save(&path, &LifeContext::default(), &records()).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), r#"{"threads":[]}"#);
    assert_eq!(fs::read_to_string(&target).unwrap(), "{}");
}
