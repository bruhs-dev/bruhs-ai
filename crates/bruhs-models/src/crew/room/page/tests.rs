use super::*;
use crate::crew::BruhStatus;
use crate::reactive::{OutboxKind, RunTrigger};

fn state(id: &str, name: &str) -> BruhState {
    BruhState {
        agent_id: id.into(),
        name: name.into(),
        look: Default::default(),
        access: Default::default(),
        effort: None,
        status: BruhStatus::Asleep,
        next_wake_ms: None,
        unread: 0,
        computer: false,
        vault: Vec::new(),
        apps: Vec::new(),
        mail: Vec::new(),
    }
}

fn msg(seq: u64, author: RoomAuthor, text: &str) -> RoomMessage {
    RoomMessage {
        question: false,
        id: format!("m{seq}"),
        room_id: "r".into(),
        seq,
        author,
        text: text.into(),
        run_id: None,
        outbox_id: None,
        failed: false,
        created_at: EpochMs::saturating_from_i64(i64::try_from(seq).unwrap()),
    }
}

fn bruh(id: &str) -> RoomAuthor {
    RoomAuthor::Bruh {
        agent_id: id.into(),
    }
}

fn run(id: &str, agent: &str, status: &str, created: i64, room: &str) -> ReactiveRun {
    let mut run: ReactiveRun = serde_json::from_value(serde_json::json!({
        "id": id, "agent_id": agent, "source_id": null, "subscription_id": null,
        "event_id": null, "status": status, "prompt": id, "thread_id": "t",
        "session_id": null, "created_at": created, "updated_at": created,
        "not_before": created, "result": null, "error": null,
    }))
    .unwrap();
    run.trigger = Some(RunTrigger::Room {
        room_id: room.into(),
        message_id: "m1".into(),
        hop: 0,
        resumed: false,
    });
    run
}

fn item(id: &str) -> OutboxItem {
    let mut item: OutboxItem = serde_json::from_value(serde_json::json!({
        "id": id, "agent_id": "a", "run_id": "r", "kind": OutboxKind::Ask,
        "title": "t", "message": "m", "created_at": 1,
    }))
    .unwrap();
    item.approval = Some(crate::crew::ApprovalRequest {
        tool: "Bash".into(),
        summary: "Run ls".into(),
        fingerprint: "f".into(),
        state: crate::crew::ApprovalState::Waiting,
        detail: None,
    });
    item
}

#[test]
fn lines_follow_seq_with_cards_working_rows_and_system_lines() {
    let mut waiting = msg(4, bruh("a"), "Run ls?");
    waiting.outbox_id = Some("q1".into());
    let mut gone = msg(5, bruh("a"), "Run pwd?");
    gone.outbox_id = Some("gone".into());
    // Out of order on purpose: lines follow seq.
    let messages = [
        msg(2, bruh("a"), "On it"),
        msg(1, RoomAuthor::Owner, "@Ada go"),
        msg(
            3,
            RoomAuthor::System,
            "Bo is paused, so it did not get this message.",
        ),
        waiting,
        gone,
    ];
    let runs = [
        run("run1", "a", "running", 5, "r"),
        run("run2", "b", "running", 6, "other"),
        run("run3", "b", "completed", 7, "r"),
    ];
    let lines = room_lines(&messages, &runs, &[item("q1")], "r");
    assert!(matches!(&lines[0], RoomLine::Owner { text, .. } if text == "@Ada go"));
    assert!(matches!(&lines[1], RoomLine::Bruh { text, .. } if text == "On it"));
    assert!(matches!(&lines[2], RoomLine::System { .. }));
    assert!(matches!(&lines[3], RoomLine::Card { item, .. } if item.id == "q1"));
    assert!(matches!(&lines[4], RoomLine::Asked { summary, .. } if !summary.is_empty()));
    assert!(matches!(lines.last(), Some(RoomLine::Working { agent_id, .. }) if agent_id == "a"));
    assert_eq!(lines.len(), 6);
}

