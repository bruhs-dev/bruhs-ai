use super::run;

#[test]
fn startup_auth_requires_an_explicit_strategy() {
    assert!(matches!(run(&[]), Err(error) if error.contains("original or shared")));
    assert!(matches!(run(&["other".into()]), Err(error) if error.contains("original or shared")));
}

#[test]
fn startup_auth_rejects_repeated_restorations_before_writing_state() {
    let directory = bruhs_os::temp::Builder::new()
        .prefix("bruhs-native-perf-")
        .tempdir()
        .unwrap();
    let args = [
        "shared".into(),
        "--fixture-dir".into(),
        directory.path().to_str().unwrap().into(),
        "--threads".into(),
        "1".into(),
        "--samples".into(),
        "2".into(),
        "--warmups".into(),
        "0".into(),
    ];
    assert!(matches!(run(&args), Err(error) if error.contains("one restoration per process")));
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
}
