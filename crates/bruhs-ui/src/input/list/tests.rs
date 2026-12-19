use super::*;

fn check(before: &str, expected: &str, key: Option<bool>) {
    let at = before.find('|').unwrap();
    let mut source = before.replace('|', "");
    let edit = match key {
        None => newline(&source, at..at, true),
        Some(outdent) => indent(&source, at..at, outdent),
    }
    .expect(before);
    source.replace_range(edit.range, &edit.text);
    assert_eq!(edit.selection.start, edit.selection.end);
    source.insert(edit.selection.start, '|');
    assert_eq!(source, expected);
}

#[test]
fn nest_items_at_the_existing_child_or_parent_content_column() {
    for (before, after) in [
        ("10. Parent\n11. 猫|猫", "10. Parent\n    1. 猫|猫"),
        (
            "1. Parent\n   05) Leaf\n2) |Item",
            "1. Parent\n   05) Leaf\n   06) |Item",
        ),
        (
            "- Parent\n   * Leaf\n- |Item\n  + Child",
            "- Parent\n   * Leaf\n   - |Item\n  + Child",
        ),
        ("1. Parent\n\n9. |Item", "1. Parent\n\n  9. |Item"),
        ("- [x] Parent\n- [ ] |Task", "- [x] Parent\n  - [ ] |Task"),
        ("-\tParent\n- |Item", "-\tParent\n    - |Item"),
    ] {
        check(before, after, Some(false));
    }
}

#[test]
fn outdent_renumbers_only_matching_ordered_siblings() {
    check(
        "09. Root\n    1. A|b\n    2. Leaf\n10. Another\n\n22. Final",
        "09. Root\n10. A|b\n    2. Leaf\n11. Another\n\n22. Final",
        Some(true),
    );
    check(
        "- Root\n  * A|b\n- Last",
        "- Root\n* A|b\n- Last",
        Some(true),
    );
    check("   - A|b", " - A|b", Some(true));
}

#[test]
fn empty_task_nested_under_an_ordinary_item_respects_the_chord() {
    let source = "- Parent\n  - [ ] ";
    let at = source.len();
    for (shift, expected) in [(true, "- Parent\n  - [ ] \n"), (false, "- Parent\n")] {
        let edit = newline(source, at..at, shift).unwrap();
        let mut result = source.to_owned();
        result.replace_range(edit.range, &edit.text);
        assert_eq!(result, expected);
        assert_eq!(edit.selection.start, result.len());
    }
    let siblings = format!("{source}\n  - [x] Done");
    let edit = newline(&siblings, at..at, false).unwrap();
    assert!(edit.range.is_empty() && edit.text.is_empty());
}

#[test]
fn newline_across_two_items_honors_the_chord() {
    let source = "1. Parent\n   1. Zebra\n   2. Last\n2. End";
    let selection = source.find("bra").unwrap()..source.find("st\n").unwrap();
    for (shift, expected) in [
        (true, "1. Parent\n   1. Ze\nst\n2. End"),
        (false, "1. Parent\n   1. Ze\n   1. st\n2. End"),
    ] {
        let edit = newline(source, selection.clone(), shift).unwrap();
        let mut result = source.to_owned();
        result.replace_range(edit.range, &edit.text);
        assert_eq!(result, expected);
        assert_eq!(edit.selection.start, expected.find("st\n").unwrap());
    }
}

#[test]
fn split_and_lift_items_in_place() {
    for (before, after) in [
        (
            "1. Parent\n   1. 猫|猫\n   2. More\n2. Last",
            "1. Parent\n   1. 猫\n   2. |猫\n   3. More\n2. Last",
        ),
        ("01) Z|ebra\n05) Other", "01) Z\n02) |ebra\n03) Other"),
        (
            "- Parent\n  - [x] Ze|bra\n- End",
            "- Parent\n  - [x] Ze\n  - [ ] |bra\n- End",
        ),
        (
            "1. Parent\n   - |\n   - More\n2. Last",
            "1. Parent\n2. |\n   - More\n3. Last",
        ),
        (
            "- Before\n- |\n  - Child\n- Last",
            "- Before\n- \n- |\n  - Child\n- Last",
        ),
        ("1. Parent\n2. |\n3. End", "1. Parent\n|\n3. End"),
    ] {
        check(before, after, None);
    }
}
