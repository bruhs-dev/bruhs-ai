use super::{Action, Conversation, Live, Sidebar, Thread, STREAM};
use bruhs_models::logic::{
    composer_text::approaching_message_limit_hint,
    context_chip::extra_limit_chars,
    recall::{recall_step, RecallAction, RecallCursor, RecallDirection},
};
use peel::{button, label, Context, ControlStyle, View};

pub(crate) const LIMIT_HINT_HEIGHT: u16 = 20;
const STOP_GLYPH: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="12" viewBox="0 0 12 12"><rect width="12" height="12" rx="3" fill="black"/></svg>"#;

#[derive(Clone)]
pub(crate) enum Command {
    Stop,
    Recall(RecallDirection),
    EditLatestQueued,
    KeepCaret,
    Opposite,
    Steered(u64, Result<(), String>),
}

impl Conversation {
    pub(super) fn interrupt(&mut self, thread: &mut Thread, cx: &mut Context<Action>) {
        cx.cancel_local_for(STREAM, thread.key);
        self.running.take();
        self.clear_reviews(thread.key, cx);
        self.held = !self.queue.is_empty();
        thread.reply.finish(true, None);
    }
}

impl Live {
    pub(crate) fn stop_button(&self, thread: &Thread, height: u16) -> Option<View<Action>> {
        let state = self.conversations.get(&thread.key)?;
        if state.running.is_none() || thread.draft.trim().is_empty() {
            return None;
        }
        let control = button("stop", "Stop", Action::Composer(Command::Stop)).height(height);
        if !cfg!(target_os = "macos") {
            return Some(control.width(72).control_style(ControlStyle {
                accessibility_label: Some("Stop generation".into()),
                ..Default::default()
            }));
        }
        use crate::appearance;
        Some(
            control
                .width(height)
                .background(peel::Rgb::from_hex(0xdf3f37))
                .corner_radius(height / 2)
                .control_style(ControlStyle {
                    text: peel::TextStyle {
                        foreground: Some(peel::Rgb::from_hex(0xfef2f2)),
                        ..appearance::small_action()
                    },
                    icon_only: true,
                    svg: Some(STOP_GLYPH),
                    svg_size: Some(12),
                    accessibility_label: Some("Stop generation".into()),
                    ..Default::default()
                }),
        )
    }

    fn recall_outcome(
        &self,
        thread: &Thread,
        prompts: &[bruhs_models::logic::recall::SentPrompt],
        direction: RecallDirection,
    ) -> Option<(RecallAction, Option<RecallCursor>)> {
        if thread.draft.contains('\n') {
            return None;
        }
        let cursor = self
            .recall
            .as_ref()
            .filter(|(key, _)| *key == thread.key)
            .map(|(_, cursor)| cursor);
        let outcome = recall_step(
            prompts,
            cursor,
            &thread.draft,
            !thread.files.is_empty(),
            direction,
            true,
        );
        (outcome.action != RecallAction::Pass).then_some((outcome.action, outcome.cursor))
    }

    pub(crate) fn recall_arrows(&self, thread: &Thread) -> Option<(Action, Action)> {
        if self
            .conversations
            .get(&thread.key)
            .is_some_and(Conversation::editing)
        {
            return None;
        }
        let prompts = thread.reply.sent_prompts();
        let older = self.recall_outcome(thread, &prompts, RecallDirection::Older);
        let newer = self.recall_outcome(thread, &prompts, RecallDirection::Newer);
        (older.is_some() || newer.is_some()).then(|| {
            (
                Action::Composer(Command::Recall(RecallDirection::Older)),
                Action::Composer(Command::Recall(RecallDirection::Newer)),
            )
        })
    }
}

pub(crate) fn limit_hint(thread: &Thread) -> Option<View<Action>> {
    let hint = approaching_message_limit_hint(&thread.draft, extra_limit_chars(&thread.chips))?;
    Some(
        peel::row([
            peel::spacer().width(bruhs_ui::tokens::CHAT_COMPOSER_INPUT_INSET),
            label("message-limit", hint).control_style(ControlStyle {
                text: peel::TextStyle {
                    foreground: Some(tone(bruhs_ui::tokens::DURIAN_300_DARK, 0x705009)),
                    ..crate::appearance::small_label()
                },
                ..Default::default()
            }),
        ])
        .gap(0)
        .height(LIMIT_HINT_HEIGHT),
    )
}

