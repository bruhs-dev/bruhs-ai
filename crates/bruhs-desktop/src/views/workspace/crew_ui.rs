//! The Crew app: its sidebar lists every bruh with its face, status and
//! unread count and the rooms under them; the page with no bruh open; and
//! the New bruh dialog (the room dialog is `room_ui.rs`). Bruhs and rooms
//! never mix into the Chat app's thread sorting, folds or keyboard rows.

use super::sidebar_ui::{
    SIDEBAR_CARD_X_PADDING_PX, SIDEBAR_CONTROLS_GAP_PX, SIDEBAR_CONTROLS_X_PADDING_PX,
    SIDEBAR_ICON_BUTTON_PX, SIDEBAR_LIST_SCROLLBAR_PADDING_PX, SIDEBAR_SECTION_LABEL_INSET_PX,
};
use super::*;
use crate::views::crew_face::bruh_face;
use crate::views::reactive_automations::local_time;
use bruhs_models::crew::room::{
    new_room_block, room_rail_rows, RoomRailRow, NEW_ROOM, NO_BRUHS_YET,
};
use bruhs_models::crew::{
    rail_order, status_line, BruhState, BruhStatus, ServiceNotice, RAIL_FACE_PX,
};
use bruhs_models::reactive::ReactiveCommand;
use bruhs_ui::press::on_press_view;

const CREW_TITLE: &str = "Crew";
const CREW_PAGE_HEADING: &str = "Your crew";
const CREW_PAGE_DESCRIPTION: &str =
    "Bruhs are agents that keep working on their own. Make one, or a room for a few to share.";
const NEW_BRUH_LABEL: &str = "New bruh";
const SERVICE_INSTALL_CMD: &str = "bruhs-server service install";
/// Short enough for one line at the default sidebar width. The poll keeps
/// reading, so Retry turns to Retrying on its own while it does.
const CREW_OFFLINE_TITLE: &str = "Crew offline";
const CREW_OFFLINE_REASON: &str = "Server isn't answering.";
const CREW_REFUSED_TITLE: &str = "Crew error";
const CREW_REFUSED_REASON: &str = "Server sent an error.";
const CREW_RETRY_LABEL: &str = "Retry";
const CREW_RETRYING_LABEL: &str = "Retrying…";
/// Web `px-2 pb-2` around the rail, `px-1` inside it.
const CREW_X_PADDING_PX: f32 = SIDEBAR_CONTROLS_X_PADDING_PX;
const CREW_BOTTOM_PADDING_PX: f32 = 8.0;
const CREW_INNER_X_PADDING_PX: f32 = 4.0;
const CREW_GAP_PX: f32 = 4.0;
/// A notice card's right inset inside the rail, so its edges sit where the
/// Chat app's thread cards do, whose list keeps room for its scrollbar.
const CREW_CARD_RIGHT_INSET_PX: f32 = SIDEBAR_LIST_SCROLLBAR_PADDING_PX - CREW_X_PADDING_PX;
/// Web `space-y-0.5` between rows.
const CREW_ROW_GAP_PX: f32 = 2.0;
/// A row's transparent focus border. The web draws an outline instead, so
/// the border comes out of the row's padding.
const CREW_ROW_BORDER_PX: f32 = 1.0;
/// Web `px-2 py-1` on a row, less the focus border.
const CREW_ROW_X_PADDING_PX: f32 = 8.0 - CREW_ROW_BORDER_PX;
const CREW_ROW_Y_PADDING_PX: f32 = 4.0 - CREW_ROW_BORDER_PX;
/// Web `max-h-[40vh]` on the lists: they take at most this share of the
/// window's height, and scroll beyond it.
const CREW_RADIUS_GRAPE_PX: f32 = 8.0;
const CREW_RADIUS_SEED_PX: f32 = 4.0;
const CREW_LABEL_TEXT_PX: f32 = 12.0;
const CREW_NAME_TEXT_PX: f32 = theme::APP_UI_TEXT_SIZE_PX;
const CREW_UNREAD_X_PADDING_PX: f32 = 6.0;
const CREW_HAIRLINE_OPACITY: f32 = 0.80;
const CREW_DISABLED_OPACITY: f32 = 0.50;

/// The bruhs in rail order.
fn rail_rows(bruhs: &[BruhState]) -> Vec<BruhState> {
    let mut rows = bruhs.to_vec();
    rail_order(&mut rows);
    rows
}

/// The line under a bruh's name, with its next wake in local time.
fn row_status(state: &BruhState) -> String {
    let wake = state.next_wake_ms.map(local_time);
    status_line(state.status, wake.as_deref())
}

/// Compact wake time for the single-line sidebar row: time only when today
/// (e.g. "12:00 PM"), or short month + day + time otherwise ("Nov 5, 9:00 AM").
fn short_wake_time(at: bruhs_models::EpochMs) -> String {
    bruhs_time::Timestamp::from_millis(at.as_millis()).map_or_else(
        || at.to_string(),
        |time| {
            let date = time.to_local();
            let today = bruhs_time::Zoned::now().date();
            if date.date() == today {
                date.format(crate::clock_format::pattern()).to_string()
            } else {
                format!(
                    "{}, {}",
                    date.format("%b %-d"),
                    date.format(crate::clock_format::pattern())
                )
            }
        },
    )
}

