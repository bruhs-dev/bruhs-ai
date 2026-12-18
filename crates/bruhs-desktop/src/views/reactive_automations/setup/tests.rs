use super::{
    review_fields, AccessLevel, AutomationSetup, Editor, ReactiveAutomations, ReactiveSnapshot,
};
use crate::theme;
use gpui::AppContext as _;
#[gpui::test]
fn scheduled_host_change_keeps_an_incomplete_draft_and_discards_stale_requests(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
    });
    let (origin, window) = cx.add_window_view(|_, cx| ReactiveAutomations::new(cx));
    let destination = window.update(|_, cx| cx.new(ReactiveAutomations::new));
    let first = bruhs_models::Uuid::new_v4();
    let second = bruhs_models::Uuid::new_v4();
    origin.update_in(window, |panel, w, cx| {
        panel.snapshot = Some(ReactiveSnapshot::default());
        panel.edit_scheduled_task(None, w, cx);
        let Some(Editor::Automation(e)) = &mut panel.editor else {
            panic!("new draft")
        };
        e.select_trigger("schedule", w, cx);
        e.source
            .interval
            .update(cx, |field, cx| field.set_value("unfinished", w, cx));
        e.set_task_model("first-host-model", w, cx);
        e.set_project_path("/first-host", w, cx);
        e.task_enabled = false;
        panel.select_task_host(Some(first), cx);
        panel.select_task_host(Some(second), cx);
        assert!(!panel.awaits_task_host(first));
        assert!(panel.awaits_task_host(second));
        panel.review_automation(cx);
        assert!(panel.sent_for_test().is_empty());
        assert!(panel.error.is_none());
    });
    destination.update_in(window, |panel, w, cx| {
        panel.receive_task_draft(&origin, "/second-host", "second-host-model", w, cx);
        let Some(Editor::Automation(e)) = &panel.editor else {
            panic!("transferred draft")
        };
        assert!(e.is_new);
        assert_eq!(e.project_path(cx), "/second-host");
        assert_eq!(e.task_model(cx), "second-host-model");
        assert_eq!(super::value(&e.source.interval, cx), "unfinished");
        assert!(!e.task_enabled);
        assert!(e.host_request.is_none());
    });
    origin.read_with(window, |p, _| assert!(!p.scheduled_editor_open()));
}

