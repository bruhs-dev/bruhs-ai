/// The signal's last-run time is one index lookup, not a scan of every
/// run's JSON.
#[test]
fn the_last_run_change_reads_an_index() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let (connection, _lock) = super::super::open(&dir.path().join("reactive.db")).unwrap();
    let plan: Vec<String> = connection
        .prepare(&format!("EXPLAIN QUERY PLAN {}", super::RUNS_AT))
        .unwrap()
        .query_map([], |row| row.get::<_, String>(3))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert!(
        plan.iter()
            .any(|step| step.contains("INDEX reactive_runs_updated")),
        "{plan:?}"
    );
    assert!(
        !plan.iter().any(|step| step.starts_with("SCAN")),
        "{plan:?}"
    );
}
