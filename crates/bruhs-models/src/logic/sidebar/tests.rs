use super::*;

fn facts(id: &str) -> SidebarFacts<'_> {
    SidebarFacts {
        id,
        updated_at_ms: 1_000,
        idle_settle_after_ms: Some(SETTLED_AFTER_MS),
        pinned: false,
        settled: false,
        pin_rank: None,
        active_rank: None,
        snoozed_until_ms: None,
        working: false,
        needs_you: false,
        active: false,
        unread: false,
    }
}

const NOW: i64 = 10 * SETTLED_AFTER_MS;

#[test]
fn age_settles_a_pin_and_a_manual_flag_wins() {
    let mut old = facts("old");
    old.updated_at_ms = NOW - SETTLED_AFTER_MS;
    old.pinned = true;
    assert!(is_settled(&old, NOW));
    let mut fresh = facts("fresh");
    fresh.updated_at_ms = NOW - 10;
    fresh.settled = true;
    assert!(is_settled(&fresh, NOW));
    fresh.working = true;
    assert!(!is_settled(&fresh, NOW));
    fresh.working = false;
    fresh.needs_you = true;
    assert!(!is_settled(&fresh, NOW));
}

#[test]
fn shelves_follow_snooze_then_settled_then_pin_then_working() {
    let mut pinned = facts("pin");
    pinned.pinned = true;
    pinned.updated_at_ms = NOW;
    let mut active = facts("live");
    active.updated_at_ms = NOW;
    let mut working = facts("run");
    working.working = true;
    working.updated_at_ms = NOW - 5;
    let mut snoozed = facts("later");
    snoozed.snoozed_until_ms = Some(NOW + 1_000);
    snoozed.pinned = true;
    let mut settled = facts("done");
    settled.settled = true;
    let groups = group_threads(&[settled, snoozed, working, active, pinned], NOW, true);
    assert_eq!(groups.pinned, vec!["pin"]);
    assert_eq!(groups.active, vec!["live"]);
    assert_eq!(groups.working, vec!["run"]);
    assert_eq!(groups.snoozed, vec!["later"]);
    assert_eq!(groups.settled, vec!["done"]);
}

#[test]
fn approval_leaves_the_working_and_snoozed_shelves() {
    let mut waiting = facts("ask");
    waiting.working = true;
    waiting.needs_you = true;
    waiting.snoozed_until_ms = Some(NOW + 5_000);
    let groups = group_threads(&[waiting], NOW, true);
    assert_eq!(groups.active, vec!["ask"]);
    assert!(groups.working.is_empty());
    assert!(groups.snoozed.is_empty());
}

#[test]
fn unranked_threads_sit_above_arranged_ones() {
    let mut arranged = facts("old");
    arranged.active_rank = Some(0);
    arranged.updated_at_ms = NOW;
    let mut fresh = facts("new");
    fresh.updated_at_ms = NOW - 50;
    let groups = group_threads(&[arranged, fresh], NOW, false);
    assert_eq!(groups.active, vec!["new", "old"]);
}

#[test]
fn working_section_orders_active_by_recency_and_blocks_reorder() {
    let mut older = facts("older");
    older.updated_at_ms = NOW - 100;
    older.active_rank = Some(0);
    let mut newer = facts("newer");
    newer.updated_at_ms = NOW;
    newer.active_rank = Some(5);
    let groups = group_threads(&[older, newer], NOW, true);
    assert_eq!(groups.active, vec!["newer", "older"]);
    assert_eq!(
        drag_effect(SidebarSection::Active, SidebarSection::Active, 0, true),
        DragEffect::None
    );
    assert_eq!(
        drag_effect(SidebarSection::Active, SidebarSection::Active, 1, false),
        DragEffect::ReorderActive(1)
    );
}

