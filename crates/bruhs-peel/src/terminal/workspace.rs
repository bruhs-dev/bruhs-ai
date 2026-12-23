use super::*;
use bruhs_models::{
    logic::context_chip::{insert_chip, ChipKind},
    num::ToIntSaturating,
};
use peel::{DividerEvent, Rgb};

const MIN: u16 = 120;
const MAX: u16 = 800;
const DEFAULT: u16 = 300;

#[derive(Clone)]
pub(crate) enum Change {
    Resize(DividerEvent),
    Nudge(i16),
    Jump(f64),
    Move,
    Cite(std::ops::Range<usize>),
}

pub(super) fn action(change: Change) -> Action {
    Action::Terminal(Event::Workspace(change))
}

impl Status {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Starting => "Starting…",
            Self::Ended => "Session ended",
            Self::Live => "Live",
        }
    }
}

#[derive(Default)]
pub(super) struct Height {
    preferred: Option<u16>,
    drag: Option<Drag>,
    hovered: bool,
}

struct Drag {
    origin: i32,
    start: u16,
    pending: u16,
}

fn cap(bounds: Rect) -> u16 {
    (bounds.height - 260.)
        .clamp(f64::from(MIN), f64::from(MAX))
        .to_u16_saturating()
}

impl Height {
    pub(super) fn visible(&self, bounds: Rect) -> u16 {
        self.drag
            .as_ref()
            .map(|d| d.pending)
            .or(self.preferred)
            .unwrap_or(DEFAULT)
            .min(cap(bounds))
    }
    fn resize(&mut self, change: Change, bounds: Rect) -> Option<u16> {
        let before = self.visible(bounds);
        let max = cap(bounds);
        let next = match change {
            Change::Resize(DividerEvent::Hover(inside)) => {
                self.hovered = inside;
                return None;
            }
            Change::Resize(DividerEvent::Press(origin)) => {
                self.drag = Some(Drag {
                    origin,
                    start: before,
                    pending: before,
                });
                return None;
            }
            Change::Resize(DividerEvent::Move(y)) => {
                let drag = self.drag.as_mut()?;
                let pending = i64::from(drag.start) + i64::from(drag.origin) - i64::from(y);
                drag.pending = u16::try_from(pending.clamp(i64::from(MIN), i64::from(max))).ok()?;
                return None;
            }
            Change::Resize(DividerEvent::Cancel) => {
                self.drag = None;
                self.hovered = false;
                return None;
            }
            Change::Resize(DividerEvent::Release) => {
                let drag = self.drag.take()?;
                if drag.start == drag.pending {
                    return None;
                }
                drag.pending
            }
            Change::Nudge(step) => {
                let next = before.saturating_add_signed(step).clamp(MIN, max);
                if next == before {
                    return None;
                }
                self.drag = None;
                next
            }
            _ => return None,
        };
        self.preferred = Some(next);
        Some(next)
    }

    pub(super) fn edge(&self, enabled: bool, color: Rgb) -> View<Action> {
        #[cfg(target_os = "macos")]
        if enabled {
            let palette = appearance::prose().palette;
            let fill = if self.drag.is_some() {
                Rgb::from_hex(palette.accent[3])
            } else if self.hovered {
                Rgb::from_hex(palette.surface[3])
            } else {
                color
            };
            return peel::horizontal_divider(
                "terminal-resize",
                "Resize terminal drawer",
                |event| action(Change::Resize(event)),
            )
            .background(fill);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = enabled;
        spacer().height(1).background(color)
    }
}

pub(super) fn cite_button() -> View<Action> {
    button("terminal-cite", "Cite", action(Change::Cite(0..0)))
        .control_style(appearance::frameless("Cite selection in composer"))
        .on_editor_selection("terminal", |range| action(Change::Cite(range)))
        .width(44)
        .height(24)
}

impl Drawer {
    pub(crate) fn restore_height(&mut self, height: Option<f64>) {
        self.drawer.preferred = height.filter(|h| h.is_finite()).map(|h| {
            h.round()
                .clamp(f64::from(MIN), f64::from(MAX))
                .to_u16_saturating()
        });
    }
    pub(crate) fn preferred_height(&self) -> Option<u16> {
        self.drawer.preferred
    }

