use super::*;

fn state(name: &str, status: BruhStatus) -> BruhState {
    BruhState {
        agent_id: format!("id-{name}"),
        name: name.to_string(),
        look: BruhLook::default(),
        access: BruhAccess::default(),
        effort: None,
        status,
        next_wake_ms: None,
        unread: 0,
        computer: false,
        vault: Vec::new(),
        apps: Vec::new(),
        mail: Vec::new(),
    }
}

#[test]
fn defaults_are_todays_bruh_read_only_and_quiet() {
    let look = BruhLook::default();
    assert_eq!(
        (look.look, look.face, look.mouth),
        (Look::Front, BruhColor::Bruh, MouthColor::Bruh)
    );
    assert_eq!(look.face.rgb(), BRUH_FACE_RGB);
    assert_eq!(look.mouth.rgb(), BRUH_MOUTH_RGB);
    let access = BruhAccess::default();
    assert_eq!(access.level, AccessLevel::ReadOnly);
    assert!(!access.send_as_me && !access.can_deliver);
    let empty: BruhProfile = serde_json::from_str("{}").unwrap();
    assert_eq!(empty, BruhProfile::default());
}

#[test]
fn persimmon_is_never_a_bruh_colour_and_unknown_values_fall_back() {
    assert!(BruhColor::ALL
        .iter()
        .all(|c| c.label() != "Persimmon" && c.rgb() != 0x00e6_974d));
    assert_eq!(
        serde_json::from_str::<BruhColor>("\"persimmon\"").unwrap(),
        BruhColor::Bruh
    );
    assert_eq!(
        serde_json::from_str::<AccessLevel>("\"root\"").unwrap(),
        AccessLevel::ReadOnly
    );
    let future: BruhLook = serde_json::from_str(r#"{"face":"pandan","sparkle":true}"#).unwrap();
    assert_eq!(future.face, BruhColor::Pandan);
}

#[test]
fn status_priority_is_off_paused_needs_you_working_asleep() {
    assert_eq!(status_for(false, true, true, true), BruhStatus::Off);
    assert_eq!(status_for(true, true, true, true), BruhStatus::Paused);
    assert_eq!(status_for(true, false, true, true), BruhStatus::NeedsYou);
    assert_eq!(status_for(true, false, false, true), BruhStatus::Working);
    assert_eq!(status_for(true, false, false, false), BruhStatus::Asleep);
}

#[test]
fn the_rail_puts_bruhs_that_need_you_first_then_by_name() {
    let mut states = vec![
        state("zed", BruhStatus::NeedsYou),
        state("Amy", BruhStatus::Asleep),
        state("bo", BruhStatus::Working),
        state("al", BruhStatus::Off),
        state("Cy", BruhStatus::Asleep),
    ];
    rail_order(&mut states);
    let names: Vec<&str> = states.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["zed", "bo", "Amy", "Cy", "al"]);
}

#[test]
fn status_lines_are_short_labels() {
    assert_eq!(
        status_line(BruhStatus::Asleep, Some("08:00")),
        "Wakes 08:00"
    );
    assert_eq!(status_line(BruhStatus::Asleep, None), "Asleep");
    assert_eq!(
        status_line(BruhStatus::NeedsYou, Some("08:00")),
        "Needs you"
    );
}

#[test]
fn an_older_service_is_noticed_whether_it_serves_or_waits() {
    assert_eq!(service_notice(0, None), Some(ServiceNotice::ServingOld));
    assert_eq!(
        service_notice(CREW_PROTOCOL, Some(0)),
        Some(ServiceNotice::InstalledOld)
    );
    assert_eq!(service_notice(CREW_PROTOCOL, Some(CREW_PROTOCOL)), None);
    assert_eq!(service_notice(CREW_PROTOCOL, None), None);
    assert!(!service_is_current(0) && service_is_current(CREW_PROTOCOL));
}

#[test]
fn a_role_snapshot_fills_a_draft_and_keeps_the_fallback_model() {
    let role = ResolvedRole {
        id: "reviewer".into(),
        name: "Reviewer".into(),
        use_for: "PRs".into(),
        model: None,
        effort: Some("high".into()),
        access: None,
        instructions: "Review PRs.".into(),
    };
    let draft = draft_from_role(&role, "claude-sonnet-4-6");
    assert_eq!(draft.model, "claude-sonnet-4-6");
    assert_eq!(draft.effort.as_deref(), Some("high"));
    assert_eq!(draft.name, role.name);
    assert_eq!(draft.instructions, "Review PRs.");
}
