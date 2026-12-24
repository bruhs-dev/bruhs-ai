use super::parse;

fn args(list: [&str; 6]) -> Vec<String> {
    list.map(String::from).to_vec()
}

#[test]
fn the_standard_and_matched_references_differ_only_by_the_model_name() {
    let (standard, rest) = parse(&args([
        "compact",
        "opened",
        "dark",
        "none",
        "--threads",
        "3",
    ]))
    .unwrap();
    let (matched, _) = parse(&args([
        "compact",
        "opened",
        "dark",
        "sonnet",
        "--threads",
        "3",
    ]))
    .unwrap();
    assert_eq!(rest, ["--threads", "3"]);
    assert_eq!(standard.model, None);
    assert_eq!(matched.model.as_deref(), Some("sonnet"));
    assert_eq!(standard.size, matched.size);
    assert_eq!(standard.steps, matched.steps);
}

#[test]
fn an_unknown_scene_is_refused() {
    for bad in [
        ["tall", "live", "dark", "none", "", ""],
        ["wide", "all", "dark", "none", "", ""],
        ["wide", "live", "dim", "none", "", ""],
    ] {
        assert!(parse(&args(bad)).is_err(), "{bad:?}");
    }
}
