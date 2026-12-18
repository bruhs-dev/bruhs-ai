use super::ProseEntry;

#[test]
fn nested_images_keep_table_structure_and_require_exact_approval() {
    let mut entry = ProseEntry::default();
    entry.update(&"| Picture |\n| --- |\n| ![A](https://example.com/a.png) |".into());
    assert!(!entry.markdown().contains("![A]"));
    let sources = entry.sources.iter().cloned().collect::<Vec<_>>();
    entry.approve(&sources);
    assert!(entry.markdown().contains("![A]"));
    entry.update(&"| Picture |\n| --- |\n| ![A](https://example.com/a.png) ![B](https://example.com/b.png) |".into());
    assert!(entry.markdown().contains("![A]"));
    assert!(!entry.markdown().contains("![B]"));
}

#[test]
fn local_list_images_use_only_captured_signed_resources() {
    let mut entry = ProseEntry::default();
    entry.update(&"- ![Diagram](./diagram.png)".into());
    assert!(!entry.markdown().contains("![Diagram]"));
    entry.paths.insert(
        "./diagram.png".into(),
        "http://127.0.0.1:3001/api/agent/rich-response/asset/token/diagram.png".into(),
    );
    entry.dirty = true;
    let markdown = entry.markdown();
    assert!(markdown.starts_with("- ![Diagram]"));
    assert!(markdown.contains("/asset/token/diagram.png"));
    assert!(!markdown.contains("(./diagram.png)"));
}
