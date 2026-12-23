use super::*;
use bruhs_models::{mobile::MobileScope, EpochMs};
use bruhs_peel::companion::{media::Device, pages::Drafts};
use objc2_foundation::NSIndexPath;

const RICH:&str = "## Garden route\n\n**Café 東京 🍊** and *open paths*. Check `guide`.\n\n9. Pick a path\n10. Take the bridge through the trees to the old garden";
const RAW: &str = "See [details](https://example.org)";
const PROBLEM: &str = "Build stopped. Check the project on your computer.";
const EMPTY: &str = "No reply received. Check the agent on your computer.";
const SNIPPET: &str = "```rust\nlet city = \"京都\";\n```";

fn fixture(mut page: MobileThreadSnapshot, source: bool) -> MobileThreadSnapshot {
    for (message, body) in page.messages.iter_mut().zip(if source {
        [RAW, PROBLEM, ""]
    } else {
        [RICH, SNIPPET, "Looks good."]
    }) {
        message.text = body.into();
        message.full_bytes = body.len();
        message.role = if body == "Looks good." {
            "user"
        } else {
            "assistant"
        }
        .into();
        message.notice = (body == PROBLEM).then(|| PROBLEM.into());
        message.duration_ms = (body == RICH).then_some(61_500);
    }
    page
}

thread_local! {
    static STEP: Cell<u8> = const { Cell::new(0) };
    static START: Cell<Option<Instant>> = const { Cell::new(None) };
}

pub(super) fn enabled() -> bool {
    std::env::args().any(|a| a == "--rendering")
}

pub(super) fn catalog() -> Catalog {
    let mut threads = crate::catalog::threads().split_off(3);
    threads[0].needs_answer = false;
    threads[0].updated_at_ms = EpochMs::now().as_millis().saturating_sub(180_000);
    threads[1].updated_at_ms = threads[0].updated_at_ms.saturating_sub(60_000);
    threads[1].state = MobileThreadState::Idle;
    let mut conn = read_only();
    conn.device.scopes.insert(MobileScope::Prompt);
    conn.submit = Some(Arc::new(|_| panic!("never send")));
    conn.save_pin = Some(Arc::new(|_, _| panic!("never pin")));
    conn.open_web = Some(Arc::new(|_| panic!("never open a web link")));
    conn.device_inputs = Some(Device {
        document: || panic!("no file picker"),
        permission: || panic!("no media permissions"),
        record: || panic!("no recording"),
    });
    conn.drafts = Some(Drafts {
        values: Default::default(),
        save: Arc::new(|id, value| {
            assert_eq!(id, "phone-4");
            assert_eq!(value, format!("> {RAW}\n\n"));
            Ok(())
        }),
    });
    Catalog::new(threads.clone(), Default::default(), move |id, before| {
        assert!(before.is_none());
        let thread = threads.iter().find(|t| t.id == id).expect("fixture");
        Ok(fixture(
            crate::catalog::history(thread.clone()),
            id == "phone-4",
        ))
    })
    .with_connection(conn)
}

fn offset(text: &str, word: &str) -> usize {
    text[..text.find(word).expect("visible text")]
        .encode_utf16()
        .count()
}

fn font(history: &UITextView, text: &str, word: &str) -> f64 {
    let at = offset(text, word);
    // SAFETY: The fixture locates a nonempty word in the current attributed string on the UIKit thread.
    unsafe {
        history
            .attributedText()
            .attribute_atIndex_effectiveRange(NSFontAttributeName, at, std::ptr::null_mut())
            .expect("font")
            .downcast::<UIFont>()
            .expect("message font")
            .pointSize()
    }
}

fn continuation(history: &UITextView, text: &str) -> Option<f64> {
    let caret = |i: usize| {
        let at = history
            .positionFromPosition_offset(
                &history.beginningOfDocument(),
                isize::try_from(i).expect("offset"),
            )
            .expect("caret");
        history.caretRectForPosition(&at).origin
    };
    let at = offset(text, "Take the bridge");
    let first = caret(at);
    let rest = "Take the bridge through the trees to the old garden"
        .match_indices(' ')
        .map(|(i, _)| caret(at + i + 1))
        .find(|p| p.y > first.y + 1.)?;
    Some(rest.x - first.x)
}

fn button(history: &UITextView, label: &str) -> Retained<UIButton> {
    let button = history
        .subviews()
        .to_vec()
        .into_iter()
        .find(|item| {
            item.accessibilityLabel(history.mtm())
                .is_some_and(|name| name.to_string() == label)
        })
        .expect("message control")
        .downcast::<UIButton>()
        .expect("button");
    assert!(button.isAccessibilityElement(history.mtm()));
    assert!(button.bounds().size.width >= 44. && button.bounds().size.height >= 44.);
    button
}