#[test]
fn lines_name_bruhs_by_their_current_name_or_former_bruh() {
    assert_eq!(
        author_name("a", &[state("a", "Ada Renamed")]),
        "Ada Renamed"
    );
    assert_eq!(author_name("gone", &[state("a", "Ada")]), FORMER_BRUH);
}

#[test]
fn line_keys_change_only_when_a_line_is_redrawn() {
    let line = |failed| RoomLine::Bruh {
        message_id: "m1".into(),
        agent_id: "a".into(),
        text: "hi".into(),
        failed,
        at: EpochMs::saturating_from_i64(1),
    };
    assert_eq!(room_line_key(&line(false)), room_line_key(&line(false)));
    assert_ne!(room_line_key(&line(false)), room_line_key(&line(true)));
    let card = |resolved: bool, state: crate::crew::ApprovalState| {
        let mut open = item("q1");
        if resolved {
            open.resolved_at = Some(EpochMs::saturating_from_i64(9));
        }
        open.approval.as_mut().unwrap().state = state;
        RoomLine::Card {
            message_id: "m4".into(),
            agent_id: "a".into(),
            item: open,
        }
    };
    let waiting = room_line_key(&card(false, crate::crew::ApprovalState::Waiting));
    assert_eq!(
        waiting,
        room_line_key(&card(false, crate::crew::ApprovalState::Waiting))
    );
    assert_ne!(
        waiting,
        room_line_key(&card(true, crate::crew::ApprovalState::Approved))
    );
    let working = RoomLine::Working {
        run_id: "run1".into(),
        agent_id: "a".into(),
    };
    assert_eq!(room_line_key(&working), "working:run1");
}

#[test]
fn the_transcript_follows_messages_that_load_above_a_working_line() {
    let runs = [run("run1", "a", "running", 5, "r")];
    // Opened while Ada works: only her working line until the page loads.
    let opened = room_follow_key(&room_lines(&[], &runs, &[], "r"));
    let messages = [
        msg(1, RoomAuthor::Owner, "@Ada go"),
        msg(2, bruh("b"), "Hi"),
    ];
    let loaded = room_follow_key(&room_lines(&messages, &runs, &[], "r"));
    assert_ne!(opened, loaded, "the last line is the same working line");
    assert_eq!(
        loaded,
        room_follow_key(&room_lines(&messages, &runs, &[], "r"))
    );
    // Ada's reply replaces her working line.
    let mut done = runs;
    done[0].status = RunStatus::Completed;
    let replied = [
        messages[0].clone(),
        messages[1].clone(),
        msg(3, bruh("a"), "Done"),
    ];
    assert_ne!(
        loaded,
        room_follow_key(&room_lines(&replied, &done, &[], "r"))
    );
    assert_eq!(room_follow_key(&[]), (None, None));
}

#[test]
fn load_earlier_does_not_move_what_the_transcript_follows() {
    let runs = [run("run1", "a", "running", 5, "r")];
    let newest = vec![msg(3, RoomAuthor::Owner, "c"), msg(4, bruh("a"), "d")];
    let before = room_follow_key(&room_lines(&newest, &runs, &[], "r"));
    let mut shown = newest;
    merge_messages(
        &mut shown,
        vec![msg(1, RoomAuthor::Owner, "a"), msg(2, bruh("a"), "b")],
    );
    assert_eq!(
        before,
        room_follow_key(&room_lines(&shown, &runs, &[], "r")),
        "older messages load above, so the newest line is the same"
    );
    // Without a working line too.
    let before = room_follow_key(&room_lines(&shown[2..], &[], &[], "r"));
    assert_eq!(before, room_follow_key(&room_lines(&shown, &[], &[], "r")));
}

#[test]
fn a_newer_page_merges_in_seq_order_without_repeats() {
    let mut shown = vec![
        msg(3, RoomAuthor::Owner, "c"),
        msg(4, RoomAuthor::Owner, "d"),
    ];
    let mut edited = msg(4, RoomAuthor::Owner, "d");
    edited.failed = true;
    merge_messages(
        &mut shown,
        vec![
            msg(1, RoomAuthor::Owner, "a"),
            msg(2, RoomAuthor::Owner, "b"),
            edited,
        ],
    );
    let seqs: Vec<u64> = shown.iter().map(|m| m.seq).collect();
    assert_eq!(seqs, [1, 2, 3, 4]);
    assert!(shown[3].failed);
}