#[gpui::test]
fn scheduled_editor_preserves_calendar_interval_and_once_values(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
    });
    let holder = std::rc::Rc::new(std::cell::RefCell::new(None));
    let capture = holder.clone();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let panel = cx.new(ReactiveAutomations::new);
        *capture.borrow_mut() = Some(panel.clone());
        bruhs_ui::Root::new(panel, window, cx)
    });
    let panel = holder.borrow().clone().unwrap();
    panel.update_in(cx, |panel, window, cx| {
            panel.snapshot = Some(ReactiveSnapshot::default());
            panel.loaded = true;
            panel.edit_scheduled_task(None, window, cx);
            let Some(Editor::Automation(editor)) = &mut panel.editor else {
                panic!("new task")
            };
            for (field, text) in [
                (&editor.task_name, "Interval"),
                (&editor.agent.path, "/tmp"),
            ] {
                field.update(cx, |input, cx| input.set_value(text, window, cx));
            }
            editor.agent.instructions.update(cx, |input, cx| {
                input.set_value("Summarize changes", window, cx)
            });
            assert!(matches!(editor.build(None, None, cx).unwrap().source.kind, super::SourceKind::Calendar {times, weekdays, ..}
                if times == ["09:00"] && weekdays == [1,2,3,4,5]));
            editor.select_trigger("once", window, cx);
            assert!(matches!(editor.build(None, None, cx).unwrap().source.kind, super::SourceKind::Once {due_at}
                if due_at.as_millis() >= bruhs_models::EpochMs::now().as_millis()));
            editor.source.value.set_value("2030-05-06 11:32", window, cx);
            editor.select_trigger("schedule", window, cx);
            assert!(editor.schedule_uses_minutes());
            assert_eq!(super::value(&editor.source.interval, cx), "15");
            let mut saved = editor.build(None, None, cx).unwrap();
            assert_eq!(
                saved.source.kind,
                super::SourceKind::Schedule { every_ms: 900_000 }
            );
            editor.source.interval.update(cx, |field,cx| field.set_value("0.5",window,cx));
            assert!(editor.build(None, None, cx).unwrap_err().contains("at least one minute"));
            editor.source.interval.update(cx, |field,cx| field.set_value("1.25",window,cx));
            assert_eq!(editor.build(None, None, cx).unwrap().source.kind, super::SourceKind::Schedule { every_ms: 75_000 });
            editor.select_trigger("once", window, cx);
            assert_eq!(super::value(&editor.source.value, cx), "2030-05-06 11:32");
            editor.select_trigger("schedule", window, cx);
            assert_eq!(super::value(&editor.source.interval, cx), "1.25");
            for (millis, units, value) in [(3_600_000, true, "60"), (90_000, true, "1.5"), (5_500, false, "5.500")] {
                saved.source.kind = super::SourceKind::Schedule { every_ms: millis };
                panel.edit_scheduled_task(Some(saved.clone()), window, cx);
                let Some(Editor::Automation(editor)) = &panel.editor else {
                    panic!("existing task")
                };
                assert_eq!(editor.schedule_uses_minutes(), units);
                assert_eq!(super::value(&editor.source.interval, cx), value);
                assert_eq!(editor.build(None, None, cx).unwrap().source.kind, saved.source.kind);
            }
            // Empty weekdays in older sources mean every day; keep the original wire form.
            saved.source.kind = super::SourceKind::Calendar {
                times: vec!["08:15".into(), "16:45".into()], weekdays: vec![], time_zone: "Europe/Paris".into(),
            };
            panel.edit_scheduled_task(Some(saved.clone()), window, cx);
            let Some(Editor::Automation(editor)) = &mut panel.editor else { panic!("calendar") };
            editor.select_trigger("schedule", window, cx);
            editor.select_trigger("calendar", window, cx);
            assert_eq!(editor.build(None, None, cx).unwrap().source.kind, saved.source.kind);
            let original = bruhs_models::EpochMs::new(1_800_000_001_234).unwrap();
            saved.source.kind = super::SourceKind::Once {due_at: original};
            panel.edit_scheduled_task(Some(saved.clone()), window, cx);
            let Some(Editor::Automation(editor)) = &mut panel.editor else { panic!("once") };
            editor.select_trigger("calendar", window, cx);
            editor.select_trigger("once", window, cx);
            assert_eq!(editor.build(None, None, cx).unwrap().source.kind, saved.source.kind);
            saved.source.kind = super::SourceKind::Webhook;
            panel.edit_scheduled_task(Some(saved), window, cx);
            let Some(Editor::Automation(editor)) = &mut panel.editor else { panic!("legacy webhook") };
            assert!(editor.build(None, None, cx).unwrap().subscription.webhook_prompt.is_none());
            editor.start_webhook_prompt(window, cx);
            assert_eq!(super::value(editor.task_prompt(), cx), "Summarize changes");
            editor.task_prompt().update(cx, |input, cx| input.set_value("Review {{body.title}}", window, cx));
            let converted = editor.build(None, None, cx).unwrap();
            panel.edit_scheduled_task(Some(converted), window, cx);
            let Some(Editor::Automation(editor)) = &panel.editor else { panic!("saved template") };
            assert_eq!(super::value(editor.task_prompt(), cx), "Review {{body.title}}");
            assert_eq!(editor.build(None, None, cx).unwrap().agent.instructions, "Summarize changes");
        });
}