    pub(crate) fn cancel_resize_if_covered(&mut self, covered: bool) {
        if covered {
            self.drawer
                .resize(Change::Resize(DividerEvent::Cancel), Rect::default());
        }
    }

    pub(super) fn workspace_actions(
        &self,
        header: &mut Vec<View<Action>>,
        bounds: Rect,
        width: f64,
    ) {
        if !self.side && width >= 520. {
            let current = self.drawer.visible(bounds);
            for (id, title, description, step, enabled) in [
                (
                    "terminal-smaller",
                    if width >= 800. { "Shorter" } else { "−" },
                    "Reduce terminal height",
                    -48,
                    current > MIN,
                ),
                (
                    "terminal-taller",
                    if width >= 800. { "Taller" } else { "+" },
                    "Increase terminal height",
                    48,
                    current < cap(bounds),
                ),
            ] {
                header.push(
                    button(id, title, action(Change::Nudge(step)))
                        .control_style(appearance::frameless(format!(
                            "{description}, currently {current} points"
                        )))
                        .width(if width >= 800. { 74 } else { 26 })
                        .height(24)
                        .enabled(enabled),
                );
            }
        }
        if self.movable {
            let (label, icon) = if self.side {
                ("Move terminal to bottom", icons::PANEL_BOTTOM)
            } else {
                ("Move terminal to right panel", icons::PANEL_RIGHT)
            };
            header.push(
                button("terminal-move", label, action(Change::Move))
                    .icon(appearance::icon(icon, "").bytes)
                    .width(28)
                    .height(24),
            );
        }
    }
}

impl Sidebar {
    pub(super) fn terminal_workspace(&mut self, change: Change, cx: &mut Context<Action>) {
        if !self.terminal.available() {
            return;
        }
        let standalone = self.dock.page == dock::Page::Terminal;
        if !standalone && (!self.terminal.open || self.dock.page != dock::Page::Chat) {
            return;
        }
        match change {
            Change::Jump(position) => {
                let Some(tab) = self.terminal.tabs.get(self.terminal.active) else {
                    return;
                };
                let Some((history, offset)) = tab.shell.borrow().scrollback() else {
                    return;
                };
                let target = (position / 17.)
                    .round()
                    .clamp(0., f64::from(history))
                    .to_u16_saturating();
                let delta = i32::from(history) - i32::from(offset) - i32::from(target);
                if delta != 0 {
                    self.terminal_event(Event::Scroll(delta), cx);
                }
            }
            Change::Move if !standalone && self.panel.available() => {
                if self.panel.side_terminal() {
                    self.close_panel(cx);
                    self.terminal.open = true;
                } else {
                    self.move_terminal_to_side(cx);
                }
                cx.focus(if self.terminal.tabs.is_empty() {
                    "terminal-new"
                } else {
                    "terminal"
                });
            }
            Change::Cite(range) => {
                let Some(tab) = self.terminal.tabs.get(self.terminal.active) else {
                    return;
                };
                let (title, text) = {
                    let shell = tab.shell.borrow();
                    (shell.title(), shell.screen().text())
                };
                let Some(excerpt) = text.get(range).filter(|v| !v.trim().is_empty()) else {
                    return;
                };
                if standalone {
                    self.dock.page = dock::Page::Chat;
                    self.compact_detail = true;
                }
                if self.panel.overlay && self.panel.side_terminal() {
                    self.close_panel(cx);
                }
                self.close_mentions(cx);
                let thread = self.threads.get_mut(&self.current).expect("current thread");
                let (draft, caret, chips) = insert_chip(
                    &thread.draft,
                    &thread.chips,
                    thread.draft.len(),
                    Uuid::new_v4().to_string(),
                    ChipKind::Terminal {
                        label: format!("Terminal excerpt, {title}"),
                        excerpt: excerpt.to_owned(),
                    },
                );
                thread.draft = draft;
                thread.chips = chips;
                self.slash_edited();
                self.schedule_checkpoint(cx, false);
                cx.focus_at("draft", caret);
            }
            Change::Nudge(_) | Change::Resize(_) if !standalone && !self.panel.side_terminal() => {
                if let Some(next) = self.terminal.drawer.resize(change, self.panel.bounds) {
                    if let Some(copy) = &mut self.workspace_copy {
                        copy.save_terminal_height(next, cx);
                    }
                    self.schedule_checkpoint(cx, false);
                }
            }
            _ => {}
        }
    }
}
