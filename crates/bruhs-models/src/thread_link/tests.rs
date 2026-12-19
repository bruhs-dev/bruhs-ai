#[test]
fn next_hop_counts_one_more_and_refuses_past_the_limit() {
    assert_eq!(next_hop(0, MAX_HOPS), Some(1));
    assert_eq!(next_hop(MAX_HOPS, MAX_HOPS), None);
    assert_eq!(next_hop(u32::MAX, MAX_HOPS), None);
}

use super::*;

const A: &str = "11111111-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const B: &str = "22222222-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const B2: &str = "22222222-cccc-4ccc-8ccc-cccccccccccc";

fn outgoing<'a>(ids: &'a [&'a str], to: Option<&'a str>, message: &'a str) -> Outgoing<'a> {
    Outgoing {
        caller_id: A,
        caller_title: "Sender",
        caller_prompt: "",
        ids,
        thread_id: to,
        title: None,
        message,
        wait: false,
        max_hops: MAX_HOPS,
    }
}

#[test]
fn operations_round_trip_and_reject_unknown_fields() {
    let message: ThreadOperation =
        serde_json::from_str(r#"{"op":"message","message":"hi"}"#).unwrap();
    assert_eq!(
        message,
        ThreadOperation::Message {
            thread_id: None,
            title: None,
            message: "hi".into(),
            wait: false,
            role: None,
        }
    );
    assert!(message.writes() && !message.waits() && !ThreadOperation::List.writes());
    // An unset wait stays off the wire, so older readers still parse it.
    assert_eq!(
        serde_json::to_string(&message).unwrap(),
        r#"{"op":"message","message":"hi"}"#
    );
    let waiting: ThreadOperation =
        serde_json::from_str(r#"{"op":"message","message":"hi","wait":true}"#).unwrap();
    assert!(waiting.waits());
    assert!(
        serde_json::from_str::<ThreadOperation>(r#"{"op":"read","thread_id":"a","x":1}"#).is_err()
    );
    assert!(serde_json::from_str::<ThreadOperation>(r#"{"op":"delete"}"#).is_err());
}

#[test]
fn validation_bounds_every_field() {
    let message = |thread_id: Option<&str>, title: Option<String>, message: String| {
        ThreadOperation::Message {
            thread_id: thread_id.map(str::to_string),
            title,
            message,
            wait: false,
            role: None,
        }
        .validate()
    };
    assert!(message(None, None, "hi".into()).is_ok());
    assert!(message(None, None, "  ".into()).is_err());
    assert!(message(Some(" "), None, "hi".into()).is_err());
    assert!(message(None, Some("t".repeat(MAX_TITLE_CHARS + 1)), "hi".into()).is_err());
    assert!(message(None, None, "m".repeat(MAX_MESSAGE_CHARS + 1)).is_err());
    assert!(ThreadOperation::Read {
        thread_id: "x".repeat(MAX_REFERENCE_BYTES + 1),
        limit: None
    }
    .validate()
    .is_err());
}

#[test]
fn stored_preferences_fall_back_to_the_defaults() {
    for access in [ThreadAccess::Message, ThreadAccess::Read, ThreadAccess::Off] {
        assert_eq!(ThreadAccess::parse(access.as_str()), access);
        assert_eq!(
            serde_json::to_string(&access).unwrap(),
            format!("\"{}\"", access.as_str())
        );
    }
    assert_eq!(ThreadAccess::parse(""), ThreadAccess::Message);
    assert_eq!(ThreadAccess::default(), ThreadAccess::Message);
    assert!(HOP_CHOICES.contains(&MAX_HOPS));
    for hops in HOP_CHOICES {
        assert_eq!(parse_hops(&hops.to_string()), hops);
    }
    for stored in ["", "0", "7", "999", "six"] {
        assert_eq!(parse_hops(stored), MAX_HOPS, "{stored:?}");
    }
}

#[test]
fn short_ids_grow_until_unique_and_resolve_back() {
    let ids = [A, B, B2];
    assert_eq!(short_id(A, &ids), "11111111");
    let b = short_id(B, &ids);
    assert_eq!(b, "22222222-b");
    assert_eq!(resolve_thread(b, &ids), Ok(B));
    assert_eq!(resolve_thread(A, &ids), Ok(A));
    assert!(resolve_thread("22222222", &ids)
        .unwrap_err()
        .text
        .contains("More than one"));
    assert!(!resolve_thread("111", &ids).unwrap_err().ok);
    assert!(!resolve_thread("99999999", &ids).unwrap_err().ok);
    // An id shorter than the short length is its own short id.
    assert_eq!(short_id("abc", &["abc"]), "abc");
    // Listing the id itself, even twice, does not lengthen it.
    assert_eq!(short_id(A, &[A, A, B]), "11111111");
    assert_eq!(short_id(A, &[B]), "11111111");
}

#[test]
fn list_names_each_thread_once_with_its_state() {
    let card = |id, title, running, queued| ThreadCard {
        id,
        title,
        project: None,
        running,
        queued,
        model: None,
        role: None,
    };
    let reply = list_reply(
        &[
            card(A, "Fix \"login\"\nbug", true, 0),
            ThreadCard {
                project: Some("bruhs-ai"),
                model: Some("claude-sonnet-4-6"),
                role: Some("Writer"),
                ..card(B, "Research", true, 2)
            },
        ],
        A,
        &[],
        &[],
    );
    assert!(reply.ok);
    assert!(reply.text.contains(
        "11111111 · Fix 'login' bug · no project · this thread · no model yet · no role\n"
    ));
    assert!(reply.text.contains(
        "22222222 · Research · bruhs-ai · running, 2 queued · Claude Sonnet 4.6 · Writer\n"
    ));
    assert!(!reply.text.contains("Roles a new thread can start with"));
    assert!(!reply.text.contains("Bruhs"));
}

#[test]
fn list_names_the_bruhs_a_thread_can_message() {
    let bruh = |id: &str, name: &str, status| crate::crew::BruhState {
        agent_id: id.into(),
        name: name.into(),
        look: crate::crew::BruhLook::default(),
        access: crate::crew::BruhAccess::default(),
        effort: None,
        status,
        next_wake_ms: None,
        unread: 0,
        computer: false,
        vault: Vec::new(),
        apps: Vec::new(),
        mail: Vec::new(),
    };
    let crew = [
        bruh(A, "Ada", crate::crew::BruhStatus::NeedsYou),
        bruh("b9", "Bo", crate::crew::BruhStatus::Asleep),
    ];
    let reply = list_reply(&[], A, &roles().resolved(""), &crew);
    assert!(reply.text.ends_with(
            "Executor · the sender's model\n\nBruhs (always-on agents; message one with message_bruh by name):\nAda · 11111111 · needs you\nBo · b9 · asleep\n"
        ));
}

fn roles() -> RoleBook {
    let mut book = RoleBook::default();
    let writer = book.add("Writer").unwrap();
    book.update(&writer, |role| {
        role.use_for = "drafting prose".into();
        role.model = Some("claude-sonnet-4-6".into());
    });
    book.add("Executor").unwrap();
    book
}

#[test]
fn list_names_the_roles_a_new_thread_can_start_with() {
    let reply = list_reply(&[], A, &roles().resolved(""), &[]);
    assert!(reply.text.ends_with(
            "\nRoles a new thread can start with (message_thread's role, by name):\nWriter · Claude Sonnet 4.6 · drafting prose\nExecutor · the sender's model\n"
        ));
}

#[test]
fn a_role_is_picked_by_name_and_an_unknown_one_lists_the_roles() {
    let book = roles();
    assert_eq!(pick_role(&book, "", None), Ok(None));
    let picked = pick_role(&book, "", Some("writer")).unwrap().unwrap();
    assert_eq!(picked.name, "Writer");
    let unknown = pick_role(&book, "", Some("Reviewer")).unwrap_err();
    assert!(!unknown.ok);
    assert!(unknown
        .text
        .starts_with("Not sent: there is no role named \"Reviewer\"."));
    assert!(unknown
        .text
        .contains("Writer · Claude Sonnet 4.6 · drafting prose\n"));
    let none = pick_role(&RoleBook::default(), "", Some("Writer")).unwrap_err();
    assert!(none.text.contains("has not set up any roles"));
    // A role only fits a thread that does not exist yet.
    let to_existing = ThreadOperation::Message {
        thread_id: Some(B.into()),
        title: None,
        message: "hi".into(),
        wait: false,
        role: Some("Writer".into()),
    };
    assert!(to_existing.validate().unwrap_err().contains("new thread"));
    let named = ThreadOperation::Message {
        thread_id: None,
        title: None,
        message: "hi".into(),
        wait: false,
        role: Some("Writer".into()),
    };
    assert!(named.validate().is_ok());
    assert_eq!(
        serde_json::to_string(&named).unwrap(),
        r#"{"op":"message","message":"hi","role":"Writer"}"#
    );
}

#[test]
fn list_caps_what_it_names() {
    let ids: Vec<String> = (0..LIST_LIMIT + 3)
        .map(|n| format!("{n:08}-0000-4000-8000-000000000000"))
        .collect();
    let cards: Vec<ThreadCard<'_>> = ids
        .iter()
        .map(|id| ThreadCard {
            id,
            title: "t",
            project: None,
            running: false,
            queued: 0,
            model: None,
            role: None,
        })
        .collect();
    let reply = list_reply(&cards, "none", &[], &[]);
    assert_eq!(reply.text.matches(" · idle · ").count(), LIST_LIMIT);
    assert!(reply.text.ends_with("3 older threads not shown.\n"));
}

#[test]
fn read_keeps_the_latest_messages_inside_its_budget() {
    let long = "x".repeat(READ_MESSAGE_CHARS + 50);
    let lines = [
        ThreadLine {
            from_user: true,
            text: "first",
        },
        ThreadLine {
            from_user: false,
            text: "  ",
        },
        ThreadLine {
            from_user: false,
            text: &long,
        },
        ThreadLine {
            from_user: true,
            text: "last",
        },
    ];
    let reply = read_reply("T", false, &lines, Some(2));
    assert!(reply
        .text
        .starts_with("Thread \"T\" (idle). Last 2 of 3 messages:\n"));
    assert!(!reply.text.contains("first"));
    assert!(reply.text.contains("…\n\nUser:\nlast\n"));
    assert!(reply.text.chars().count() < READ_MESSAGE_CHARS + 200);

    let many: Vec<ThreadLine<'_>> = (0..READ_MAX + 5)
        .map(|_| ThreadLine {
            from_user: false,
            text: &long,
        })
        .collect();
    let reply = read_reply("T", true, &many, Some(999));
    assert!(reply.text.contains("a turn is running"));
    assert!(reply.text.chars().count() <= READ_TOTAL_CHARS + 400);
    assert!(read_reply("T", false, &[], None)
        .text
        .contains("(no messages yet)"));
}

#[test]
fn a_delivery_header_reads_back_and_only_a_header_is_one() {
    let prompt = delivery_prompt(
        "Plan), hop 9/9 \"x\"",
        "11111111",
        3,
        10,
        false,
        "  do it  ",
    );
    assert!(prompt.ends_with("]\n\ndo it"));
    assert_eq!(
        parse_delivery(&prompt),
        Some(DeliveryView {
            from_title: "Plan), hop 9/9 'x'",
            from_id: "11111111",
            hops: 3,
            awaited: false,
            body: "do it",
        })
    );
    assert_eq!(prompt_hops(&prompt), 3);
    assert_eq!(delivery_body(&prompt), "do it");
    // A goal appended after the message is still its body.
    assert_eq!(prompt_hops(&format!("\n{prompt}\n\ngoal: ship")), 3);

    for typed in [
        "hello",
        "typed\nby hand",
        "please read [Message from thread \"x\" (id 1), hop 4/6.",
        "[Message from thread \"x\" (id 1), hop many/6.",
        "[Message from thread \"x\", hop 2/6.",
    ] {
        assert_eq!(parse_delivery(typed), None, "{typed:?}");
        assert_eq!(prompt_hops(typed), 0);
        assert_eq!(delivery_body(typed), typed);
    }
}

#[test]
fn an_awaited_delivery_tells_the_recipient_not_to_message_back() {
    let awaited = delivery_prompt("Sender", "11111111", 1, 6, true, "sum 2 and 2");
    let view = parse_delivery(&awaited).unwrap();
    assert!(view.awaited && view.hops == 1 && view.body == "sum 2 and 2");
    assert!(awaited.contains("hop 1/6, awaiting your reply."));
    assert!(awaited.contains("do not message it back"));
    assert!(!awaited.contains("Answer it with message_thread"));
    assert_eq!(
        view.caption(),
        "From thread “Sender”. Waiting for this reply"
    );

    let plain = delivery_prompt("Sender", "11111111", 1, 6, false, "fyi");
    let view = parse_delivery(&plain).unwrap();
    assert!(!view.awaited);
    assert!(plain.contains("Answer it with message_thread"));
    assert_eq!(view.caption(), "From thread “Sender”");
}

#[test]
fn a_plan_names_the_recipient_and_counts_the_next_hop() {
    let ids = [A, B];
    let plan = plan_message(&Outgoing {
        caller_prompt: "user prompt",
        ..outgoing(&ids, Some("22222222"), "hi")
    })
    .unwrap();
    assert_eq!(plan.recipient, Recipient::Existing(B.into()));
    assert_eq!(prompt_hops(&plan.prompt), 1);
    assert!(plan.prompt.contains("\"Sender\" (id 11111111), hop 1/6."));

    let new = plan_message(&outgoing(&ids, None, "Check the logs\nthen report")).unwrap();
    assert_eq!(
        new.recipient,
        Recipient::New {
            title: "Check the logs".into()
        }
    );
    let titled = plan_message(&Outgoing {
        title: Some("Logs"),
        ..outgoing(&ids, None, "x")
    })
    .unwrap();
    assert_eq!(
        titled.recipient,
        Recipient::New {
            title: "Logs".into()
        }
    );
    let awaited = plan_message(&Outgoing {
        wait: true,
        max_hops: 10,
        ..outgoing(&ids, Some(B), "hi")
    })
    .unwrap();
    assert!(awaited.prompt.contains("hop 1/10, awaiting your reply."));
}

#[test]
fn a_plan_refuses_self_unknown_recipients_and_the_users_hop_limit() {
    let ids = [A, B];
    let plan = |prompt: &str, to: &str, max_hops: u32| {
        plan_message(&Outgoing {
            caller_prompt: prompt,
            max_hops,
            ..outgoing(&ids, Some(to), "hi")
        })
    };
    assert!(plan("", A, MAX_HOPS)
        .unwrap_err()
        .text
        .contains("this thread"));
    assert!(plan("", "33333333", MAX_HOPS)
        .unwrap_err()
        .text
        .contains("No thread"));
    let last = delivery_prompt("B", "22222222", MAX_HOPS, MAX_HOPS, false, "ping");
    let refused = plan(&last, B, MAX_HOPS).unwrap_err();
    assert!(!refused.ok && refused.text.contains("limit of 6"));
    let before = delivery_prompt("B", "22222222", MAX_HOPS - 1, MAX_HOPS, false, "ping");
    assert_eq!(
        prompt_hops(&plan(&before, B, MAX_HOPS).unwrap().prompt),
        MAX_HOPS
    );
    // The limit is the user's setting now, not the one printed in an
    // older header.
    assert!(plan(&last, B, 10).is_ok());
    let second = delivery_prompt("B", "22222222", 2, MAX_HOPS, false, "ping");
    assert!(plan(&second, B, 2).unwrap_err().text.contains("limit of 2"));
}

#[test]
fn the_delivered_reply_tells_the_sender_not_to_wait() {
    let ids = [A, B];
    let queued = delivered_reply(B, "Research", &ids, None, DeliveryState::Queued);
    assert!(
        queued.ok
            && queued
                .text
                .starts_with("Sent to thread 22222222 \"Research\". It is queued")
    );
    let started = delivered_reply(
        B,
        "Research",
        &ids,
        Some(Created { role: None }),
        DeliveryState::Started,
    );
    let as_role = delivered_reply(
        B,
        "Research",
        &ids,
        Some(Created {
            role: Some("Writer"),
        }),
        DeliveryState::Started,
    );
    assert!(as_role
        .text
        .starts_with("Started a new Writer thread 22222222"));
    assert!(started.text.starts_with("Started a new thread 22222222"));
    assert!(
        started.text.contains("running now")
            && started
                .text
                .contains("end this turn now rather than waiting")
    );
    let not_awaited = delivered_reply(B, "Research", &ids, None, DeliveryState::QueuedNotAwaited);
    assert!(not_awaited.ok && not_awaited.text.contains("could not wait for it"));
}

#[test]
fn a_waited_for_answer_is_the_reply_or_the_reason_there_is_none() {
    let ids = [A, B];
    let answered = answer_reply(B, "Research", &ids, Answer::Replied("  42  "));
    assert_eq!(
        answered,
        ThreadReply::ok("Thread 22222222 \"Research\" answered:\n\n42")
    );
    let long = "x".repeat(ANSWER_CHARS + 10);
    let clipped = answer_reply(B, "Research", &ids, Answer::Replied(&long));
    assert!(clipped.ok && clipped.text.chars().count() < ANSWER_CHARS + 100);
    let silent = answer_reply(B, "Research", &ids, Answer::Replied(" "));
    assert!(silent.ok && silent.text.contains("without writing a reply"));
    for (answer, said) in [
        (Answer::Stopped, "stopped by the user"),
        (
            Answer::Failed("rate limited"),
            "could not answer: rate limited",
        ),
        (Answer::Removed, "never ran the message"),
    ] {
        let reply = answer_reply(B, "Research", &ids, answer);
        assert!(!reply.ok && reply.text.contains(said), "{}", reply.text);
    }
    let blocked = recipient_waiting_reply(B, "Research", &ids);
    assert!(!blocked.ok && blocked.text.contains("Send again without wait"));
}
