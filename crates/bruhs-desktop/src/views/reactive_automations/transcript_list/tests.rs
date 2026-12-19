use super::changed;

fn keys(keys: &[&str]) -> Vec<String> {
    keys.iter().map(|key| (*key).to_string()).collect()
}

#[test]
fn only_the_rows_that_changed_are_replaced() {
    let shown = keys(&["m3", "m4", "working:r"]);
    assert_eq!(changed(&shown, &shown), None);
    // Load earlier: two rows go in above m3.
    assert_eq!(
        changed(&shown, &keys(&["m1", "m2", "m3", "m4", "working:r"])),
        Some((0..0, 2))
    );
    // A reply takes the working line's place.
    assert_eq!(changed(&shown, &keys(&["m3", "m4", "m5"])), Some((2..3, 1)));
    // A first page loads above the working line.
    assert_eq!(changed(&keys(&["working:r"]), &shown), Some((0..0, 2)));
    // Repeated keys never count twice.
    assert_eq!(changed(&keys(&["a"]), &keys(&["a", "a"])), Some((1..1, 1)));
    assert_eq!(changed(&[], &keys(&["m1"])), Some((0..0, 1)));
}