#[test]
fn a_template_that_selects_a_masked_field_says_it_will_read_redacted() {
    assert_eq!(
        super::masked_field_notice("Use {{body.usage.input_tokens}}"),
        None
    );
    assert_eq!(
            super::masked_field_notice("Use {{body.access_token}}").as_deref(),
            Some("Bruhs replaces {{body.access_token}} with [redacted] in the prompt because its name marks a credential, such as a token, secret or password. The agent never sees that value.")
        );
    let many = super::masked_field_notice("{{headers.Authorization}} {{query.api_key}}").unwrap();
    assert!(
        many.starts_with(
            "Bruhs replaces {{headers.Authorization}}, {{query.api_key}} with [redacted]"
        ),
        "{many}"
    );
    assert!(!many.contains(['•', '·']));
}

#[gpui::test]
fn scheduled_webhook_form_keeps_selected_filter_and_thread_mode(cx: &mut gpui::TestAppContext) {
    use super::{TaskConversation, WebhookFilter, WebhookTest};
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
    });
    let holder = std::rc::Rc::new(std::cell::RefCell::new(None));
    let capture = holder.clone();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let panel = cx.new(ReactiveAutomations::new);
        *capture.borrow_mut() = Some(panel.clone());
        bruhs_ui::Root::new(panel, window, cx)
    });
    cx.simulate_resize(gpui::size(gpui::px(900.0), gpui::px(2600.0)));
    let panel = holder.borrow().clone().unwrap();
    panel.update_in(cx, |panel, window, cx| {
        panel.snapshot = Some(ReactiveSnapshot::default());
        panel.loaded = true;
        panel.open_automation(None, window, cx);
        let Some(Editor::Automation(editor)) = &mut panel.editor else {
            panic!("expected the task editor");
        };
        editor.scheduled_form = true;
        editor.select_trigger("webhook", window, cx);
        assert_eq!(
            super::value(editor.task_prompt(), cx),
            super::DEFAULT_WEBHOOK_PROMPT
        );
        editor.task_prompt().update(cx, |input, cx| {
            input.set_value("Summarize {{body.issue}}.", window, cx)
        });
        editor
            .task_name
            .update(cx, |input, cx| input.set_value("Review", window, cx));
        editor.agent.instructions.update(cx, |input, cx| {
            input.set_value("Summarize the event.", window, cx)
        });
        editor
            .agent
            .path
            .update(cx, |input, cx| input.set_value("/tmp", window, cx));
        for (input, text) in [
            (&editor.dedupe.replay, "{{headers.delivery-id}}"),
            (&editor.dedupe.collapse, "{{body.id}}"),
            (&editor.dedupe.seconds, "3601"),
        ] {
            input.update(cx, |input, cx| input.set_value(text, window, cx));
        }
        assert!(editor
            .build(None, None, cx)
            .unwrap_err()
            .contains("1 to 3600"));
        editor
            .dedupe
            .seconds
            .update(cx, |input, cx| input.set_value("2.5", window, cx));
        let message = editor.build(None, None, cx).unwrap_err();
        assert_eq!(message, bruhs_models::reactive::COLLAPSE_WAIT_ERROR);
        editor
            .dedupe
            .seconds
            .update(cx, |input, cx| input.set_value("30", window, cx));
        let original = WebhookFilter {
            path: "headers.source".into(),
            test: WebhookTest::Equals("original".into()),
        };
        editor.filters.push(super::webhook_filters::FilterRow::new(
            Some(&original),
            window,
            cx,
        ));
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("webhook-prompt-masked-fields").is_none());
    let set_prompt = |text: &'static str, cx: &mut gpui::VisualTestContext| {
        panel.update_in(cx, |panel, window, cx| {
            let Some(Editor::Automation(editor)) = &mut panel.editor else {
                panic!("expected the task editor")
            };
            editor
                .task_prompt()
                .update(cx, |input, cx| input.set_value(text, window, cx));
        });
        cx.run_until_parked();
    };
    set_prompt("Summarize {{body.issue}} with {{body.access_token}}.", cx);
    assert!(cx.debug_bounds("webhook-prompt-masked-fields").is_some());
    set_prompt("Summarize {{body.issue}}.", cx);
    assert!(cx.debug_bounds("webhook-prompt-masked-fields").is_none());
    for selector in [
        "task-webhook-signature",
        "task-signature-encoding",
        "task-signature-encoding-option-base64",
    ] {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing {selector}"));
        cx.simulate_click(bounds.center(), gpui::Modifiers::default());
        cx.run_until_parked();
    }
    panel.update_in(cx, |panel, window, cx| {
        let Some(Editor::Automation(editor)) = &mut panel.editor else {
            panic!("expected the task editor")
        };
        assert!(editor
            .build(None, None, cx)
            .unwrap_err()
            .contains("shared signing secret"));
        editor.security.secret.update(cx, |input, cx| {
            input.set_value("fixture-secret", window, cx)
        });
        editor
            .security
            .age
            .update(cx, |input, cx| input.set_value("1441", window, cx));
        assert!(editor.build(None, None, cx).unwrap_err().contains("1440"));
        editor
            .security
            .age
            .update(cx, |input, cx| input.set_value("15", window, cx));
    });
    for selector in [
        "webhook-test-1",
        "webhook-test-1-option-exists",
        "schedule-conversation",
        "schedule-conversation-option-continue",
    ] {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing {selector}"));
        cx.simulate_click(bounds.center(), gpui::Modifiers::default());
        cx.run_until_parked();
    }
    for selector in [
        "task-checkout",
        "task-checkout-option-existing",
        "reactive-Create task",
    ] {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing {selector}"));
        cx.simulate_click(bounds.center(), gpui::Modifiers::default());
        cx.run_until_parked();
    }
    assert!(cx.debug_bounds("task-save-error").is_some());
    for selector in ["task-checkout", "task-checkout-option-project"] {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing {selector}"));
        cx.simulate_click(bounds.center(), gpui::Modifiers::default());
        cx.run_until_parked();
    }
    assert!(cx.debug_bounds("reactive-Create task").is_some());
    panel.read_with(cx, |panel, cx| {
        let Some(Editor::Automation(editor)) = &panel.editor else {
            panic!("expected the task review");
        };
        let reviewed = editor.build(None, None, cx).expect("valid task");
        assert_eq!(
            reviewed.subscription.webhook_prompt.as_deref(),
            Some("Summarize {{body.issue}}.")
        );
        assert!(!reviewed.agent.instructions.contains("{{body.issue}}"));
        let policy = &reviewed.subscription.webhook_security;
        assert_eq!(policy.max_delivery_age_minutes, Some(15));
        let fields = review_fields(&reviewed, AccessLevel::ReadOnly);
        assert!(fields.contains(&("Maximum delivery age", "15 minutes".into())));
        assert!(fields.contains(&("Collapse key", "{{body.id}}".into())));
        assert!(fields.contains(&("Collapse wait", "30 seconds".into())));
        assert!(fields.contains(&("Task workspace", "Shared project folder".into())));
        assert_eq!(
            policy.signature.as_ref().unwrap().encoding,
            super::WebhookSignatureEncoding::Base64
        );
        assert!(!serde_json::to_string(&reviewed)
            .unwrap()
            .contains("fixture-secret"));
        assert_eq!(
            reviewed.subscription.webhook_dedupe,
            super::WebhookDedupe {
                replay_key: "{{headers.delivery-id}}".into(),
                collapse_key: "{{body.id}}".into(),
                collapse_wait_seconds: Some(30),
            }
        );
        assert_eq!(
            reviewed.subscription.task_conversation,
            TaskConversation::Continue
        );
        assert_eq!(
            reviewed.subscription.webhook_filters,
            vec![WebhookFilter {
                path: "headers.source".into(),
                test: WebhookTest::Exists,
            }]
        );
    });
}

