use super::*;
use crate::{ComputerFeed, ScreenUpdate};
use bruhs_models::local_tools::{validate_input, ComputerInput, Control as Driver};
use std::cell::Cell;

mod input;
const CONNECT: Key = "crew-computer-connect";
const FRAME: Key = "crew-computer-frame";
const VIEW: Key = "crew-computer-view";
const ADDRESS: Key = "crew-computer-address";

#[derive(Default)]
pub(in crate::dock::crew) struct Live {
    epoch: u64,
    session: Option<String>,
    feed: Option<Arc<dyn ComputerFeed>>,
    frame: Option<Arc<[u8]>>,
    size: Cell<(f64, f64)>,
    address: String,
    edited: bool,
    held: bool,
    notice: Option<&'static str>,
}

#[derive(Clone)]
pub(crate) enum Message {
    Connected(u64, Option<Arc<dyn ComputerFeed>>),
    Update(u64, ScreenUpdate),
    Address(String),
    Paste,
    Leave,
    Navigate,
    Send(ComputerInput),
    Draw(peel::DrawEvent),
}

fn msg(m: Message) -> Action {
    action(Event::Live(m))
}

impl Live {
    pub(in crate::dock::crew) fn clear(&mut self, cx: &mut Context<Action>) {
        cx.cancel(CONNECT);
        cx.cancel(FRAME);
        *self = Self {
            epoch: self.epoch.wrapping_add(1),
            ..Default::default()
        };
    }

    pub(super) fn streaming(&self) -> bool {
        self.session.is_some()
    }

    fn watch(&self, cx: &mut Context<Action>) {
        let Some(feed) = self.feed.clone() else {
            return;
        };
        let epoch = self.epoch;
        cx.local(FRAME, async move {
            msg(Message::Update(epoch, feed.next().await))
        });
    }

    pub(super) fn reconcile(
        &mut self,
        host: &dyn AutomationHost,
        state: Option<&ComputerState>,
        cx: &mut Context<Action>,
    ) {
        let Some((state, id)) = state
            .filter(|s| !s.headed && !s.unsupported)
            .and_then(|s| s.session_id.as_ref().map(|id| (s, id)))
        else {
            self.clear(cx);
            return;
        };
        if self.session.as_ref() != Some(id) {
            self.clear(cx);
            let Some(connect) = host.feed_connector() else {
                return;
            };
            self.session = Some(id.clone());
            let epoch = self.epoch;
            let id = id.clone();
            cx.latest(CONNECT, move || {
                msg(Message::Connected(epoch, connect(&id)))
            });
        }
        self.sync_address(state);
    }

    fn sync_address(&mut self, state: &ComputerState) {
        if state.control != Driver::Owner {
            self.edited = false;
            self.held = false;
        }
        if !self.edited {
            self.address = state.url.clone().unwrap_or_default();
        }
    }

    fn connected(&self, state: &ComputerState) -> bool {
        self.session.is_some()
            && self.session == state.session_id
            && !state.headed
            && !state.unsupported
    }

    fn send(&mut self, state: &ComputerState, input: ComputerInput) {
        if !self.connected(state) || state.control != Driver::Owner {
            return;
        }
        let Some(feed) = &self.feed else { return };
        if let Err(reason) = validate_input(&input, state.viewport) {
            self.notice = Some(reason);
            return;
        }
        self.notice = None;
        if matches!(input, ComputerInput::Navigate { .. }) {
            self.edited = false;
        }
        feed.send(input);
    }

    fn received(
        &mut self,
        state: &ComputerState,
        message: Message,
        input: bool,
        cx: &mut Context<Action>,
    ) -> Option<ComputerState> {
        if !self.connected(state) {
            return None;
        }
        match message {
            Message::Connected(epoch, feed) if epoch == self.epoch => {
                self.feed = feed;
                if self.feed.is_some() {
                    self.watch(cx);
                } else {
                    self.lost(cx);
                }
            }
            Message::Update(epoch, update) if epoch == self.epoch => {
                match update {
                    ScreenUpdate::Frame(bytes) => {
                        self.frame = Some(bytes);
                        if let Some(feed) = &self.feed {
                            feed.ack();
                        }
                    }
                    ScreenUpdate::State(next)
                        if next.agent_id == state.agent_id
                            && next.session_id == state.session_id
                            && !next.headed
                            && !next.unsupported =>
                    {
                        self.sync_address(&next);
                        self.watch(cx);
                        return Some(next);
                    }
                    ScreenUpdate::State(_) | ScreenUpdate::Closed => {
                        self.lost(cx);
                        return None;
                    }
                }
                self.watch(cx);
            }
            Message::Address(value) if input && state.control == Driver::Owner => {
                self.address = value;
                self.edited = true;
            }
            Message::Paste if input && state.control == Driver::Owner && self.frame.is_some() => {
                if let Some(text) = cx.paste_text() {
                    self.send(state, ComputerInput::Text { text });
                }
            }
            Message::Leave if state.control == Driver::Owner && self.feed.is_some() => {
                cx.focus(ADDRESS)
            }
            Message::Navigate if input => self.send(
                state,
                ComputerInput::Navigate {
                    url: self.address.clone(),
                },
            ),
            Message::Send(event) if input => self.send(state, event),
            Message::Draw(event)
                if input && self.frame.is_some() && state.control == Driver::Owner =>
            {
                self.draw_input(state, event)
            }
            _ => {}
        }
        None
    }

    fn lost(&mut self, cx: &mut Context<Action>) {
        self.clear(cx);
        self.notice = Some("The live view disconnected. Refresh status to reconnect.");
    }

