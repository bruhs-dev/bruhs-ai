use super::*;

#[test]
fn insert_keeps_first_position_and_replaces_value() {
    let mut map = OrderedMap::new();
    assert_eq!(map.insert("b", 1), None);
    assert_eq!(map.insert("a", 2), None);
    assert_eq!(map.insert("b", 3), Some(1));
    assert_eq!(map.as_slice(), [("b", 3), ("a", 2)]);
    assert_eq!(map.get("a"), Some(&2));
    assert_eq!(map["b"], 3);
    assert!(map.contains_key("b"));
    assert_eq!(map.keys().copied().collect::<Vec<_>>(), ["b", "a"]);
}

#[test]
fn removal_swaps_and_retain_keep_order() {
    let mut map: OrderedMap<_, _> = [("a", 1), ("b", 2), ("c", 3), ("d", 4)].into();
    assert_eq!(map.shift_remove("b"), Some(2));
    assert_eq!(map.shift_remove("x"), None);
    assert_eq!(map.as_slice(), [("a", 1), ("c", 3), ("d", 4)]);
    map.swap_indices(0, 2);
    assert_eq!(map.as_slice(), [("d", 4), ("c", 3), ("a", 1)]);
    map.retain(|_, v| *v != 3);
    assert_eq!(map.as_slice(), [("d", 4), ("a", 1)]);
    if let Some(v) = map.get_mut("a") {
        *v = 9;
    }
    assert_eq!(map.get_index(1), Some((&"a", &9)));
    map.clear();
    assert!(map.is_empty());
}

#[test]
fn equality_ignores_order_like_indexmap() {
    let a: OrderedMap<_, _> = [("x", 1), ("y", 2)].into();
    let b: OrderedMap<_, _> = [("y", 2), ("x", 1)].into();
    let c: OrderedMap<_, _> = [("x", 1), ("y", 3)].into();
    assert_eq!(a, b);
    assert_ne!(a.as_slice(), b.as_slice());
    assert_ne!(a, c);
    assert_ne!(a, OrderedMap::from([("x", 1)]));
    assert_eq!(format!("{a:?}"), r#"{"x": 1, "y": 2}"#);
}

#[test]
fn json_keeps_order_and_repeated_keys_keep_first_position() {
    let map: OrderedMap<String, u8> = serde_json::from_str(r#"{"z":1,"a":2,"z":3,"m":4}"#).unwrap();
    let entries: Vec<_> = map.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    assert_eq!(entries, [("z", 3), ("a", 2), ("m", 4)]);
    assert_eq!(
        serde_json::to_string(&map).unwrap(),
        r#"{"z":3,"a":2,"m":4}"#
    );
    assert!(serde_json::from_str::<OrderedMap<String, u8>>("[]").is_err());
    let empty: OrderedMap<String, u8> = serde_json::from_str("{}").unwrap();
    assert!(empty.is_empty());
}
