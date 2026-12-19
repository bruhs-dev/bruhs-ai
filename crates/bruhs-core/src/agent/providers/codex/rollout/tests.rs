use super::*;

fn count(total_in: u64, total_cached: u64, total_out: u64, last_in: u64) -> String {
    format!(
        r#"{{"type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{{"input_tokens":{total_in},"cached_input_tokens":{total_cached},"output_tokens":{total_out},"reasoning_output_tokens":0}},"last_token_usage":{{"input_tokens":{last_in},"cached_input_tokens":0,"output_tokens":1,"reasoning_output_tokens":0}}}}}}}}"#
    )
}

/// Real totals from a codex-cli 0.166 thread: 21,739 → 43,496 → 74,625.
#[test]
fn a_turn_spends_the_total_minus_the_previous_total() {
    let before = format!(
        "{}\n{}\n",
        count(21_739, 13_184, 5, 21_739),
        count(43_496, 34_688, 16, 21_757)
    );
    let during = format!(
        "{{\"type\":\"response_item\"}}\n{}\n{}\n",
        count(60_000, 45_000, 20, 16_504),
        count(74_625, 56_320, 37, 31_129)
    );
    let contents = format!("{before}{during}");
    let usage = turn_usage(&contents, before.len()).expect("turn usage");
    assert_eq!(usage.input_tokens, 74_625 - 43_496);
    assert_eq!(usage.cached_input_tokens, 56_320 - 34_688);
    assert_eq!(usage.output_tokens, 21);
    assert_eq!(usage.context_input_tokens, Some(31_129), "last request");
}

#[test]
fn a_new_thread_starts_from_zero() {
    let contents = format!("{}\n", count(19_956, 13_184, 10, 19_956));
    let usage = turn_usage(&contents, 0).expect("turn usage");
    assert_eq!(usage.input_tokens, 19_956);
    assert_eq!(usage.context_input_tokens, Some(19_956));
}

#[test]
fn no_token_count_this_turn_is_none_and_null_info_is_skipped() {
    let before = format!("{}\n", count(10, 0, 1, 10));
    let null = r#"{"type":"event_msg","payload":{"type":"token_count","info":null}}"#;
    let contents = format!("{before}{null}\n");
    assert_eq!(turn_usage(&contents, before.len()), None);
    assert_eq!(turn_usage("", 0), None);
}

#[test]
fn rollouts_are_found_by_thread_id_newest_day_first() {
    let home = bruhs_os::temp::tempdir().unwrap();
    let old = home.path().join("sessions/2026/10/01");
    let new = home.path().join("sessions/2026/11/07");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::create_dir_all(&new).unwrap();
    std::fs::write(old.join("rollout-2026-10-01T00-00-00-other.jsonl"), "").unwrap();
    let wanted = new.join("rollout-2026-11-07T21-34-23-thread-9.jsonl");
    std::fs::write(&wanted, "").unwrap();
    assert_eq!(find_rollout(home.path(), "thread-9"), Some(wanted));
    assert_eq!(find_rollout(home.path(), "missing"), None);
    assert_eq!(find_rollout(&home.path().join("nope"), "thread-9"), None);
}

#[test]
fn an_explicit_codex_home_wins() {
    let env = vec![("CODEX_HOME".to_string(), "/x".to_string())];
    assert_eq!(codex_home(&env, &[], true), Some(PathBuf::from("/x")));
}

/// The SDK must look where the CLI writes: the child's `HOME`, not ours.
#[test]
fn the_childs_environment_decides() {
    let ours = |key: &str| (key == "HOME").then(|| std::ffi::OsString::from("/ours"));
    let home = vec![("HOME".to_string(), "/x".to_string())];
    assert_eq!(child_var("HOME", &home, &[], true, ours), Some("/x".into()));
    assert_eq!(
        child_var("HOME", &[], &[], true, ours),
        Some("/ours".into())
    );
    assert_eq!(
        child_var("HOME", &[], &[], false, ours),
        None,
        "not inherited"
    );
    assert_eq!(
        child_var("HOME", &[], &["HOME".to_string()], true, ours),
        None,
        "removed"
    );
}