#[test]
fn drops_match_the_section_they_land_on() {
    assert_eq!(
        drag_effect(SidebarSection::Active, SidebarSection::Pinned, 0, false),
        DragEffect::PinAt(0)
    );
    assert_eq!(
        drag_effect(SidebarSection::Pinned, SidebarSection::Active, 2, false),
        DragEffect::UnpinAt(2)
    );
    assert_eq!(
        drag_effect(SidebarSection::Active, SidebarSection::Settled, 0, false),
        DragEffect::Settle
    );
    assert_eq!(
        drag_effect(SidebarSection::Settled, SidebarSection::Active, 0, true),
        DragEffect::UnsettleAt(0)
    );
    assert_eq!(
        drag_effect(SidebarSection::Snoozed, SidebarSection::Active, 1, true),
        DragEffect::WakeAt(1)
    );
    assert_eq!(
        drag_effect(SidebarSection::Active, SidebarSection::Snoozed, 0, false),
        DragEffect::None
    );
    assert_eq!(
        drag_effect(SidebarSection::Active, SidebarSection::Working, 0, true),
        DragEffect::None
    );
}

#[test]
fn place_id_moves_without_duplicating() {
    assert_eq!(place_id(&["a", "b", "c"], "a", 2), vec!["b", "c", "a"]);
    assert_eq!(place_id(&["a", "b"], "c", 0), vec!["c", "a", "b"]);
    assert_eq!(
        ranks_for(&["b", "a"]),
        vec![("b".into(), 0), ("a".into(), 1)]
    );
}

#[test]
fn snooze_duration_and_presets() {
    assert_eq!(snooze_after(1_000, 0, SnoozeUnit::Days), None);
    assert_eq!(
        snooze_after(1_000, 1, SnoozeUnit::Days),
        Some(1_000 + 86_400_000)
    );
    // Noon on a UTC day. Later today is 18:00 that day.
    let day = 86_400_000_i64;
    let noon = day * 100 + 15 * 3_600_000;
    let presets = snooze_presets(noon, 0);
    let labels: Vec<_> = presets.iter().map(|preset| preset.label).collect();
    assert_eq!(
        labels,
        ["In 1 hour", "Later today", "Tomorrow", "Next week"]
    );
    assert_eq!(presets[0].when, SnoozeWhen::InAnHour);
    assert_eq!(presets[0].until_ms, noon + 3_600_000);
    assert_eq!(presets[1].until_ms, day * 100 + 18 * 3_600_000);
    assert_eq!(presets[2].until_ms, day * 101 + 9 * 3_600_000);
    assert_eq!(presets[3].until_ms, day * 107 + 9 * 3_600_000);
    let evening = day * 100 + 19 * 3_600_000;
    assert_eq!(
        snooze_presets(evening, 0)[1].until_ms,
        evening + 3 * 3_600_000
    );
}

#[test]
fn custom_snooze_prefers_a_duration_then_a_future_time() {
    let now = 1_000_000;
    let later = now + 60_000;
    assert_eq!(
        custom_snooze_until(now, " 2 ", SnoozeUnit::Hours, Some(later)),
        Some(now + 2 * 3_600_000),
        "a duration wins over the picked time"
    );
    assert_eq!(
        custom_snooze_until(now, "", SnoozeUnit::Hours, Some(later)),
        Some(later)
    );
    assert_eq!(
        custom_snooze_until(now, "0", SnoozeUnit::Days, Some(later)),
        Some(later)
    );
    assert_eq!(
        custom_snooze_until(now, "abc", SnoozeUnit::Days, Some(now)),
        None,
        "a past time keeps the dialog open"
    );
    assert_eq!(custom_snooze_until(now, "", SnoozeUnit::Days, None), None);
    assert_eq!(SnoozeUnit::from_label("minutes"), SnoozeUnit::Minutes);
    assert_eq!(
        SnoozeUnit::from_label("weeks"),
        SnoozeUnit::Hours,
        "hours is the default"
    );
    assert_eq!(
        SnoozeUnit::ALL.map(SnoozeUnit::label),
        ["minutes", "hours", "days"]
    );
}

