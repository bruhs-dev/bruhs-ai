use super::{ring_bytes, tone};
use crate::{appearance, chat::Live, Action, EpochMs, Sidebar, Thread};
use bruhs_models::{
    agent::AgentProvider,
    logic::{
        commands::COMPACT_UNAVAILABLE,
        compact::{cache_window_ms, summary_offer_due, IdleSummary},
        context_meter::ContextReading,
    },
    num::{ToFloatLossy, ToIntSaturating},
};
use bruhs_ui::icons;
use peel::{button, column, label, row, Context, ControlStyle, Dialog, Rect, Rgb, TextStyle, View};
use std::collections::HashSet;

pub(crate) const COMPACT: &str = "/compact";
const WIDTH: f64 = 240.;
const ROW: u16 = 32;
const METER: u16 = 28;
const METER_RING: u16 = 20;
const PADDING: u16 = 8;
const NOTICE_ROW: u16 = 38;
const GAP: f64 = 8.;
const SUMMARIZE: &str = "Summarize this Claude thread";
const KEEP_FULL: &str = "Keep full thread";
const KEEPS: &str = "Your next send keeps the full thread.";
const SUMMARIZES: &str = "This thread's cache expired, so your next send summarizes it first.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    Toggle,
    Close,
    Compact,
    KeepFull,
    WarmPoll,
}

#[derive(Default)]
pub(crate) struct Menu {
    open: Option<(u64, Option<Rect>)>,
    notice: Option<u64>,
    full: HashSet<u64>,
    pub(crate) idle: IdleSummary,
    pub(crate) api_key: bool,
    pub(crate) clock: Option<std::rc::Rc<dyn Fn() -> EpochMs>>,
}

impl Menu {
    pub(crate) fn is_open(&self, key: u64) -> bool {
        self.open.is_some_and(|(owner, _)| owner == key)
    }

    fn close(&mut self) {
        self.open = None;
        self.notice = None;
    }

    pub(crate) fn summarizes_first(&self, thread: &Thread, working: bool) -> bool {
        self.offer(thread, working)
            && !self.keeps_full(thread.key)
            && thread.files.is_empty()
            && thread.draft.trim() != COMPACT
    }

    pub(super) fn now(&self) -> EpochMs {
        self.clock.as_ref().map_or_else(EpochMs::now, |now| now())
    }

    pub(crate) fn sent(&mut self, key: u64) {
        self.full.remove(&key);
    }

    pub(crate) fn keeps_full(&self, key: u64) -> bool {
        self.full.contains(&key)
    }

    pub(crate) fn offer(&self, thread: &Thread, working: bool) -> bool {
        let now = self.now();
        if working || AgentProvider::for_model(&thread.model.id) != AgentProvider::Claude {
            return false;
        }
        let Some(reading) = thread.reply.latest_context_reading() else {
            return false;
        };
        let idle = thread.reply.last_activity_ms().map_or(0., |then| {
            (now.as_millis().saturating_sub(then)).to_f64_lossy()
        });
        summary_offer_due(self.idle, reading.used, idle, cache_window_ms(self.api_key))
    }
}

impl crate::chat::DesktopServices {
    /// Claude runs keep an inherited API key, whose prompt cache lasts
    /// five minutes instead of an hour (GPUI `claude_uses_api_key`).
    #[must_use]
    pub fn with_claude_api_key(mut self, enabled: bool) -> Self {
        self.claude_api_key = enabled;
        self
    }
}

impl Live {
    pub(crate) fn summarize_then_send(
        &mut self,
        id: &str,
        thread: &mut Thread,
        cx: &mut Context<Action>,
    ) {
        let state = self.conversations.entry(thread.key).or_default();
        let Some(queued) =
            state
                .queue
                .push_with_chips(id, &thread.draft, &thread.chips, EpochMs::now().as_f64())
        else {
            return;
        };
        self.last_queue_key += 1;
        state.add_row(id, queued, self.last_queue_key);
        state.held = false;
        thread.draft.clear();
        thread.chips.clear();
        self.launch(id, thread, COMPACT.into(), Vec::new(), cx);
    }

    fn compact(&mut self, id: &str, thread: &mut Thread, cx: &mut Context<Action>) -> bool {
        if AgentProvider::for_model(&thread.model.id) != AgentProvider::Claude {
            cx.announce(COMPACT_UNAVAILABLE);
            self.context.notice = Some(thread.key);
            return false;
        }
        if !self.can_send(thread) {
            return true;
        }
        let state = self.conversations.entry(thread.key).or_default();
        if state.editing() {
            return true;
        }
        if state.running.is_some() {
            if let Some(queued) = state.queue.push(id, COMPACT, EpochMs::now().as_f64()) {
                self.last_queue_key += 1;
                state.add_row(id, queued, self.last_queue_key);
            }
        } else {
            state.held = false;
            self.launch(id, thread, COMPACT.into(), Vec::new(), cx);
        }
        true
    }
}

fn text(ink: usize) -> TextStyle {
    TextStyle {
        foreground: Some(Rgb::from_hex(appearance::prose().palette.text[ink])),
        size: 12,
        ..appearance::small_label()
    }
}