pub(crate) fn tone(dark: u32, light: u32) -> peel::Rgb {
    peel::Rgb::from_hex(if crate::appearance::theme().dark {
        dark
    } else {
        light
    })
}

impl Sidebar {
    pub(crate) fn composer_command(&mut self, command: Command, cx: &mut Context<Action>) {
        match command {
            Command::Opposite => return self.send_draft(true, cx),
            Command::Steered(key, outcome) => return self.steered(key, outcome),
            _ => {}
        }
        let Some(live) = &mut self.live else { return };
        let thread = self.threads.get_mut(&self.current).expect("active thread");
        match command {
            Command::Stop => {
                let Some(state) = live.conversations.get_mut(&thread.key) else {
                    return;
                };
                if state.running.is_none() {
                    return;
                }
                let generation = state.generation;
                let key = thread.key;
                state.interrupt(thread, cx);
                live.stop_clock_when_idle(cx);
                self.settle_thread_waits(key, generation, crate::messaging::Ended::Stopped);
                self.refresh_shelves();
                cx.focus("draft");
            }
            Command::Recall(direction) => {
                let prompts = thread.reply.sent_prompts();
                let Some((action, cursor)) = live.recall_outcome(thread, &prompts, direction)
                else {
                    return;
                };
                live.recall = cursor.map(|cursor| (thread.key, cursor));
                let text = match action {
                    RecallAction::Place(text) => text,
                    RecallAction::Clear => String::new(),
                    RecallAction::Pass => return,
                };
                if text != thread.draft {
                    let end = text.len();
                    self.edit_draft(text, Some(end), cx);
                }
            }
            Command::KeepCaret | Command::Opposite | Command::Steered(..) => {}
            Command::EditLatestQueued => {
                let Some(state) = live.conversations.get_mut(&thread.key) else {
                    return;
                };
                state.edit_latest(&self.current, thread);
                cx.focus("draft");
            }
        }
    }

    pub(crate) fn queue_cancel(&self, focus: &str) -> Option<Action> {
        let live = self.live.as_ref()?;
        let key = self.threads[&self.current].key;
        (focus == "draft"
            && live
                .conversations
                .get(&key)
                .is_some_and(Conversation::editing))
        .then_some(Action::Queue(super::QueueCommand::Cancel))
    }

    pub(crate) fn composer_key(
        &self,
        shortcut: peel::Shortcut,
        focus: Option<&str>,
        selection: &dyn Fn(peel::Key) -> Option<std::ops::Range<usize>>,
    ) -> Option<Action> {
        let opposite = peel::Shortcut {
            primary: true,
            shift: false,
            alt: false,
            key: peel::ShortcutKey::Enter,
        };
        if shortcut == opposite && focus == Some("draft") && self.live.is_some() {
            return Some(Action::Composer(Command::Opposite));
        }
        self.edit_latest_key(shortcut, focus, selection)
    }

    fn edit_latest_key(
        &self,
        shortcut: peel::Shortcut,
        focus: Option<&str>,
        selection: &dyn Fn(peel::Key) -> Option<std::ops::Range<usize>>,
    ) -> Option<Action> {
        if shortcut
            != (peel::Shortcut {
                primary: false,
                shift: false,
                alt: true,
                key: peel::ShortcutKey::Up,
            })
            || focus != Some("draft")
            || self.mention_open()
            || self.slash_open()
            || self.models.is_open()
        {
            return None;
        }
        let live = self.live.as_ref()?;
        let thread = &self.threads[&self.current];
        let queued = live
            .conversations
            .get(&thread.key)
            .is_some_and(|state| !state.queue.is_empty());
        Some(Action::Composer(
            if queued && selection("draft") == Some(0..0) {
                Command::EditLatestQueued
            } else {
                Command::KeepCaret
            },
        ))
    }
}