fn rs(id: &str, name: &str, members: &[&str], working: &[&str]) -> RoomState {
    RoomState {
        room: Room {
            id: id.into(),
            name: name.into(),
            members: members.iter().map(|m| (*m).to_string()).collect(),
            lead: None,
        },
        last_seq: 0,
        working: working.iter().map(|m| (*m).to_string()).collect(),
    }
}

#[test]
fn the_rail_orders_rooms_by_name_and_says_who_is_working() {
    let mut rooms = [rs("1", "beta", &[], &[]), rs("2", "Alpha", &[], &[])];
    room_order(&mut rooms);
    assert_eq!(rooms[0].room.name, "Alpha");
    let bruhs = [state("a", "Ada"), state("b", "Bo"), state("c", "Cy")];
    let room = rs("3", "Launch", &["a", "b", "c"], &[]);
    assert_eq!(members_line(&room.room, &bruhs), "Ada, Bo and Cy");
    assert_eq!(
        members_line(&rs("4", "Empty", &[], &[]).room, &bruhs),
        "No members"
    );
    assert_eq!(room_status_line(&room, &bruhs), "Ada, Bo and Cy");
    let one = rs("3", "Launch", &["a", "b", "c"], &["b"]);
    assert_eq!(room_status_line(&one, &bruhs), "Bo is working");
    let two = rs("3", "Launch", &["a", "b", "c"], &["a", "b"]);
    assert_eq!(room_status_line(&two, &bruhs), "Ada and Bo are working");
}

#[test]
fn at_lists_room_members_prefix_first_then_contains() {
    assert_eq!(mention_query("hi @bo", 6), Some((3, "bo".into())));
    assert_eq!(mention_query("@", 1), Some((0, String::new())));
    assert_eq!(mention_query("mail@bo", 7), None);
    assert_eq!(mention_query("@bo now", 7), None);
    let bruhs = [
        state("a", "Abo"),
        state("b", "Bobby"),
        state("c", "Cy"),
        state("d", "Bob"),
    ];
    let room = Room {
        id: "r".into(),
        name: "R".into(),
        members: vec!["c".into(), "b".into(), "a".into()],
        lead: None,
    };
    let names = |query: &str| -> Vec<&str> {
        member_hits(&room, &bruhs, query)
            .into_iter()
            .map(|b| b.name.as_str())
            .collect()
    };
    assert_eq!(names("bo"), ["Bobby", "Abo"]);
    assert_eq!(names(""), ["Cy", "Bobby", "Abo"]);
}

#[test]
fn new_room_is_off_until_the_service_takes_rooms_and_there_is_a_bruh() {
    use crate::crew::{ServiceNotice, CREW_PROTOCOL};
    assert_eq!(
        new_room_block(Some(1), 2),
        Some(ServiceNotice::ServingOld.message())
    );
    assert_eq!(
        new_room_block(Some(CREW_PROTOCOL), 0),
        Some("Add a bruh first.")
    );
    assert_eq!(new_room_block(Some(CREW_PROTOCOL), 1), None);
    // Unknown: off, titled plainly.
    assert_eq!(new_room_block(None, 1), Some("New room"));
}