#[gpui::test]
fn review_builds_a_complete_unsaved_automation_without_sending_partial_commands(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
    });
    let holder = std::rc::Rc::new(std::cell::RefCell::new(None));
    let capture = holder.clone();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let panel = cx.new(ReactiveAutomations::new);
        *capture.borrow_mut() = Some(panel.clone());
        bruhs_ui::Root::new(panel, window, cx)
    });
    let panel = holder.borrow().clone().unwrap();
    panel.update_in(cx, |panel, window, cx| {
        panel.snapshot = Some(ReactiveSnapshot::default());
        panel.loaded = true;
        panel.open_automation(None, window, cx);
        let Some(Editor::Automation(editor)) = &mut panel.editor else {
            panic!("automation editor");
        };
        editor.agent.name.update(cx, |input, cx| {
            input.set_value("Scan assistant", window, cx)
        });
        editor.agent.instructions.update(cx, |input, cx| {
            input.set_value(
                "Extract payment details and prepare a reviewable draft.",
                window,
                cx,
            )
        });
        editor
            .agent
            .path
            .update(cx, |input, cx| input.set_value("/tmp", window, cx));
        editor.source.value.set_value("/tmp/scans", window, cx);
        panel.review_automation(cx);
        let Some(Editor::Automation(editor)) = &panel.editor else {
            panic!("automation editor");
        };
        let setup: &AutomationSetup = editor.review.as_ref().unwrap();
        assert!(setup.enabled());
        assert!(setup.subscription.auto_run);
        assert_eq!(setup.agent.id, setup.subscription.agent_id);
        assert_eq!(setup.source.id, setup.subscription.source_id);
        assert!(review_fields(setup, AccessLevel::ReadOnly)
            .iter()
            .any(|(label, value)| *label == "Access" && value.starts_with("Read only.")));
        let full = review_fields(setup, AccessLevel::Full);
        assert!(full
            .iter()
            .any(|(label, value)| *label == "Access" && value.starts_with("Full access.")));
        assert!(!full.iter().any(|(_, value)| value.contains("ead-only")));
        assert!(panel.snapshot.as_ref().unwrap().agents.is_empty());
        assert!(!panel.busy);
        let mut legacy = setup.clone();
        legacy.subscription.auto_run = false;
        legacy.subscription.enabled = false;
        panel.open_automation(Some(legacy), window, cx);
        panel.review_automation(cx);
        let Some(Editor::Automation(editor)) = &panel.editor else {
            panic!("automation editor");
        };
        assert!(!editor.review.as_ref().unwrap().subscription.auto_run);
        assert!(panel.snapshot.as_ref().unwrap().subscriptions.is_empty());
        assert!(!panel.busy);
    });
}
#[test]
fn app_and_newer_sources_describe_themselves() {
    use super::{source_details, source_summary, SourceKind, FROM_NEWER_SOURCE};
    let app = SourceKind::AppPoll {
        app: "github".into(),
        account: "v1-g".into(),
        query: bruhs_models::apps::AppQuery::GithubPulls { repo: "o/r".into() },
        poll_ms: 60_000,
    };
    assert_eq!(
        source_summary(&app, None),
        "GitHub: new pull requests in o/r"
    );
    assert_eq!(
        source_details(&app, None),
        "GitHub: new pull requests in o/r\nCheck interval: 60 seconds"
    );
    let mail = SourceKind::AppPoll {
        app: "mail".into(),
        account: "m1".into(),
        query: bruhs_models::apps::AppQuery::NewMail,
        poll_ms: 300_000,
    };
    assert_eq!(source_summary(&mail, None), "Email: new mail in your mail");
    assert_eq!(
        source_summary(&mail, Some("me@x.test")),
        "Email: new mail in me@x.test"
    );
    assert_eq!(source_summary(&SourceKind::Other, None), FROM_NEWER_SOURCE);
    assert_eq!(source_details(&SourceKind::Other, None), FROM_NEWER_SOURCE);
}