    pub(super) fn navigation(
        &self,
        enabled: bool,
        state: Option<&ComputerState>,
    ) -> Vec<View<Action>> {
        let owner = self.feed.is_some()
            && state.is_some_and(|s| self.connected(s) && s.control == Driver::Owner);
        let go = msg(Message::Navigate);
        let address = if owner {
            &self.address
        } else {
            state.and_then(|s| s.url.as_deref()).unwrap_or_default()
        };
        let mut items = vec![peel::input(ADDRESS, ADDRESS_LABEL, address, |url| {
            msg(Message::Address(url))
        })
        .on_submit(go.clone())
        .enabled(enabled && owner)];
        if owner {
            let theme = appearance::theme();
            for (key, title, command) in [
                ("crew-page-go", "Go", go),
                (
                    "crew-page-back",
                    BACK,
                    msg(Message::Send(ComputerInput::Back)),
                ),
                (
                    "crew-page-reload",
                    RELOAD,
                    msg(Message::Send(ComputerInput::Reload)),
                ),
            ] {
                items.push(
                    button(key, title, command)
                        .control_style(appearance::outline(&theme, theme.window))
                        .width(appearance::small_action_width(title, 14) + 20)
                        .height(32)
                        .enabled(enabled),
                );
            }
        }
        items
    }
    fn controls(&self, parts: &mut Vec<View<Action>>, state: &ComputerState) {
        if let Some(notice) = self.notice {
            parts.push(
                label("crew-computer-live-notice", notice)
                    .control_style(ControlStyle {
                        text: appearance::theme().secondary,
                        wrap_label: true,
                        ..Default::default()
                    })
                    .height(42),
            );
        }
        if !self.connected(state) {
            return;
        }
        if self.frame.is_none() {
            parts.push(label("crew-live-wait", "Waiting for the live view…").height(26));
        }
    }
}

impl Crew {
    pub(in crate::dock) fn live_shortcut(
        &self,
        key: peel::Shortcut,
        focus: Option<peel::ShortcutFocus>,
    ) -> Option<Action> {
        if self.tab != Tab::Computer
            || focus?.key != VIEW
            || self.live.frame.is_none()
            || self.editing()
            || !self.writable()
            || self.computer.changing
        {
            return None;
        }
        let state = self.computer.state.as_ref()?;
        if !self.live.connected(state) || state.control != Driver::Owner {
            return None;
        }
        match key.key {
            peel::ShortcutKey::Function(6) => Some(msg(Message::Leave)),
            peel::ShortcutKey::Character('v' | 'V') if key.primary && !key.alt => {
                Some(msg(Message::Paste))
            }
            _ => None,
        }
    }

    pub(super) fn receive_screen(&mut self, m: Message, writable: bool, cx: &mut Context<Action>) {
        let Some(state) = &self.computer.state else {
            return;
        };
        let streaming = self.live.streaming();
        if let Some(next) = self
            .live
            .received(state, m, writable && !self.computer.changing, cx)
        {
            if self.computer.busy && !self.computer.changing {
                cx.cancel(STATUS);
                self.computer.busy = false;
                self.computer.revision = self.computer.revision.wrapping_add(1);
            }
            self.computer.state = Some(Arc::new(next));
        } else if streaming && !self.live.streaming() && !self.computer.busy {
            cx.after(
                POLL,
                Duration::from_millis(COMPUTER_POLL_MS),
                action(Event::Read(self.computer.revision)),
            );
        }
    }

    pub(in crate::dock::crew) fn screen(
        &self,
        parts: &mut Vec<View<Action>>,
        width: f64,
        height: f64,
        compact: bool,
    ) {
        if self.tab != Tab::Computer {
            return;
        }
        let Some(state) = self.computer.state.as_deref() else {
            return;
        };
        self.live.controls(parts, state);
        let controls = computer_controls(Some(state), true, true, true);
        let hint = computer_hint(controls, Some(state), true);
        let hint_line = hint.map(|hint| {
            label("crew-computer-hint", hint)
                .height(20)
                .control_style(ControlStyle {
                    text: appearance::theme().secondary,
                    ..Default::default()
                })
        });
        let Some(frame) = &self.live.frame else {
            parts.extend(hint_line);
            return;
        };
        if !self.live.connected(state) {
            return;
        }
        let (gap, padding) = if compact { (6., 20.) } else { (10., 36.) };
        let available = height
            - padding
            - 20.
            - gap
            - parts.iter().map(|v| v.natural_height() + gap).sum::<f64>();
        let viewport = state.viewport;
        let (w, h) = (f64::from(viewport.width), f64::from(viewport.height));
        if w == 0. || h == 0. || width <= padding {
            self.live.size.set((0., 0.));
            return;
        }
        let scale = ((width - padding) / w).min(available.min(height - 320.).max(136.) / h);
        let (w, h) = ((w * scale).floor(), (h * scale).floor());
        self.live.size.set((w, h));
        let view = peel::drawing(
            VIEW,
            hint.map_or_else(
                || LIVE_VIEW_LABEL.to_owned(),
                |h| format!("{LIVE_VIEW_LABEL}. {h}"),
            ),
            peel::Drawing {
                background: [0, 0, 0, 255],
                items: Arc::from([peel::DrawItem::Image {
                    bounds: Rect {
                        x: 0.,
                        y: 0.,
                        width: w,
                        height: h,
                    },
                    rotation: 0.,
                    bytes: frame.clone(),
                }]),
            },
            input::event,
        );
        use bruhs_models::num::ToIntSaturating;
        parts.push(
            row([spacer(), view.width(w.to_u16_saturating()), spacer()])
                .gap(0)
                .height(h.to_u16_saturating()),
        );
        parts.extend(hint_line);
    }
}
