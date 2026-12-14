//! Connection recovery for an empty directory, and a quiet status line when
//! threads are already available on the phone.
use super::directory::Filter;
use super::render::activate_control;
use super::*;
use bruhs_ui::{icons, zoom::px as scaled};

const WIDTH: f32 = 180.;
const HEIGHT: f32 = 112.;

pub(super) fn art(window: &Window, cx: &App) -> Option<Arc<RenderImage>> {
    let renderer = cx.svg_renderer();
    let svg = renderer.parse_svg(include_bytes!("offline.svg")).ok()?;
    let size = size(px(WIDTH), px(HEIGHT)).to_device_pixels(window.scale_factor());
    renderer.render_parsed(&svg, SvgSize::ExactSize(size)).ok()
}

impl Companion {
    pub(super) fn waiting_for_computer(&self) -> bool {
        self.is_directory()
            && !self.online
            && (self.inbox.disconnected || self.status.is_none())
            && (self.filter == Filter::Usage || self.threads.is_empty())
            && !self.inbox.search_open
            && !self.inbox.choosing_project
    }

    fn reconnect(&mut self, w: &mut Window, cx: &mut Context<'_, Self>) {
        if !self.inbox.disconnected || !self.foreground || self.pending.is_some() {
            return;
        }
        // A poll may already be in flight. Join it instead of restarting it
        // on every tap. Keep the response visible even on an immediate failure.
        self.inbox.waiting_for_retry = true;
        self.inbox.retry_at = Some(std::time::Instant::now());
        self.refresh(w, cx);
        cx.spawn(async move |view, cx| {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            let _ = view.update(cx, |_, cx| cx.notify());
        })
        .detach();
        cx.notify();
    }

    fn reconnect_action(&self, compact: bool, cx: &Context<'_, Self>) -> impl IntoElement {
        let retrying = self.inbox.retry_at.is_some_and(|at| {
            at.elapsed() < Duration::from_secs(1) || self.inbox.waiting_for_retry
        });
        let enabled = !retrying && self.foreground && self.pending.is_none();
        let control = connections::action(
            if retrying {
                "Reconnecting…"
            } else {
                "Reconnect"
            },
            icons::REFRESH,
            if compact {
                WebButtonVariant::Ghost
            } else {
                WebButtonVariant::Primary
            },
            enabled,
        )
        .when(!compact, |b| b.px_5().min_h(px(48.)).text_size(scaled(15.)))
        .when(compact, |b| b.px_1().text_color(theme::persimmon_400()));
        activate_control(control, enabled, cx, Self::reconnect)
    }

    pub(super) fn offline_line(&self, cx: &Context<'_, Self>) -> Div {
        div()
            .flex()
            .items_center()
            .justify_between()
            .when(inbox::large_type(), |el| el.flex_col().items_start())
            .child(div().text_color(theme::rambutan_400()).child("Offline"))
            .child(self.reconnect_action(true, cx))
    }

    pub(super) fn connection_view(&self, cx: &Context<'_, Self>) -> Div {
        let remote = self
            .selected
            .as_ref()
            .and_then(|h| h.peer.as_ref())
            .is_some_and(|p| p.remote())
            || self.relay_origin.is_some();
        let offline = self.inbox.disconnected;
        let title = if offline {
            "Computer offline"
        } else {
            "Connecting…"
        };
        let tip = if remote {
            "Make sure your computer is awake, online, and running Bruhs."
        } else {
            "Open Bruhs on your computer. Use the same Wi‑Fi on both devices."
        };
        let mut state = super::render::empty_state("computer-connection")
            .px_0()
            .py_4()
            .gap_3()
            .when_some(self.offline_art.clone().filter(|_| offline), |s, image| {
                let scale = if inbox::large_type() { 0.65 } else { 1. };
                s.image(img(image).w(px(WIDTH * scale)).h(px(HEIGHT * scale)).mb_3())
            })
            .child(
                div()
                    .id("connection-heading")
                    .role(Role::Heading)
                    .aria_label(title)
                    .font_family(theme::FontFace::Interface)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(scaled(22.).min(px(32.)))
                    .line_height(relative(1.25))
                    .child(title),
            );
        if offline {
            state = state
                .child(
                    div()
                        .id("connection-hint")
                        .role(Role::Label)
                        .aria_label(tip)
                        .max_w(px(318.))
                        .text_color(theme::rambutan_400())
                        .text_size(scaled(14.))
                        .line_height(relative(1.55))
                        .child(tip),
                )
                .child(
                    div()
                        .mt_3()
                        .max_w_full()
                        .child(self.reconnect_action(false, cx)),
                );
        }
        let pane = div().flex().flex_col().gap_3().child(state);
        if self.filter == Filter::Usage {
            pane
        } else {
            self.outbox_list(pane, cx)
        }
    }
}