/// Compact right-hand status badge/chip for a bruh row.
fn status_chip(status: BruhStatus, next_wake: Option<bruhs_models::EpochMs>) -> AnyElement {
    match status {
        BruhStatus::Working => div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_1()
            .px_1p5()
            .py(px(2.0))
            .rounded_full()
            .bg(theme::pandan_500().opacity(0.10))
            .border_1()
            .border_color(theme::pandan_500().opacity(0.20))
            .text_size(px(11.0))
            .font_family(theme::UI_SMALL_FONT_FAMILY)
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme::pandan_300())
            .child(div().size(px(6.0)).rounded_full().bg(theme::pandan_400()))
            .child("Working")
            .into_any_element(),
        BruhStatus::NeedsYou => div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_1()
            .px_1p5()
            .py(px(2.0))
            .rounded_full()
            .bg(theme::persimmon_500().opacity(0.15))
            .border_1()
            .border_color(theme::persimmon_500().opacity(0.25))
            .text_size(px(11.0))
            .font_family(theme::UI_SMALL_FONT_FAMILY)
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme::persimmon_300())
            .child(
                div()
                    .size(px(6.0))
                    .rounded_full()
                    .bg(theme::persimmon_400()),
            )
            .child("Needs you")
            .into_any_element(),
        BruhStatus::Paused => div()
            .flex_shrink_0()
            .px_1p5()
            .py(px(2.0))
            .rounded_full()
            .bg(theme::longan_800().opacity(0.8))
            .text_size(px(11.0))
            .font_family(theme::UI_SMALL_FONT_FAMILY)
            .text_color(theme::rambutan_400())
            .child("Paused")
            .into_any_element(),
        BruhStatus::Off => div()
            .flex_shrink_0()
            .text_size(px(11.0))
            .font_family(theme::UI_SMALL_FONT_FAMILY)
            .text_color(theme::rambutan_600())
            .child("Off")
            .into_any_element(),
        BruhStatus::Asleep => {
            let label = next_wake.map_or_else(|| "Asleep".to_string(), short_wake_time);
            div()
                .flex_shrink_0()
                .text_size(px(11.0))
                .font_family(theme::UI_SMALL_FONT_FAMILY)
                .text_color(theme::rambutan_500())
                .child(label)
                .into_any_element()
        }
    }
}

fn unread_text(unread: usize) -> String {
    if unread > 99 {
        "99+".into()
    } else {
        unread.to_string()
    }
}

/// What a row reads as: its name and line, then any unread count.
fn row_label(state: &BruhState) -> String {
    let line = format!("{} {}", state.name, row_status(state));
    if state.unread > 0 {
        format!("{line}, {} unread", state.unread)
    } else {
        line
    }
}

fn crew_text(text: impl Into<SharedString>) -> Div {
    div()
        .min_w_0()
        .text_size(px(CREW_LABEL_TEXT_PX))
        .font_family(theme::UI_SMALL_FONT_FAMILY)
        .text_color(theme::rambutan_500())
        .child(text.into())
}

