use super::*;

fn rows() -> Option<usize> {
    std::env::args().find_map(|arg| {
        let n = arg
            .strip_prefix("--stable-rows=")?
            .parse()
            .expect("row count");
        assert!(matches!(n, 1 | 25 | 50));
        Some(n)
    })
}

pub(super) fn extend(page: &mut MobileThreadSnapshot) {
    let Some(count) = rows() else { return };
    let mut reply = page.messages.pop().expect("streaming reply");
    let mut code = page.messages.pop().expect("snippet");
    let mut item = page.messages.pop().expect("earlier message");
    let at = bruhs_models::EpochMs::now().as_millis() - 864_000_000;
    code.at_ms = Some(at);
    code.index = 0;
    page.messages.push(code);
    for i in 1..count {
        item.index = i;
        item.text = format!("Earlier {i} · 東京 🍊");
        item.full_bytes = item.text.len();
        item.at_ms = Some(at);
        item.reference = format!("previous-{i}");
        page.messages.push(item.clone());
    }
    reply.index = count;
    page.messages.push(reply);
}

#[derive(Default)]
pub(super) struct Controls {
    previous: Vec<(Retained<UIButton>, isize, String)>,
    lost: usize,
}

impl Controls {
    pub(super) fn capture(&mut self, history: &UITextView) {
        let mut messages = 0;
        let mtm = history.mtm();
        for child in history.subviews().to_vec() {
            let Ok(button) = child.downcast::<UIButton>() else {
                continue;
            };
            let Some(name) = button.accessibilityLabel(mtm) else {
                continue;
            };
            let name = name.to_string();
            if name.ends_with(". Message actions") && !name.contains("Preview checks") {
                messages += 1;
            } else if !name.ends_with(", message options") {
                continue;
            }
            check_transcript_button(&button);
            let tag = button.tag();
            self.previous.push((button, tag, name));
        }
        assert_eq!(messages, rows().unwrap_or(2));
        assert_eq!(self.previous.len(), rows().map_or(2, |n| 2 * n));
    }

    pub(super) fn observe(&mut self, history: &UITextView, frame: usize) {
        let total = self.previous.len();
        let mut kept = 0;
        for (button, tag, name) in self.previous.drain(..) {
            if button.superview().as_deref() == Some(history as &UIView) {
                check_transcript_button(&button);
                assert_eq!(button.tag(), tag);
                assert_eq!(
                    button
                        .accessibilityLabel(history.mtm())
                        .expect("prior action")
                        .to_string(),
                    name
                );
                kept += 1;
            }
        }
        self.lost += total - kept;
        println!(
            "LIVE_CONTROLS frame={frame} prior={total} retained={kept} removed={}",
            total - kept
        );
    }

    pub(super) fn finish(&self) {
        assert_eq!(self.lost, 0, "streaming detached an earlier UIKit action");
    }
}