#[test]
fn the_room_form_creates_updates_or_does_nothing() {
    let mut form = RoomForm {
        name: "Launch".into(),
        members: vec!["a".into(), "b".into()],
        lead: Some("a".into()),
    };
    form.toggle_member("a");
    assert_eq!(form.lead, None);
    assert_eq!(form.members, ["b"]);
    form.toggle_member("a");
    assert_eq!(form.members, ["b", "a"]);
    let created = room_command(None, "r", &form, &["a", "b"]).unwrap();
    assert!(matches!(created, Some(ReactiveCommand::CreateRoom { .. })));
    let room = Room {
        id: "r".into(),
        name: "Launch".into(),
        members: vec!["b".into()],
        lead: None,
    };
    assert_eq!(
        room_command(Some(&room), "r", &RoomForm::from_room(&room), &["b"]),
        Ok(None)
    );
    let renamed = RoomForm {
        name: "Ship".into(),
        ..RoomForm::from_room(&room)
    };
    assert!(matches!(
        room_command(Some(&room), "r", &renamed, &["b"]),
        Ok(Some(ReactiveCommand::UpdateRoom { .. }))
    ));
    assert_eq!(
        room_command(
            None,
            "r",
            &RoomForm {
                name: String::new(),
                ..form
            },
            &["b"]
        ),
        Err("Name the room.")
    );
}

#[test]
fn the_lead_list_follows_the_checked_members() {
    let crew = [state("a", "Ada"), state("b", "Bo"), state("c", "Cy")];
    // Checked out of crew order on purpose: the list keeps crew order.
    let form = RoomForm {
        name: "Launch".into(),
        members: vec!["c".into(), "a".into()],
        lead: None,
    };
    assert_eq!(
        lead_choices(&form, &crew),
        [
            (String::new(), NO_LEAD.to_string()),
            ("a".into(), "Ada".into()),
            ("c".into(), "Cy".into()),
        ]
    );
    assert_eq!(lead_choices(&RoomForm::default(), &crew).len(), 1);
}

#[test]
fn a_room_opens_without_members_who_left_the_crew() {
    let crew = [state("a", "Ada"), state("b", "Bo")];
    assert_eq!(room_form_for(None, &crew), RoomForm::default());
    let room = Room {
        id: "r".into(),
        name: "Launch".into(),
        members: vec!["gone".into(), "b".into()],
        lead: Some("gone".into()),
    };
    let form = room_form_for(Some(&room), &crew);
    assert_eq!(form.members, ["b"]);
    assert_eq!(form.lead, None);
    // What is left saves, where the room as stored would not.
    let eligible = ["a", "b"];
    assert!(room_command(Some(&room), "r", &form, &eligible).is_ok());
    assert!(room_command(Some(&room), "r", &RoomForm::from_room(&room), &eligible).is_err());
    let kept = Room {
        lead: Some("b".into()),
        ..room
    };
    assert_eq!(room_form_for(Some(&kept), &crew).lead.as_deref(), Some("b"));
}

#[test]
fn a_post_is_the_draft_with_its_chips_expanded() {
    use crate::logic::context_chip::{insert_chip, ChipKind};
    let (text, _, chips) = insert_chip(
        "ask  now",
        &[],
        4,
        "c1",
        ChipKind::Bruh {
            agent_id: "a".into(),
            name: "Ada".into(),
        },
    );
    assert_eq!(text, "ask @Ada now");
    assert_eq!(
        room_post("r", &text, &chips),
        Some(ReactiveCommand::PostRoom {
            room_id: "r".into(),
            text: "ask @Ada now".into(),
        })
    );
    assert_eq!(room_post("r", "  \n", &[]), None);
}

#[test]
fn the_composer_is_off_on_an_older_service_and_in_an_empty_room() {
    use crate::crew::{ServiceNotice, CREW_PROTOCOL};
    assert!(rooms_ready(CREW_PROTOCOL));
    let old = Some(ServiceNotice::ServingOld.message());
    assert_eq!(room_composer_block(false, old, 2), old);
    // Unknown version: off, with nothing to say yet.
    assert_eq!(room_composer_block(false, None, 2), Some(""));
    assert_eq!(room_composer_block(true, None, 0), Some(NO_MEMBERS));
    assert_eq!(room_composer_block(true, None, 1), None);
}

