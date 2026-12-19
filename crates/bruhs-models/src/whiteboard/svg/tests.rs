use super::*;
#[test]
fn svg_escapes_markup_and_contains_no_external_resource() {
    let mut board = benchmark_scene(1000).unwrap();
    board.shapes.get_mut("node-00000").unwrap().text = "<script>&\"".into();
    let svg = export_svg(&board, &BTreeMap::new(), None).unwrap();
    assert!(svg.contains("&lt;script&gt;&amp;&quot;"));
    assert!(!svg.contains("<script>"));
    assert!(!svg.contains("href=\"http"));
}