fn meter(reading: ContextReading) -> View<Action> {
    let percent = u8::try_from(reading.percent().round().to_u64_saturating()).unwrap_or(100);
    row([
        label("context-meter", reading.label())
            .control_style(ControlStyle {
                svg: Some(ring_bytes(percent, tone(reading))),
                svg_size: Some(METER_RING),
                centered: true,
                ..Default::default()
            })
            .width(METER)
            .height(METER),
        label("context-used", reading.used_label()).control_style(ControlStyle {
            text: text(3),
            ..Default::default()
        }),
    ])
    .gap(8)
    .center_items()
    .height(METER)
}

fn menu_button(
    key: peel::Key,
    title: &str,
    name: String,
    event: Event,
    checked: bool,
) -> View<Action> {
    button(key, title, Action::Context(event))
        .control_style(ControlStyle {
            text: text(2),
            accessibility_label: Some(name),
            accessory: checked.then(|| (appearance::icon(icons::CHECK, "").bytes, 12)),
            text_padding: Some((8, 0)),
            leading: true,
            ..Default::default()
        })
        .height(ROW)
}

impl Sidebar {
    pub(crate) fn context_event(&mut self, event: Event, cx: &mut Context<Action>) {
        if event == Event::WarmPoll {
            return self.warm_poll(cx);
        }
        let Some(live) = self.live.as_mut() else {
            return;
        };
        let thread = self.threads.get_mut(&self.current).expect("current thread");
        match event {
            Event::WarmPoll => {}
            Event::Toggle if live.context.is_open(thread.key) => {
                live.context.close();
                cx.focus("context-ring");
            }
            Event::Toggle => {
                if thread.reply.latest_context_reading().is_none() {
                    return;
                }
                live.context.open = Some((thread.key, cx.button_anchor()));
                live.context.notice = None;
                cx.focus("context-compact");
            }
            Event::Close => {
                live.context.close();
                cx.focus(if thread.reply.latest_context_reading().is_some() {
                    "context-ring"
                } else {
                    "draft"
                });
            }
            Event::KeepFull => {
                if !live.context.full.remove(&thread.key) {
                    live.context.full.insert(thread.key);
                }
            }
            Event::Compact => {
                if live.compact(&self.current, thread, cx) {
                    live.context.close();
                    self.refresh_shelves();
                    cx.focus("draft");
                }
            }
        }
    }

    pub(crate) fn context_dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        let live = self.live.as_ref()?;
        let thread = &self.threads[&self.current];
        let (_, anchor) = live.context.open.filter(|(key, _)| *key == thread.key)?;
        let reading = thread.reply.latest_context_reading()?;
        let claude = AgentProvider::for_model(&thread.model.id) == AgentProvider::Claude;
        let mut items = vec![meter(reading)];
        let mut height = METER + 4;
        items.push(menu_button(
            "context-compact",
            "Compact thread",
            if claude {
                SUMMARIZE.into()
            } else {
                COMPACT_UNAVAILABLE.into()
            },
            Event::Compact,
            false,
        ));
        height += ROW;
        if live.context.notice == Some(thread.key) {
            items.push(
                label("context-notice", COMPACT_UNAVAILABLE)
                    .control_style(ControlStyle {
                        text: text(4),
                        wrap_label: true,
                        text_padding: Some((8, 0)),
                        ..Default::default()
                    })
                    .height(NOTICE_ROW),
            );
            height += NOTICE_ROW;
        }
        if live.context.offer(thread, live.working(thread.key)) {
            let full = live.context.keeps_full(thread.key);
            let effect = if full { KEEPS } else { SUMMARIZES };
            items.push(
                menu_button(
                    "context-keep-full",
                    KEEP_FULL,
                    format!("{KEEP_FULL}, {effect}"),
                    Event::KeepFull,
                    full,
                )
                .toggled(full),
            );
            height += ROW;
        }
        let count = u16::try_from(items.len()).unwrap_or(u16::MAX);
        height += 4 * count.saturating_sub(1) + 2 * PADDING + 2;
        let size = (WIDTH.min(bounds.width - 18.), f64::from(height));
        let area = Rect {
            x: 8.,
            y: 8.,
            width: (bounds.width - 16.).max(0.),
            height: (bounds.height - 16.).max(0.),
        };
        let (x, y) = anchor.map_or(
            (bounds.width - size.0 - 24., bounds.height - size.1 - 96.),
            |ring| (ring.x + ring.width - size.0, ring.y - size.1 - GAP),
        );
        let surface = appearance::theme().window;
        let border = appearance::overlay(surface, Rgb(255, 255, 255), 15);
        let fill = Rgb::from_hex(appearance::prose().palette.surface[0]);
        Some(Dialog {
            bounds: Rect {
                x: x.clamp(area.x, (area.x + area.width - size.0).max(area.x)),
                y: y.clamp(area.y, (area.y + area.height - size.1).max(area.y)),
                width: size.0,
                height: size.1,
            },
            dismiss: Action::Context(Event::Close),
            body: column([column(items)
                .gap(4)
                .padding(PADDING)
                .background(fill)
                .corner_radius(7)])
            .padding(1)
            .background(border)
            .corner_radius(8),
        })
    }
}