#[test]
fn thread_menu_rows_are_one_list_for_both_apps() {
    let labels = |facts: ThreadMenuFacts| -> Vec<&'static str> {
        thread_menu(facts, 0, 0)
            .iter()
            .map(|row| {
                if *row == ThreadMenuEntry::Separator {
                    "---"
                } else {
                    row.label()
                }
            })
            .collect()
    };
    assert_eq!(
        labels(ThreadMenuFacts::default()),
        [
            "Pin",
            "Settle",
            "---",
            "In 1 hour",
            "Later today",
            "Tomorrow",
            "Next week",
            "Custom…",
            "---",
            "Rename",
            "Regenerate title",
            "---",
            "Delete thread",
        ]
    );
    let busy = ThreadMenuFacts {
        pinned: true,
        settled: true,
        snoozed: true,
        title_action_disabled: true,
        has_draft: true,
        has_project: true,
        archive: Some(false),
    };
    assert_eq!(
        labels(busy),
        [
            "Unpin",
            "Unsettle",
            "Wake thread",
            "Project settings",
            "---",
            "In 1 hour",
            "Later today",
            "Tomorrow",
            "Next week",
            "Custom…",
            "---",
            "Rename",
            "Regenerate title",
            "Discard draft",
            "---",
            "Archive thread",
            "Delete thread",
        ]
    );
    let rows = thread_menu(busy, 0, 0);
    assert!(
        !rows.contains(&ThreadMenuEntry::RegenerateTitle { enabled: true }),
        "the client can disable title regeneration"
    );
    assert!(
        rows.contains(&ThreadMenuEntry::Archive { enabled: false }),
        "a running thread can't be archived"
    );
    assert_eq!(rows.last(), Some(&ThreadMenuEntry::Delete));
    assert!(rows
        .iter()
        .filter(|row| row.destructive())
        .eq([&ThreadMenuEntry::Delete]));
    assert!(!ThreadMenuEntry::Separator.enabled());
    assert!(ThreadMenuEntry::SnoozeCustom.enabled());
}

#[test]
fn archive_copy_is_shared() {
    assert_eq!(
        thread_archive_question("Plan"),
        "Archive \u{201c}Plan\u{201d}?"
    );
    assert_eq!(archived_timing(true, "3m"), "Archived 3m ago");
    assert_eq!(archived_timing(true, "now"), "Archived just now");
    assert_eq!(archived_timing(false, "2d"), "Last active 2d ago");
    assert_eq!(archived_count(1), "1 archived thread");
    assert_eq!(archived_count(3), "3 archived threads");
}

#[test]
fn the_delete_shortcut_is_command_backspace() {
    for key in ["Backspace", "backspace", "Delete", "delete"] {
        assert!(is_thread_delete_key(key, true, false, false), "{key}");
    }
    assert!(!is_thread_delete_key("Backspace", false, false, false));
    assert!(!is_thread_delete_key("Backspace", true, true, false));
    assert!(!is_thread_delete_key("Backspace", true, false, true));
    assert!(!is_thread_delete_key("d", true, false, false));
    assert_eq!(
        thread_delete_question("Fix parser"),
        "Delete \u{201c}Fix parser\u{201d}?"
    );
}

#[test]
fn title_instructions_apply_prefix_and_cap() {
    assert_eq!(
        apply_title_instructions("Fix the parser", "prefix: bruhs\nmax 12"),
        "bruhs Fix th"
    );
    assert_eq!(apply_title_instructions("   ", ""), "New thread");
    assert_eq!(
        apply_title_instructions("bruhs notes", "prefix: bruhs"),
        "bruhs notes"
    );
}

#[test]
fn undo_lasts_five_seconds() {
    assert!(undo_open(1_000, 1_000 + UNDO_MS - 1));
    assert!(!undo_open(1_000, 1_000 + UNDO_MS));
}
