use super::*;
use serde_json::json;

#[test]
fn excerpt_stops_at_a_sentence_or_eighty_unicode_characters() {
    assert_eq!(preview("Nice! Hidden."), "Nice!");
    assert_eq!(preview("Line\nchange? Hidden."), "Line change?");
    assert_eq!(preview("   "), "");
    let eighty = "🍑".repeat(80);
    assert_eq!(preview(&eighty), eighty);
    assert_eq!(preview(&format!("{eighty}x")), format!("{eighty}…"));
    let short = "🍊".repeat(79);
    assert_eq!(preview(&format!("{short} x")), format!("{short}…"));
}

fn meeting(decisions: &[&str]) -> Meeting {
    let mut meeting = Meeting::new("Planning", 1.);
    meeting.ended_at_ms = Some(66001.);
    meeting.summary = Some(
        serde_json::from_value(json!({
            "tldr":"Plan agreed.","decisions":decisions,"action_items":[],"topics":[]
        }))
        .unwrap(),
    );
    meeting
}

#[test]
fn removing_a_filed_row_keeps_the_layout_and_saved_live_state_for_the_remainder() {
    let first = Arc::new(Record::from(meeting(&[])));
    let second = Arc::new(Record::from(meeting(&[])));
    let rows = Rows::new(vec![recording(1, &first), recording(2, &second)]).unwrap();
    let mut history = History {
        in_folder: true,
        result: Some(Ok(Arc::new(Results {
            rows: decorate(rows, Section::All),
            links: vec![Link::Meeting(first), Link::Meeting(second)],
        }))),
        ..Default::default()
    };
    history.remove_filed_row(1);
    let data = history.result.unwrap().unwrap();
    assert_eq!(data.links.len(), 1);
    assert_eq!(data.rows.items()[0].id, 2);
    assert_eq!(data.rows.cell_height_at(0), Some(80));
    let text = data.rows.items()[0].display_text(" ");
    assert!(text.contains("Live") && text.contains("Plan agreed."));
    assert!(!text.contains("1m 6s") && !text.contains("live now"));
}

#[test]
fn refreshing_decisions_keeps_duplicate_keys_and_rejects_retired_rows() {
    let saved = meeting(&["Keep", "Drop", "Keep"]);
    let other = Arc::new(Record::from(meeting(&["Keep"])));
    let before = Arc::new(Record::from(saved.clone()));
    let mut replacement = saved;
    replacement.summary = meeting(&["Keep", "Keep", "New"]).summary;
    let after = Arc::new(Record::from(replacement.clone()));
    let rows = Rows::new(vec![
        Item::new(0, "Other meeting"),
        Item::new(1, "Keep"),
        Item::new(2, "Drop"),
        Item::new(3, "Keep"),
        Item::new(4, "Keep"),
    ])
    .unwrap();
    let mut history = History {
        section: Some(Section::Decisions),
        next: 5,
        result: Some(Ok(Arc::new(Results {
            rows: decorate(rows, Section::Decisions),
            links: vec![
                Link::Meeting(other.clone()),
                Link::Meeting(before.clone()),
                Link::Meeting(before.clone()),
                Link::Meeting(before.clone()),
                Link::Meeting(other.clone()),
            ],
        }))),
        ..Default::default()
    };
    history.replace_meeting(&before, &after);
    replacement.summary = None;
    let cleared = Arc::new(Record::from(replacement));
    history.replace_meeting(&before, &cleared);
    let data = history.result.as_ref().unwrap().as_ref().unwrap();
    let labels: Vec<_> = data
        .rows
        .items()
        .iter()
        .map(|row| (row.id, row.label.as_ref()))
        .collect();
    assert_eq!(
        labels,
        [
            (0, "Other meeting"),
            (1, "Keep"),
            (3, "Keep"),
            (5, "New"),
            (4, "Keep")
        ]
    );
    assert!(data.rows.position(2).is_none());
    assert_eq!(return_row(data, 2, &after), 1);
    assert_eq!(return_row(data, 3, &after), 3);
    assert!(data.links[1..4]
        .iter()
        .all(|link| matches!(link, Link::Meeting(record) if Arc::ptr_eq(record, &after))));
    history.replace_meeting(&after, &cleared);
    let data = history.result.unwrap().unwrap();
    assert_eq!(data.rows.items().len(), 2);
    assert_eq!(data.rows.items()[0].id, 0);
    assert_eq!(data.rows.items()[1].id, 4);
    assert!(data
        .links
        .iter()
        .all(|link| matches!(link, Link::Meeting(record) if Arc::ptr_eq(record, &other))));
}
