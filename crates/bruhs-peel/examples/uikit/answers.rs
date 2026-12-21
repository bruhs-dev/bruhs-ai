use super::{
    connections::{hold, select},
    control, editor, keyboard,
    preferences::{activate, button, spoken},
    write, DRAFT,
};
use crate::catalog::{history, threads};
use bruhs_models::mobile::MobileScope;
use bruhs_peel::companion::paired::{Catalog, Computer, Launch, Paired};
use objc2::MainThreadOnly;
use objc2_ui_kit::*;
use std::cell::Cell;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(super) fn mode() -> Option<&'static str> {
    [
        "question",
        "question-radio",
        "question-read",
        "approval",
        "approval-deny",
        "approval-read",
    ]
    .into_iter()
    .find(|m| std::env::args().any(|v| v.strip_prefix("--") == Some(*m)))
}

fn prompt_snapshot(mode: &str) -> bruhs_models::mobile::MobileThreadSnapshot {
    use bruhs_models::mobile::*;
    let mut page = history(threads().remove(1));
    page.thread.title = "Review the guide".into();
    page.thread.needs_answer = mode.starts_with("question");
    page.messages.truncate(1);
    let prompt = &mut page.messages[0];
    prompt.text = "Prepare the weekend guide.".into();
    prompt.full_bytes = prompt.text.len();
    if page.thread.needs_answer {
        let question = serde_json::json!({
            "request_id": "guide-options", "turn_generation": 4, "review_hash": "choices",
            "questions": [{
                "header": "Weekend guide",
                "question": "Which stops should we include?",
                "options": [
                    {"label": "Café by the river"},
                    {"label": "Garden walk"},
                    {"label": "Museum and lunch"}
                ],
                "multiSelect": mode != "question-radio", "allowCustom": true
            }],
            "responding": false, "can_attach": false
        });
        page.question = Some(serde_json::from_value(question).expect("fixture question"));
    } else {
        page.permission = Some(MobilePermission {
            request_id: "edit-guide".into(),
            turn_generation: 5,
            review_hash: "edit".into(),
            tool: "Edit".into(),
            input: "{\n  \"file\": \"guide.md\",\n  \"title\": \"Café by the river\"\n}".into(),
            can_allow: mode != "approval-deny",
        });
    }
    page
}

pub(super) fn app(mode: &'static str) -> Paired {
    let laptop = move || {
        Computer::new("Test laptop".into(), move || {
            let mut connection = crate::ios::read_only();
            if !mode.ends_with("-read") {
                connection
                    .device
                    .scopes
                    .extend([MobileScope::Prompt, MobileScope::Approve]);
                connection.drafts = Some(bruhs_peel::companion::pages::Drafts {
                    values: Default::default(),
                    save: Arc::new(|id, _| {
                        assert_eq!(id, "phone-1");
                        Ok(())
                    }),
                });
                connection.submit = Some(Arc::new(|_| panic!("unexpected submission")));
            }
            let page = prompt_snapshot(mode);
            Ok(Catalog::new(
                vec![page.thread.clone()],
                Default::default(),
                move |id, before| {
                    assert_eq!(id, page.thread.id);
                    assert!(before.is_none());
                    Ok(page.clone())
                },
            )
            .with_connection(connection))
        })
    };
    Paired::new(move || Ok(vec![laptop()])).with_restore(move || Ok(Launch::Resume(laptop())))
}

fn reveal_decisions(root: &UIView, input: &UITextView, mode: &str) {
    let panel = input
        .superview()
        .expect("review content")
        .downcast::<UIScrollView>()
        .expect("review scroll");
    let viewport = panel.convertRect_toView(panel.bounds(), Some(root));
    let bottom = viewport.origin.y + viewport.size.height;
    let composer = editor(root, "message");
    let editor_top = composer
        .convertRect_toView(composer.bounds(), Some(root))
        .origin
        .y;
    assert!(bottom <= editor_top, "composer covers review");
    let before = panel.contentOffset().y;
    let mut last = input.frame();
    last.origin.y += input.contentSize().height - 44.;
    last.size.height = 44.;
    panel.scrollRectToVisible_animated(last, false);
    let text = panel.convertRect_toView(last, Some(root));
    assert!(
        text.origin.y >= viewport.origin.y - 1. && text.origin.y + 44. <= bottom + 1.,
        "bottom of tool input unreachable"
    );
    let mut target = button(root, "deny").frame();
    target.size.height += 20.;
    panel.scrollRectToVisible_animated(target, false);
    let text = panel.convertRect_toView(last, Some(root));
    assert!(
        text.origin.y >= viewport.origin.y - 1. && text.origin.y + 44. <= bottom + 1.,
        "decision buttons separated from tool input"
    );
    for key in ["allow", "deny"] {
        let view = button(root, key);
        let frame = view.convertRect_toView(view.bounds(), Some(root));
        assert!(
            frame.origin.y >= viewport.origin.y - 1.
                && frame.origin.y + frame.size.height <= bottom + 1.,
            "decision hidden: {key}"
        );
        assert!(
            frame.origin.x >= viewport.origin.x - 1.
                && frame.origin.x + frame.size.width
                    <= viewport.origin.x + viewport.size.width + 1.
        );
        if view.isEnabled() {
            let mut point = frame.origin;
            point.x += frame.size.width / 2.;
            point.y += frame.size.height / 2.;
            assert_eq!(
                root.hitTest_withEvent(point, None).as_deref(),
                Some(view.as_ref()),
                "unreachable {key}"
            );
        }
        println!("ANSWER_REVEAL {mode} {key} enabled={} scroll={before}->{} text_end={} button={}..{} viewport_end={bottom} editor={editor_top}",view.isEnabled(),panel.contentOffset().y,text.origin.y+44.,frame.origin.y,frame.origin.y+frame.size.height);
    }
}

