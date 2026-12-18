use super::*;
use bruhs_models::logic::attachments::HEIC_NOT_CONVERTED;

#[test]
fn title_text_omits_rendered_attachment_labels_and_keeps_user_text() {
    let file = UploadedFile {
        name: "chart.png".into(),
        path: "/upload/chart.png".into(),
    };
    for typed in ["", "Fix this", "Attached: chart.png"] {
        let content = visible_with_files(typed, &[], std::slice::from_ref(&file));
        let message = super::super::Message::user_with_files(content, vec![file.clone()]);
        assert_eq!(message.text_for_title(), typed);
    }
    let legacy = super::super::Message::user_with_files("Earlier text", vec![file]);
    assert_eq!(legacy.text_for_title(), "Earlier text");
}

#[test]
fn uploads_are_named_after_the_goal_and_absent_uploads_leave_it() {
    let goal = ThreadGoal {
        text: "Ship the viewer".into(),
        paused: false,
    };
    let plain = turn_prompt("hello", &[], &[], Some(&goal));
    assert!(plain.contains("hello"));
    assert!(plain.contains("Ship the viewer"));
    assert!(!plain.contains("Read these attached files"));

    let uploads = vec![UploadedFile {
        name: "note.txt".into(),
        path: "/tmp/note.txt".into(),
    }];
    let with_file = turn_prompt("hello", &[], &uploads, Some(&goal));
    assert!(with_file.contains("Read these attached files\nnote.txt /tmp/note.txt"));
    assert!(with_file.contains(&plain));
    let visible = visible_with_files("  hello  ", &[], &uploads);
    assert_eq!(visible, "hello\n\nAttached: note.txt");
    assert_eq!(visible_with_files("  hello  ", &[], &[]), "hello");
}

#[test]
fn a_failed_offer_blocks_send_until_it_is_removed() {
    let failed = DesktopFileOffer {
        id: "1".into(),
        name: "photo.HEIC".into(),
        kind: FileKind::Image,
        declared_bytes: 4,
        phase: DesktopOfferPhase::Failed {
            message: HEIC_NOT_CONVERTED.into(),
            retry: false,
        },
        bytes: None,
    };
    assert!(offers_block_send(&[failed]));
    assert!(!offers_block_send(&[]));
}