impl Workspace {
    /// The rail between the sidebar controls and the thread list.
    pub(super) fn render_crew_rail(&self, cx: &Context<'_, Self>) -> Option<AnyElement> {
        let panel = self.reactive_automations.read(cx);
        let ready = panel.crew_ready();
        let new_title = self.new_bruh_title(cx);
        let rows = rail_rows(panel.crew());
        let any_paused = rows.iter().any(|bruh| bruh.status == BruhStatus::Paused);
        let any_awake = rows
            .iter()
            .any(|bruh| !matches!(bruh.status, BruhStatus::Paused | BruhStatus::Off));
        let header = div()
            .flex()
            .items_center()
            .gap(px(SIDEBAR_CONTROLS_GAP_PX))
            .flex_shrink_0()
            // The Crew app's own list: a heading, not a fold.
            .child(
                div()
                    .id("desktop-crew-title")
                    .debug_selector(|| "desktop-crew-title".to_string())
                    .role(Role::Heading)
                    .aria_label(CREW_TITLE)
                    .min_h(px(theme::CONTROL_PX))
                    .min_w_0()
                    .flex_1()
                    .pl(px(SIDEBAR_SECTION_LABEL_INSET_PX))
                    .py_1()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(px(CREW_LABEL_TEXT_PX))
                    .font_family(theme::UI_SMALL_FONT_FAMILY)
                    .text_color(theme::rambutan_500())
                    .child(div().flex_shrink_0().child(CREW_TITLE))
                    .child(
                        div()
                            .flex_1()
                            .h(px(1.0))
                            .bg(theme::longan_800().opacity(CREW_HAIRLINE_OPACITY)),
                    ),
            )
            // Stop all, as ⌘. stops the bruhs: it works on an older service too.
            .when(any_awake, |el| {
                el.child(on_press_view(
                    div()
                        .id("desktop-crew-stop-all")
                        .debug_selector(|| "desktop-crew-stop-all".to_string())
                        .role(Role::Button)
                        .aria_label("Stop all")
                        .tooltip(|window, cx| Tooltip::new("Stop all (⌘.)").build(window, cx))
                        .size(px(SIDEBAR_ICON_BUTTON_PX))
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_shrink_0()
                        .rounded(px(CREW_RADIUS_GRAPE_PX))
                        .border_1()
                        .border_color(gpui::transparent_black())
                        .tab_index(0)
                        .cursor_pointer()
                        .focus_visible(|el| el.border_color(theme::persimmon_400()))
                        .hover(|el| el.bg(theme::lychee_500().opacity(0.15)))
                        .child(
                            svg()
                                .path(assets::SQUARE_ICON_PATH)
                                .size(px(12.0))
                                .text_color(theme::lychee_400().opacity(0.85)),
                        ),
                    cx,
                    |this, _window, cx| this.stop_crew(cx),
                ))
            })
            .when(any_paused, |el| {
                let resume_enabled = ready && !panel.crew_busy();
                let btn = div()
                    .id("desktop-crew-resume-all")
                    .debug_selector(|| "desktop-crew-resume-all".to_string())
                    .role(Role::Button)
                    .aria_label("Resume all")
                    .tooltip(|window, cx| Tooltip::new("Resume all").build(window, cx))
                    .size(px(SIDEBAR_ICON_BUTTON_PX))
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .rounded(px(CREW_RADIUS_GRAPE_PX))
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .child(
                        svg()
                            .path(bruhs_ui::IconName::Play.path())
                            .size(px(12.0))
                            .text_color(theme::pandan_400().opacity(0.85)),
                    );
                el.child(if resume_enabled {
                    on_press_view(
                        btn.tab_index(0)
                            .cursor_pointer()
                            .focus_visible(|el| el.border_color(theme::persimmon_400()))
                            .hover(|el| el.bg(theme::pandan_500().opacity(0.15))),
                        cx,
                        |this, _window, cx| {
                            this.reactive_automations.update(cx, |panel, cx| {
                                panel.send_crew(ReactiveCommand::ResumeAll, cx);
                            });
                        },
                    )
                } else {
                    btn.opacity(CREW_DISABLED_OPACITY)
                })
            })
            .child(
                div()
                    .id("desktop-crew-new")
                    .debug_selector(|| "desktop-crew-new".to_string())
                    .role(Role::Button)
                    .aria_label(NEW_BRUH_LABEL)
                    .tooltip(move |window, cx| Tooltip::new(new_title).build(window, cx))
                    .size(px(SIDEBAR_ICON_BUTTON_PX))
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .rounded(px(CREW_RADIUS_GRAPE_PX))
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .child(
                        svg()
                            .path(assets::USER_PLUS_ICON_PATH)
                            .size(px(15.0))
                            .text_color(theme::rambutan_400()),
                    )
                    .map(|el| {
                        if ready {
                            on_press_view(
                                el.track_focus(&self.crew_new_focus)
                                    .tab_index(0)
                                    .cursor_pointer()
                                    .focus_visible(|el| el.border_color(theme::persimmon_400()))
                                    .hover(|el| el.bg(theme::fill_hover())),
                                cx,
                                |this, window, cx| this.open_create_bruh_dialog(window, cx),
                            )
                        } else {
                            el.opacity(CREW_DISABLED_OPACITY)
                        }
                    }),
            )
            .child(self.render_new_room_button(cx));
        let body = {
            let mut body = div()
                .id("desktop-crew-body")
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .gap(px(CREW_GAP_PX));
            if let Some(notice) = panel.crew_notice().filter(|_| !panel.service_updating()) {
                body = body.child(self.render_crew_notice(notice, cx));
            }
            if panel.crew_protocol().is_none() {
                if let Some(error) = panel.crew_load_error() {
                    body = body.child(self.render_crew_load_error(error.to_string(), cx));
                }
            } else if rows.is_empty() {
                body = body.child(crew_text(NO_BRUHS_YET).px(px(CREW_INNER_X_PADDING_PX)));
            }
            if let Some(message) = panel.crew_error() {
                body = body.child(
                    div()
                        .id("desktop-crew-error")
                        .role(Role::Alert)
                        .mx(px(CREW_INNER_X_PADDING_PX))
                        .text_size(px(CREW_LABEL_TEXT_PX))
                        .text_color(theme::lychee_200())
                        .child(message.to_string()),
                );
            }
            let rooms = room_rail_rows(panel.rooms(), panel.crew());
            // One scroll region for both lists, rooms under the bruhs.
            body.child(
                div()
                    .id("desktop-crew-lists")
                    .debug_selector(|| "desktop-crew-lists".to_string())
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.crew_scroll)
                    .flex()
                    .flex_col()
                    .gap(px(CREW_ROW_GAP_PX))
                    .child(
                        div()
                            .id("desktop-crew-list")
                            .debug_selector(|| "desktop-crew-list".to_string())
                            .role(Role::List)
                            .aria_label("Bruhs")
                            .flex()
                            .flex_col()
                            .gap(px(CREW_ROW_GAP_PX))
                            .children(
                                rows.iter().enumerate().map(|(index, bruh)| {
                                    self.render_crew_row(bruh, index == 0, cx)
                                }),
                            ),
                    )
                    // No empty list for a screen reader to announce.
                    .when(!rooms.is_empty(), |el| {
                        el.child(
                            div()
                                .id("desktop-crew-rooms")
                                .debug_selector(|| "desktop-crew-rooms".to_string())
                                .role(Role::List)
                                .aria_label("Rooms")
                                .flex()
                                .flex_col()
                                .gap(px(CREW_ROW_GAP_PX))
                                .children(rooms.iter().map(|row| self.render_room_row(row, cx))),
                        )
                    })
                    .vertical_scrollbar(&self.crew_scroll),
            )
        };
        Some(
            div()
                .id("desktop-crew-rail")
                .debug_selector(|| "desktop-crew-rail".to_string())
                .role(Role::Region)
                .aria_label(CREW_TITLE)
                .px(px(CREW_X_PADDING_PX))
                .pb(px(CREW_BOTTOM_PADDING_PX))
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(header)
                .child(body)
                .into_any_element(),
        )
    }

    /// The crew could not be read: what failed, why, and Retry, with the
    /// server's own words in the reason's tooltip. The rail keeps polling
    /// too, so the card clears on its own once the server answers.
    fn render_crew_load_error(&self, detail: String, cx: &Context<'_, Self>) -> Stateful<Div> {
        let panel = self.reactive_automations.read(cx);
        let reloading = panel.crew_reloading();
        let label = detail.clone();
        let (title, reason) = if panel.crew_load_offline() {
            (CREW_OFFLINE_TITLE, CREW_OFFLINE_REASON)
        } else {
            (CREW_REFUSED_TITLE, CREW_REFUSED_REASON)
        };
        let retry = div()
            .id("desktop-crew-retry")
            .debug_selector(|| "desktop-crew-retry".to_string())
            .role(Role::Button)
            .aria_label(if reloading {
                CREW_RETRYING_LABEL
            } else {
                "Retry loading the crew"
            })
            .min_h(px(theme::CONTROL_XS_PX))
            .px(px(6.0))
            .flex()
            .items_center()
            .gap_1()
            .flex_shrink_0()
            .rounded(px(CREW_RADIUS_SEED_PX))
            .border_1()
            .border_color(gpui::transparent_black())
            .text_size(px(11.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme::blueberry_300())
            .child(
                svg()
                    .path(assets::REFRESH_ICON_PATH)
                    .size(px(12.0))
                    .flex_shrink_0()
                    .text_color(theme::blueberry_300()),
            )
            .child(if reloading {
                CREW_RETRYING_LABEL
            } else {
                CREW_RETRY_LABEL
            });
        let retry: AnyElement = if reloading {
            retry.opacity(CREW_DISABLED_OPACITY).into_any_element()
        } else {
            on_press_view(
                retry
                    .tab_index(0)
                    .cursor_pointer()
                    .focus_visible(|el| el.border_color(theme::persimmon_400()))
                    .hover(|el| {
                        el.bg(theme::fill_hover())
                            .text_color(theme::blueberry_200())
                    }),
                cx,
                |this, _window, cx| {
                    this.reactive_automations
                        .update(cx, |panel, cx| panel.reload_crew(cx));
                },
            )
            .into_any_element()
        };
        div()
            .id("desktop-crew-load-error")
            .debug_selector(|| "desktop-crew-load-error".to_string())
            .role(Role::Alert)
            .aria_label(format!("{title}. {reason} {label}"))
            .mr(px(CREW_CARD_RIGHT_INSET_PX))
            .px(px(SIDEBAR_CARD_X_PADDING_PX))
            .py_1()
            .rounded(px(CREW_RADIUS_GRAPE_PX))
            .bg(theme::lychee_500().opacity(0.08))
            .border_1()
            .border_color(theme::lychee_500().opacity(0.22))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .text_size(px(CREW_LABEL_TEXT_PX))
            .font_family(theme::UI_SMALL_FONT_FAMILY)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_1p5()
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .child(
                                svg()
                                    .path(assets::ALERT_TRIANGLE_ICON_PATH)
                                    .size(px(13.0))
                                    .flex_shrink_0()
                                    .text_color(theme::lychee_400()),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme::lychee_200())
                                    .child(title),
                            ),
                    )
                    .child(retry),
            )
            .child(
                // The server's own words sit behind the reason, for when
                // the plain sentence is not enough.
                div()
                    .id("desktop-crew-load-error-reason")
                    .debug_selector(|| "desktop-crew-load-error-reason".to_string())
                    .pl(px(13.0 + 6.0))
                    .text_size(px(11.0))
                    .text_color(theme::rambutan_400())
                    .tooltip(move |window, cx| Tooltip::new(detail.clone()).build(window, cx))
                    .child(reason),
            )
    }

    /// Compact single-line older-service strip with inline Update or Fix drawer.
    fn render_crew_notice(&self, notice: ServiceNotice, cx: &Context<'_, Self>) -> Div {
        let panel = self.reactive_automations.read(cx);
        let can_update = panel.can_update_service();
        let expanded = !can_update && self.crew_notice_expanded;
        let msg = notice.message();
        let action: AnyElement = if can_update {
            on_press_view(
                div()
                    .id("desktop-crew-update-service")
                    .debug_selector(|| "desktop-crew-update-service".to_string())
                    .role(Role::Button)
                    .aria_label("Update service")
                    .px(px(5.0))
                    .py(px(1.0))
                    .rounded(px(CREW_RADIUS_SEED_PX))
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .focus_visible(|el| el.border_color(theme::persimmon_400()))
                    .bg(theme::durian_500().opacity(0.20))
                    .hover(|el| el.bg(theme::durian_500().opacity(0.30)))
                    .text_size(px(11.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme::durian_100())
                    .tab_index(0)
                    .cursor_pointer()
                    .child("Update"),
                cx,
                |this, _window, cx| {
                    this.reactive_automations
                        .update(cx, |panel, cx| panel.update_service(cx));
                },
            )
            .into_any_element()
        } else {
            on_press_view(
                div()
                    .id("desktop-crew-notice-toggle")
                    .role(Role::Button)
                    .aria_label("Fix: service update steps")
                    .aria_expanded(expanded)
                    .flex()
                    .items_center()
                    .gap(px(2.0))
                    .px(px(5.0))
                    .py(px(1.0))
                    .rounded(px(CREW_RADIUS_SEED_PX))
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .focus_visible(|el| el.border_color(theme::persimmon_400()))
                    .hover(|el| el.bg(theme::durian_500().opacity(0.15)))
                    .text_size(px(11.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme::durian_300())
                    .tab_index(0)
                    .cursor_pointer()
                    .child("Fix")
                    .child(
                        svg()
                            .path(assets::CHEVRON_DOWN_ICON_PATH)
                            .size(px(12.0))
                            .text_color(theme::durian_300())
                            .when(expanded, |el| {
                                el.with_transformation(Transformation::rotate(Radians(
                                    std::f32::consts::PI,
                                )))
                            }),
                    ),
                cx,
                |this, _window, cx| {
                    this.crew_notice_expanded = !this.crew_notice_expanded;
                    cx.notify();
                },
            )
            .into_any_element()
        };
        div()
            .debug_selector(|| "desktop-crew-notice".to_string())
            .mr(px(CREW_CARD_RIGHT_INSET_PX))
            .px(px(SIDEBAR_CARD_X_PADDING_PX))
            .py_1()
            .rounded(px(CREW_RADIUS_GRAPE_PX))
            .bg(theme::durian_500().opacity(0.10))
            .border_1()
            .border_color(theme::durian_500().opacity(0.25))
            .flex()
            .flex_col()
            .gap_1p5()
            .text_size(px(CREW_LABEL_TEXT_PX))
            .font_family(theme::UI_SMALL_FONT_FAMILY)
            .text_color(theme::durian_200())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_1p5()
                    .child(
                        div()
                            .id("desktop-crew-notice-label")
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .tooltip(move |window, cx| Tooltip::new(msg).build(window, cx))
                            .child(
                                svg()
                                    .path(assets::ALERT_TRIANGLE_ICON_PATH)
                                    .size(px(13.0))
                                    .flex_shrink_0()
                                    .text_color(theme::durian_400()),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child("Service outdated"),
                            ),
                    )
                    .child(action),
            )
            .when(expanded, |el| {
                el.child(
                    div()
                        .pt_1p5()
                        .border_t_1()
                        .border_color(theme::durian_500().opacity(0.20))
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .text_size(px(11.0))
                        .text_color(theme::rambutan_300())
                        .child(msg)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_1()
                                .px_2()
                                .py_1()
                                .rounded(px(CREW_RADIUS_SEED_PX))
                                .bg(theme::longan_950().opacity(0.70))
                                .border_1()
                                .border_color(theme::longan_800())
                                .child(
                                    div()
                                        .min_w_0()
                                        .flex_1()
                                        .truncate()
                                        .font_family(theme::CODE_FONT_FAMILY)
                                        .text_size(px(11.0))
                                        .text_color(theme::rambutan_200())
                                        .child(SERVICE_INSTALL_CMD),
                                )
                                .child(on_press_view(
                                    div()
                                        .id("desktop-crew-copy-service-cmd")
                                        .role(Role::Button)
                                        .aria_label("Copy command")
                                        .tooltip(|window, cx| {
                                            Tooltip::new("Copy command").build(window, cx)
                                        })
                                        .size(px(20.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .flex_shrink_0()
                                        .rounded(px(CREW_RADIUS_SEED_PX))
                                        .border_1()
                                        .border_color(gpui::transparent_black())
                                        .focus_visible(|el| el.border_color(theme::persimmon_400()))
                                        .hover(|el| el.bg(theme::fill_hover()))
                                        .tab_index(0)
                                        .cursor_pointer()
                                        .child(
                                            svg()
                                                .path(assets::COPY_ICON_PATH)
                                                .size(px(12.0))
                                                .text_color(theme::rambutan_400()),
                                        ),
                                    cx,
                                    |_, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            SERVICE_INSTALL_CMD.to_string(),
                                        ));
                                    },
                                )),
                        ),
                )
            })
            .when_some(panel.service_update_error(), |el, error| {
                el.child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme::lychee_200())
                        .child(error.to_string()),
                )
            })
    }

    fn render_crew_row(&self, bruh: &BruhState, first: bool, cx: &Context<'_, Self>) -> AnyElement {
        let agent_id = bruh.agent_id.clone();
        let current = matches!(
            &self.active_view,
            AppView::Bruh { agent_id: open } if *open == agent_id
        );
        let selector = format!("desktop-crew-row-{agent_id}");
        let tooltip_label = format!("{} — {}", bruh.name, row_status(bruh));
        on_press_view(
            div()
                // Keyed by the bruh, so focus stays on it when the rail
                // re-sorts.
                .id(SharedString::from(selector.clone()))
                .debug_selector(move || selector)
                .role(Role::Button)
                .aria_label(row_label(bruh))
                .tooltip(move |window, cx| Tooltip::new(tooltip_label.clone()).build(window, cx))
                .when(first, |el| el.track_focus(&self.crew_row_focus))
                .tab_index(0)
                .w_full()
                .min_h(px(theme::CONTROL_PX))
                .min_w_0()
                .px(px(CREW_ROW_X_PADDING_PX))
                .py(px(CREW_ROW_Y_PADDING_PX))
                .flex()
                .items_center()
                .gap_2()
                .cursor_pointer()
                .rounded(px(CREW_RADIUS_GRAPE_PX))
                .border(px(CREW_ROW_BORDER_PX))
                .border_color(gpui::transparent_black())
                .focus_visible(|el| el.border_color(theme::persimmon_400()))
                .map(|el| {
                    if current {
                        el.bg(theme::selection())
                    } else {
                        el.hover(|el| el.bg(theme::fill_hover()))
                    }
                })
                .child(bruh_face(
                    SharedString::from(format!("crew-{agent_id}")),
                    RAIL_FACE_PX,
                    bruh.look.clone(),
                    bruh.status,
                    cx,
                ))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .truncate()
                        .text_size(px(CREW_NAME_TEXT_PX))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme::rambutan_100())
                        .child(bruh.name.clone()),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .child(status_chip(bruh.status, bruh.next_wake_ms))
                        .when(bruh.unread > 0, |el| {
                            el.child(
                                div()
                                    .flex_shrink_0()
                                    .px(px(CREW_UNREAD_X_PADDING_PX))
                                    .rounded_full()
                                    .bg(theme::blueberry_400())
                                    .text_size(px(CREW_LABEL_TEXT_PX))
                                    .font_family(theme::UI_SMALL_FONT_FAMILY)
                                    .text_color(theme::longan_950())
                                    .child(unread_text(bruh.unread)),
                            )
                        }),
                ),
            cx,
            move |this, window, cx| {
                this.activate_sidebar_view(
                    AppView::Bruh {
                        agent_id: agent_id.clone(),
                    },
                    window,
                    cx,
                );
            },
        )
        .into_any_element()
    }

    /// Why New room is off, or `None` when it works: read from the serving
    /// service, whose frames bring the crew and its version together.
    /// New bruh's tooltip: why it is off, as the web's title says, or its
    /// name.
    pub(super) fn new_bruh_title(&self, cx: &App) -> &'static str {
        self.reactive_automations
            .read(cx)
            .crew_reason()
            .unwrap_or(NEW_BRUH_LABEL)
    }

    pub(super) fn new_room_block(&self, cx: &App) -> Option<&'static str> {
        let panel = self.reactive_automations.read(cx);
        new_room_block(panel.crew_protocol(), panel.crew().len())
    }

    /// The rail's New room, beside New bruh, titled with why it is off.
    fn render_new_room_button(&self, cx: &Context<'_, Self>) -> Stateful<Div> {
        let block = self.new_room_block(cx);
        let title = block.unwrap_or(NEW_ROOM);
        div()
            .id("desktop-crew-new-room")
            .debug_selector(|| "desktop-crew-new-room".to_string())
            .role(Role::Button)
            .aria_label(NEW_ROOM)
            .size(px(SIDEBAR_ICON_BUTTON_PX))
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .rounded(px(CREW_RADIUS_GRAPE_PX))
            .border_1()
            .border_color(gpui::transparent_black())
            .tooltip(move |window, cx| Tooltip::new(title).build(window, cx))
            .child(
                svg()
                    .path(assets::PLUS_ICON_PATH)
                    .size(px(theme::ICON_PX))
                    .text_color(theme::rambutan_400()),
            )
            .map(|el| {
                if block.is_none() {
                    on_press_view(
                        el.tab_index(0)
                            .cursor_pointer()
                            .focus_visible(|el| el.border_color(theme::persimmon_400()))
                            .hover(|el| el.bg(theme::fill_hover())),
                        cx,
                        |this, window, cx| this.open_room_dialog(None, window, cx),
                    )
                } else {
                    el.opacity(CREW_DISABLED_OPACITY)
                }
            })
    }

    /// One room's row: the room icon in a face's width, its name and who is
    /// working or who is in it.
    fn render_room_row(&self, row: &RoomRailRow, cx: &Context<'_, Self>) -> AnyElement {
        let room_id = row.id.clone();
        let current = matches!(
            &self.active_view,
            AppView::Room { room_id: open } if *open == room_id
        );
        let selector = format!("desktop-crew-room-{room_id}");
        let icon_selector = format!("desktop-crew-room-icon-{room_id}");
        on_press_view(
            div()
                // Keyed by the room, so focus stays on it when the rail re-sorts.
                .id(SharedString::from(selector.clone()))
                .debug_selector(move || selector)
                .role(Role::Button)
                .aria_label(format!("{} {}", row.name, row.line))
                .tab_index(0)
                .w_full()
                .min_h(px(theme::CONTROL_PX))
                .min_w_0()
                .px(px(CREW_ROW_X_PADDING_PX))
                .py(px(CREW_ROW_Y_PADDING_PX))
                .flex()
                .items_center()
                .gap_2()
                .cursor_pointer()
                .rounded(px(CREW_RADIUS_GRAPE_PX))
                .border(px(CREW_ROW_BORDER_PX))
                .border_color(gpui::transparent_black())
                .focus_visible(|el| el.border_color(theme::persimmon_400()))
                .map(|el| {
                    if current {
                        el.bg(theme::selection())
                    } else {
                        el.hover(|el| el.bg(theme::fill_hover()))
                    }
                })
                .child(
                    // As wide as a bruh's face, so room and bruh names line up.
                    div()
                        .debug_selector(move || icon_selector)
                        .size(px(RAIL_FACE_PX))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            svg()
                                .path(assets::USERS_ICON_PATH)
                                .size(px(15.0))
                                .text_color(theme::rambutan_400()),
                        ),
                )
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .truncate()
                        .text_size(px(CREW_NAME_TEXT_PX))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme::rambutan_100())
                        .child(row.name.clone()),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .max_w(px(92.0))
                        .truncate()
                        .text_size(px(11.0))
                        .font_family(theme::UI_SMALL_FONT_FAMILY)
                        .text_color(theme::rambutan_500())
                        .child(row.line.clone()),
                ),
            cx,
            move |this, window, cx| {
                this.activate_sidebar_view(
                    AppView::Room {
                        room_id: room_id.clone(),
                    },
                    window,
                    cx,
                );
            },
        )
        .into_any_element()
    }

    /// ⌘⇧B: switch to the Crew app and focus its first bruh, or the
    /// New bruh button when there is none.
    pub(super) fn focus_crew(
        &mut self,
        _: &FocusCrew,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.sidebar_mode() == super::sidebar_ui::SidebarMode::Crew {
            self.focus_crew_target(window, cx);
            return;
        }
        self.open_crew_app(window, cx);
        // The rows draw next frame; focus them once they have.
        cx.defer_in(window, |this, window, cx| {
            this.focus_crew_target(window, cx)
        });
    }

    fn focus_crew_target(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.reactive_automations.read(cx).crew().is_empty() {
            self.crew_new_focus.focus(window, cx);
        } else {
            self.crew_row_focus.focus(window, cx);
        }
    }

    /// ⌘.: stop the thread on screen as its Interrupt does, then every bruh.
    pub(super) fn stop_all(
        &mut self,
        _: &StopAll,
        _window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(chat) = self.active_thread().map(|thread| thread.chat.clone()) {
            chat.update(cx, |chat, cx| chat.stop_streaming(cx));
        }
        self.stop_crew(cx);
    }

    /// Stop every bruh, then say how it went.
    fn stop_crew(&mut self, cx: &mut Context<'_, Self>) {
        let stopping = self
            .reactive_automations
            .update(cx, |panel, cx| panel.stop_all_crew(cx));
        // The notice waits for the sends, so it never claims a failed stop.
        let hub = self.meetings_hub.clone();
        cx.spawn(async move |_, cx| {
            let outcome = stopping.await;
            hub.update(cx, |hub, cx| match outcome {
                Ok(message) => hub.show_notice(message, false, cx),
                Err(error) => hub.show_notice(error, true, cx),
            });
        })
        .detach();
    }

    /// The Crew app: the first bruh's page, or the page that makes one when
    /// there is none yet.
    pub(super) fn open_crew_app(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let first = rail_rows(self.reactive_automations.read(cx).crew())
            .into_iter()
            .next();
        match first {
            Some(bruh) => self.activate_sidebar_view(
                AppView::Bruh {
                    agent_id: bruh.agent_id,
                },
                window,
                cx,
            ),
            None => {
                self.active_view = AppView::Crew;
                self.compact_sidebar_open = false;
                self.close_transient_surfaces();
                self.persist_and_notify(cx);
            }
        }
    }

    /// The Crew app with no bruh or room open: what the crew is, and the two
    /// ways to start one.
    pub(super) fn render_crew_page(&self, cx: &Context<'_, Self>) -> Div {
        let ready = self.reactive_automations.read(cx).crew_ready();
        let new_room_block = self.new_room_block(cx);
        let action = |id: &'static str, label: &'static str, enabled: bool| {
            crate::views::web_button::web_button(
                id,
                crate::views::web_button::WebButtonVariant::Outline,
                crate::views::web_button::WebButtonSize::Default,
                crate::views::web_button::ButtonState::disabled_if(!enabled),
            )
            .debug_selector(move || id.to_string())
            .aria_label(label)
            .child(label)
        };
        div()
            .flex_1()
            .h_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .child(self.in_top_bar(crate::views::page_header::page_header(CREW_TITLE, None)))
            .child(
                div()
                    .id("desktop-crew-page")
                    .debug_selector(|| "desktop-crew-page".to_string())
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        bruhs_ui::empty_state::EmptyState::new()
                            .child(bruhs_ui::empty_state::empty_state_heading(
                                CREW_PAGE_HEADING,
                            ))
                            .child(bruhs_ui::empty_state::empty_state_description(
                                CREW_PAGE_DESCRIPTION,
                            ))
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .child(on_press_view(
                                        action("desktop-crew-page-new-bruh", NEW_BRUH_LABEL, ready),
                                        cx,
                                        |this, window, cx| this.open_create_bruh_dialog(window, cx),
                                    ))
                                    .child(on_press_view(
                                        action(
                                            "desktop-crew-page-new-room",
                                            "New room",
                                            new_room_block.is_none(),
                                        ),
                                        cx,
                                        |this, window, cx| this.open_room_dialog(None, window, cx),
                                    )),
                            ),
                    ),
            )
    }

    /// The rail's New bruh: a blank dialog, once the service speaks crew.
    pub(super) fn open_create_bruh_dialog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.reactive_automations.read(cx).crew_ready() {
            return;
        }
        let roles = self.roles.resolved("");
        self.reactive_automations
            .update(cx, |panel, cx| panel.open_create_bruh(roles, window, cx));
        self.open_overlay(Overlay::CreateBruh);
        self.focus_first_modal_tab_stop(window, cx);
        cx.notify();
    }

    /// Move in's **Make this bruh** (or By prompt's **Make a bruh** with an
    /// answer): the New bruh dialog on the import's name and job, its
    /// memory waiting to be proposed once the bruh exists (F28). Opening it
    /// closes Move in.
    pub(super) fn open_create_bruh_from_import_dialog(
        &mut self,
        prefill: bruhs_models::imports::ImportPrefill,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.reactive_automations.read(cx).crew_ready() {
            return;
        }
        let roles = self.roles.resolved("");
        self.reactive_automations.update(cx, |panel, cx| {
            panel.open_create_bruh_from_import(roles, prefill, window, cx);
        });
        self.open_overlay(Overlay::CreateBruh);
        self.focus_first_modal_tab_stop(window, cx);
        cx.notify();
    }

    /// The New bruh dialog: the panel's fields in the shared modal shell.
    pub(super) fn render_create_bruh(
        &self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let (fields, disabled) = self.reactive_automations.update(cx, |panel, cx| {
            (panel.render_create_bruh(cx), panel.create_bruh_disabled())
        });
        let cancel = on_press_view(
            web_button(
                "desktop-create-bruh-cancel",
                WebButtonVariant::Ghost,
                WebButtonSize::Small,
                ButtonState::Enabled,
            )
            .debug_selector(|| "desktop-create-bruh-cancel".to_string())
            .aria_label("Cancel")
            .role(Role::Button)
            .tab_index(0)
            .focus_visible(|el| el.border_color(theme::persimmon_400()))
            .child("Cancel"),
            cx,
            |this, _window, cx| {
                this.close_transient_surfaces();
                cx.notify();
            },
        );
        let create = web_button(
            "desktop-create-bruh-submit",
            WebButtonVariant::Primary,
            WebButtonSize::Small,
            ButtonState::disabled_if(disabled),
        )
        .debug_selector(|| "desktop-create-bruh-submit".to_string())
        .aria_label("Create")
        .role(Role::Button)
        .child("Create");
        let create = if disabled {
            create
        } else {
            on_press_view(
                create
                    .tab_index(0)
                    .focus_visible(|el| el.border_color(theme::persimmon_400())),
                cx,
                |this, _window, cx| {
                    this.reactive_automations
                        .update(cx, |panel, cx| panel.submit_create_bruh(cx));
                },
            )
        };
        let footer = div()
            .pt_3()
            .flex()
            .justify_end()
            .gap_2()
            .child(cancel)
            .child(create);
        self.render_modal_shell_sized(
            NEW_BRUH_LABEL,
            fields.unwrap_or_else(div),
            Some(footer),
            DESKTOP_DIALOG_2XL_WIDTH_PX,
            window,
            cx,
        )
    }

    /// A dialog closed by Escape, the backdrop or another surface forgets its
    /// bruh, so a late answer never opens it.
    pub(super) fn sync_create_bruh(&mut self, cx: &mut Context<'_, Self>) {
        if !matches!(self.overlay, Some(Overlay::CreateBruh))
            && self.reactive_automations.read(cx).create_bruh_open()
        {
            self.reactive_automations
                .update(cx, |panel, cx| panel.close_create_bruh(cx));
        }
    }

    /// The service made the dialog's bruh: open its page.
    pub(super) fn open_created_bruh(
        &mut self,
        agent_id: String,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.activate_sidebar_view(AppView::Bruh { agent_id }, window, cx);
    }
}

#[cfg(test)]
mod tests;