pub(super) fn check(root: &UIView, mode: &'static str) -> Option<&'static str> {
    if control(root, "history").is_none() {
        if let Some(list) = control(root, "results") {
            select(&list.downcast::<UITableView>().expect("threads"), 0);
            return None;
        }
    }
    let question = mode.starts_with("question");
    control(
        root,
        if question {
            "question"
        } else {
            "approval-review"
        },
    )?;
    #[derive(Clone, Copy)]
    enum Stage {
        Review,
        Decisions,
        First,
        Second,
        Keyboard(Instant),
        Verify,
    }
    thread_local! {static STAGE: Cell<Stage> = const {Cell::new(Stage::Review)};}
    let read = mode.ends_with("-read");
    let radio = mode == "question-radio";
    let selected = |key, active| {
        let choice = button(root, key);
        assert_eq!(choice.isEnabled(), !read);
        // SAFETY: UIKit's trait constants live for the process.
        let flag = unsafe { UIAccessibilityTraitSelected };
        assert_eq!(choice.accessibilityTraits(root.mtm()) & flag != 0, active);
        let role = if radio { "radio button" } else { "checkbox" };
        let state = if active { "selected" } else { "not selected" };
        assert!(spoken(root, key).ends_with(&format!("{role}, {state}")));
    };
    let next = match STAGE.get() {
        Stage::Review => {
            if hold("ANSWER_READY", "--capture-answers", mode) {
                return None;
            }
            let zoom = UIFontMetrics::defaultMetrics().scaledValueForValue(100.) / 100.;
            assert_eq!(
                control(root, "thread-sidebar").is_some(),
                root.bounds().size.width / zoom.max(1.) >= 720.,
                "thread sidebar ignored the text size"
            );
            let history = editor(root, "history");
            assert!(history
                .text()
                .to_string()
                .contains("Prepare the weekend guide."));
            assert!(history.bounds().size.height >= 44.);
            let key = if question {
                "question"
            } else {
                "approval-review"
            };
            let body = editor(root, key);
            println!(
                "ANSWER_SIZE {mode} history={:?} {key}={:?} size={:?}",
                history.frame(),
                body.frame(),
                body.contentSize()
            );
            println!(
                "ANSWER_ORIGIN {mode} size={:?} offset={:?}",
                history.contentSize(),
                history.contentOffset()
            );
            assert!(body.contentOffset().y <= 1.);
            assert!(
                body.contentSize().height <= body.bounds().size.height + 1.,
                "review text clipped"
            );
            assert!(history.contentOffset().y <= 1., "history did not fit");
            assert!(body.text().to_string().contains(if question {
                "Which stops should we include?"
            } else {
                "Café by the river"
            }));
            if !question {
                if read {
                    assert!(control(root, "approve-on-computer").is_some());
                    for key in ["allow", "deny"] {
                        assert!(control(root, key).is_none());
                    }
                } else {
                    assert_eq!(button(root, "allow").isEnabled(), mode != "approval-deny");
                    assert!(button(root, "deny").isEnabled());
                    assert_eq!(
                        button(root, "allow").currentTitleColor()
                            == button(root, "deny").currentTitleColor(),
                        mode != "approval-deny",
                        "disabled decision tint"
                    );
                    reveal_decisions(root, &body, mode);
                    STAGE.set(Stage::Decisions);
                    return None;
                }
                return Some(mode);
            }
            selected("option-0", false);
            selected("option-1", false);
            if read {
                for key in ["answer", "submit-answers", "skip-question"] {
                    assert!(control(root, key).is_none());
                }
                assert!(control(root, "answer-on-computer").is_some());
                return Some(mode);
            }
            activate(root, "option-0");
            Stage::First
        }
        Stage::Decisions => {
            let marker = if mode == "approval-deny" {
                "approval-deny-end"
            } else {
                "approval-end"
            };
            if hold("ANSWER_READY", "--capture-review-end", marker) {
                return None;
            }
            return Some(mode);
        }
        Stage::First => {
            selected("option-0", true);
            activate(root, "option-1");
            Stage::Second
        }
        Stage::Second => {
            selected("option-0", !radio);
            selected("option-1", true);
            write(root, "answer", "Your answer");
            Stage::Keyboard(Instant::now())
        }
        Stage::Keyboard(start) => {
            if start.elapsed() < Duration::from_millis(750) {
                return None;
            }
            keyboard(root, "answer");
            assert!(editor(root, "message").text().is_empty());
            Stage::Verify
        }
        Stage::Verify => {
            assert_eq!(editor(root, "answer").text().to_string(), DRAFT);
            assert!(button(root, "submit-answers").isEnabled());
            assert!(button(root, "skip-question").isEnabled());
            return Some(mode);
        }
    };
    STAGE.set(next);
    None
}