#[test]
fn the_no_lead_hint_shows_only_in_a_room_with_members_and_no_lead() {
    let room = |members: &[&str], lead: Option<&str>| Room {
        id: "r".into(),
        name: "R".into(),
        members: members.iter().map(|id| (*id).to_string()).collect(),
        lead: lead.map(str::to_string),
    };
    assert_eq!(room_composer_hint(&room(&["a"], None)), Some(NO_LEAD_HINT));
    assert_eq!(room_composer_hint(&room(&["a"], Some("a"))), None);
    assert_eq!(room_composer_hint(&room(&[], None)), None);
}

#[test]
fn the_header_shows_members_still_in_the_crew_in_room_order() {
    let room = Room {
        id: "r".into(),
        name: "R".into(),
        members: vec!["b".into(), "gone".into(), "a".into()],
        lead: None,
    };
    let names: Vec<String> = member_states(&room, &[state("a", "Ada"), state("b", "Bo")])
        .into_iter()
        .map(|bruh| bruh.name)
        .collect();
    assert_eq!(names, ["Bo", "Ada"]);
}

#[test]
fn only_a_bruhs_reply_draws_as_markdown() {
    let messages = [
        msg(1, RoomAuthor::Owner, "**mine**"),
        msg(2, bruh("a"), "**Food** and drinks"),
        msg(3, RoomAuthor::System, "Bo is paused"),
    ];
    let mut failed = msg(4, bruh("a"), "**failed**");
    failed.failed = true;
    let mut all = messages.to_vec();
    all.push(failed);
    let lines = room_lines(&all, &[run("w", "a", "running", 1, "r")], &[], "r");
    let drawn: Vec<Option<&str>> = lines.iter().map(room_markdown).collect();
    assert_eq!(
        drawn,
        [None, Some("**Food** and drinks"), None, None, None],
        "owner, system, failed and working lines stay plain"
    );
}

#[test]
fn rail_rows_and_the_rooms_off_reason_are_one_rule() {
    let bruhs = [state("a", "Ada"), state("b", "Bo")];
    let rooms = [
        rs("2", "beta", &["a"], &["a"]),
        rs("1", "Alpha", &["a", "b"], &[]),
    ];
    assert_eq!(
        room_rail_rows(&rooms, &bruhs),
        [
            RoomRailRow {
                id: "1".into(),
                name: "Alpha".into(),
                line: "Ada and Bo".into(),
            },
            RoomRailRow {
                id: "2".into(),
                name: "beta".into(),
                line: "Ada is working".into(),
            },
        ]
    );
    use crate::crew::{ServiceNotice, CREW_PROTOCOL};
    assert_eq!(rooms_reason(None), None, "unknown: nothing to say yet");
    assert_eq!(rooms_reason(Some(CREW_PROTOCOL)), None);
    assert_eq!(
        rooms_reason(Some(1)),
        Some(ServiceNotice::ServingOld.message())
    );
}

#[test]
fn an_error_that_shows_while_a_post_is_on_its_way_never_brings_it_back() {
    let mut posted = Some(PendingPost::new("@Ada go".into(), Vec::new()));
    assert_eq!(settle_post(&mut posted, "", None, true), None);
    // Stop all, say, fails while the post waits.
    assert_eq!(
        settle_post(&mut posted, "", Some("Stop failed."), true),
        None
    );
    assert!(posted.is_some(), "the post is still on its way");
    // The post went through; the other error still shows.
    assert_eq!(
        settle_post(&mut posted, "", Some("Stop failed."), false),
        None
    );
    assert_eq!(posted, None, "Send again would post it twice");
}

#[test]
fn a_refused_post_comes_back_even_after_another_error_showed() {
    let mut posted = Some(PendingPost::new("@Ada go".into(), Vec::new()));
    assert_eq!(
        settle_post(&mut posted, "", Some("Stop failed."), true),
        None
    );
    assert_eq!(
        settle_post(&mut posted, "", Some("Room is gone."), false),
        Some(("@Ada go".into(), Vec::new()))
    );
    assert_eq!(posted, None);
}

