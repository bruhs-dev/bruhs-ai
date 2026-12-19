use super::{choices, CUSTOM};
#[test]
fn fence_language_search_prioritizes_aliases_and_retains_custom_labels() {
    for (query, id) in [
        ("js", "javascript"),
        ("  PATCH ", "diff"),
        ("ts", "typescript"),
        ("c#", "csharp"),
        ("txt", ""),
    ] {
        let options = choices("MyDSL", query);
        let first = options
            .iter()
            .find(|option| option.matches_search(None, query))
            .unwrap();
        assert_eq!(first.value.as_ref(), id, "{query}");
    }
    let rows = choices("MyDSL", "");
    assert_eq!(rows[0].label, "MyDSL");
    assert_eq!(rows[0].value.as_ref(), CUSTOM);
    assert_eq!(rows[1].value.as_ref(), "");
    assert_eq!(choices("rs", "")[0].value.as_ref(), "");
}
