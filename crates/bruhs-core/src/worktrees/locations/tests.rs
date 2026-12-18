use super::*;
#[test]
fn changing_locations_preserves_old_checkouts_and_rejects_unowned_folders() {
    let fixture = bruhs_os::temp::tempdir().unwrap();
    let original = fixture.path().join("data/worktrees");
    let target = fixture.path().join("custom");
    fs::create_dir(&target).unwrap();
    let chosen = choose_in(&original, Some(&target)).unwrap();
    assert_eq!(active_in(&original).unwrap(), chosen);
    assert!(choose_in(&original, Some(&chosen)).is_err());
    choose_in(&original, None).unwrap();
    assert_eq!(active_in(&original).unwrap(), original);
    assert!(all_in(&original).unwrap().contains(&chosen));
    choose_in(&original, Some(&target)).unwrap();
    fs::write(chosen.join(MARKER), "foreign").unwrap();
    assert!(active_in(&original).is_err());
    assert!(!all_in(&original).unwrap().contains(&chosen));
    assert!(choose_in(&original, Some(&target)).is_err());
}
