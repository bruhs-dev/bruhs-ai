use super::*;

#[test]
fn new_should_reject_whitespace_only_content() {
    assert_eq!(
        CaptureRecord::new(CaptureKind::Task, " \n ", 10),
        Err(CaptureError::Empty)
    );
}

#[test]
fn new_should_split_title_and_body_without_losing_text() {
    let record = CaptureRecord::new(
        CaptureKind::Note,
        "Launch decision\nUse the smaller rollout cohort.",
        10,
    )
    .expect("valid capture");

    assert_eq!(record.title, "Launch decision");
    assert_eq!(record.body, "Use the smaller rollout cohort.");
}

#[test]
fn new_should_truncate_unicode_titles_on_character_boundaries() {
    let content = "🫐".repeat(CAPTURE_TITLE_CHARS + 1);
    let record =
        CaptureRecord::new(CaptureKind::MessageDraft, &content, 10).expect("valid capture");

    assert_eq!(record.title.chars().count(), CAPTURE_TITLE_CHARS + 1);
}

#[test]
fn content_should_round_trip_title_and_body() {
    let record =
        CaptureRecord::new(CaptureKind::Event, "Planning\nBring notes", 10).expect("valid capture");

    assert_eq!(record.content(), "Planning\nBring notes");
}

#[test]
fn with_target_should_link_the_created_domain_record() {
    let record = CaptureRecord::new(CaptureKind::Contact, "Ada", 10)
        .expect("valid capture")
        .with_target("person-1");

    assert_eq!(record.target_id.as_deref(), Some("person-1"));
}