#[test]
fn a_post_the_service_took_or_refused_settles_once() {
    let mut taken = Some(PendingPost::new("@Ada go".into(), Vec::new()));
    assert_eq!(settle_post(&mut taken, "", None, false), None);
    assert_eq!(taken, None);
    let mut refused = Some(PendingPost::new("@Ada go".into(), Vec::new()));
    assert_eq!(
        settle_post(&mut refused, "", Some("Room is gone."), false),
        Some(("@Ada go".into(), Vec::new()))
    );
    assert_eq!(
        settle_post(&mut refused, "", Some("Room is gone."), false),
        None
    );
    // Typed again meanwhile: the new words stay.
    let mut typed = Some(PendingPost::new("@Ada go".into(), Vec::new()));
    assert_eq!(
        settle_post(&mut typed, "next", Some("Room is gone."), false),
        None
    );
    assert_eq!(typed, None);
}

#[test]
fn a_post_the_service_refused_comes_back_into_an_empty_draft() {
    let posted = ("@Ada go".to_string(), Vec::<ContextChip>::new());
    assert_eq!(
        refused_draft("", Some(posted.clone())),
        Some(posted.clone())
    );
    assert_eq!(refused_draft("  \n", Some(posted.clone())), Some(posted));
    // Typed again meanwhile: the new words stay.
    assert_eq!(
        refused_draft("next", Some(("@Ada go".into(), Vec::new()))),
        None
    );
    assert_eq!(refused_draft("", None), None);
}

#[test]
fn only_lines_that_arrive_below_the_newest_are_read_out() {
    let bruhs = [state("a", "Ada")];
    let shown = vec![msg(3, RoomAuthor::Owner, "c"), msg(4, bruh("a"), "d")];
    let lines = room_lines(&shown, &[], &[], "r");
    // Opening reads nothing out: there was no newest line before.
    assert_eq!(room_announcement(&lines, None, &bruhs), None);
    // Load earlier puts lines above the newest: nothing new.
    let mut all = shown;
    merge_messages(&mut all, vec![msg(1, RoomAuthor::Owner, "a")]);
    let earlier = room_lines(&all, &[], &[], "r");
    assert_eq!(room_announcement(&earlier, Some("m4"), &bruhs), None);
    // New lines below the newest are read out, but not the owner's own.
    merge_messages(
        &mut all,
        vec![
            msg(5, RoomAuthor::Owner, "mine"),
            msg(6, bruh("a"), "On it"),
            msg(
                7,
                RoomAuthor::System,
                "Bo is paused, so it did not get this message.",
            ),
        ],
    );
    let later = room_lines(&all, &[run("w", "a", "running", 9, "r")], &[], "r");
    assert_eq!(
        room_announcement(&later, Some("m4"), &bruhs).as_deref(),
        Some("Ada: On it\nBo is paused, so it did not get this message.")
    );
    assert_eq!(room_announcement(&later, Some("m7"), &bruhs), None);
    assert_eq!(room_announcement(&later, Some("gone"), &bruhs), None);
}

#[test]
fn a_question_whose_card_is_gone_reads_as_answered_not_decided() {
    let mut asked = msg(1, bruh("a"), "Which folder?");
    asked.outbox_id = Some("gone".into());
    asked.question = true;
    let mut approval = msg(2, bruh("a"), "Run ls");
    approval.outbox_id = Some("gone too".into());
    let lines = room_lines(&[asked, approval], &[], &[], "r");
    let words: Vec<(&str, &str)> = lines
        .iter()
        .filter_map(|line| match line {
            RoomLine::Asked { question, .. } => Some(asked_words(*question)),
            _ => None,
        })
        .collect();
    assert_eq!(
        words,
        [
            (QUESTION_ASKED, QUESTION_ANSWERED),
            (APPROVAL_WANTS, APPROVAL_DECIDED)
        ]
    );
    // An older service's message has no kind: it reads as before.
    let old: RoomMessage = serde_json::from_value(serde_json::json!({
        "id": "m", "room_id": "r", "seq": 1, "author": {"type": "owner"},
        "text": "t", "created_at": 1,
    }))
    .unwrap();
    assert!(!old.question);
    assert!(!serde_json::to_string(&old).unwrap().contains("question"));
}