fn select(history: &UITextView, text: &str, word: &str) -> NSRange {
    let range = NSRange::new(offset(text, word), word.encode_utf16().count());
    history::select(history, range.location, range.length);
    assert_eq!(selected(history), range);
    range
}

pub(super) fn check(root: &UIView) -> Option<&'static str> {
    let stage = STEP.get();
    if matches!(stage, 0 | 4) {
        let table = control(root, "results")?
            .downcast::<UITableView>()
            .expect("threads");
        let path = NSIndexPath::indexPathForRow_inSection(isize::from(stage == 4), 0);
        START.set(Some(Instant::now()));
        STEP.set(stage + 1);
        table
            .delegate()?
            .tableView_didSelectRowAtIndexPath(&table, &path);
        return None;
    }
    let history = control(root, "history")?
        .downcast::<UITextView>()
        .expect("history");
    let text = history.text().to_string();
    if stage == 1 || stage == 5 {
        let elapsed = START.take().expect("timer").elapsed().as_micros();
        println!("RENDER_MARKER {stage} elapsed_us={elapsed}");
        STEP.set(stage + 1);
        history.setContentOffset(Default::default());
        return None;
    }
    let top = history.contentOffset().y;
    if matches!(stage, 2 | 3 | 6) && top.abs() > 1. {
        history.setContentOffset(Default::default());
        return None;
    }
    match stage {
        2 => {
            if review::hold_at("rich") {
                return None;
            }
            assert!(text.contains("9. Pick a path\n10. Take the bridge"));
            assert!(text.contains("let city = \"京都\";"));
            let title = font(&history, &text, "Garden route");
            let body = font(&history, &text, "open paths");
            let code = font(&history, &text, "let city");
            let indent = continuation(&history, &text);
            println!(
                "RENDER_RICH top={top} title={title} body={body} code={code} indent={indent:?}"
            );
            assert!(title > body && body > code);
            assert!(
                indent.is_none_or(|shift| shift.abs() <= 1.),
                "wrapped list lost its hanging indent: {indent:?}"
            );
            STEP.set(3);
            message_action(&history, RICH, false)
                .sendActionsForControlEvents(UIControlEvents::TouchUpInside);
        }
        3 => {
            if review::hold_at("expanded") {
                return None;
            }
            button(&history, "Copy message");
            button(&history, "Quote message");
            let before = select(&history, &text, "Café 東京 🍊");
            message_action(&history, RICH, true)
                .sendActionsForControlEvents(UIControlEvents::TouchUpInside);
            assert_eq!(before, selected(&history));
            STEP.set(4);
            press(root, "back");
        }
        6 => {
            if review::hold_at("source") {
                return None;
            }
            for literal in [RAW, PROBLEM, EMPTY] {
                assert_eq!(text.matches(literal).count(), 1);
            }
            let name = history
                .subviews()
                .to_vec()
                .into_iter()
                .filter(|v| v.isAccessibilityElement(root.mtm()))
                .filter_map(|v| v.accessibilityLabel(root.mtm()))
                .map(|s| s.to_string())
                .collect::<Vec<_>>()
                .join(" ");
            for literal in [RAW, PROBLEM, EMPTY] {
                assert!(
                    name.contains(literal),
                    "{literal} missing from accessible transcript"
                );
            }
            let body = font(&history, &text, "details");
            let notice = font(&history, &text, "Build stopped");
            let icons = history
                .subviews()
                .to_vec()
                .iter()
                .filter_map(|v| v.downcast_ref::<UIImageView>())
                .filter(|v| v.image().is_some() && v.frame().size.width == 17.)
                .count();
            println!("RENDER_SOURCE top={top} body={body} notice={notice} icons={icons}");
            assert_eq!(icons, 2, "transcript omitted the reply warning icons");
            assert!(notice < body);
            let before = select(&history, &text, "https://example.org");
            STEP.set(7);
            message_action(&history, RAW, false)
                .sendActionsForControlEvents(UIControlEvents::TouchUpInside);
            assert_eq!(before, selected(&history));
        }
        7 => {
            STEP.set(8);
            button(&history, "Quote message")
                .sendActionsForControlEvents(UIControlEvents::TouchUpInside);
        }
        8 => {
            let editor = control(root, "message")?
                .downcast::<UITextView>()
                .expect("composer");
            assert_eq!(editor.text().to_string(), format!("> {RAW}\n\n"));
            println!("RENDER_RESULT source=true selection=true quote=true");
            return Some("paired-rendering");
        }
        _ => unreachable!(),
    }
    None
}
