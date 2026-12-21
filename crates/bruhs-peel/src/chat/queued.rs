use super::{Action, Conversation, Live, Sidebar, Thread};
use bruhs_models::logic::{context_chip::ContextChip, follow_up::QueueEdit};
use peel::{button, list_box, row, Context, Item, Key, RowButton, RowCommand, Rows, View};
use std::{collections::HashMap, mem};

const EARLIER: Key = "queued-earlier";
const LATER: Key = "queued-later";
const EDIT: Key = "queued-edit";
const REMOVE: Key = "queued-remove";
const SAVE: Key = "queued-save";
const CANCEL: Key = "queued-cancel";
const BUTTON: u16 = 24;
const ROW: u16 = BUTTON + 12;
const COMPACT_ROW: u16 = 44;
const MAX_ROWS: usize = 3;
const COMPACT_MAX: usize = 2;
const ARROW_DOWN: &[u8] = br#"<svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" xmlns="http://www.w3.org/2000/svg"><path d="M12 5v14"/><path d="m19 12-7 7-7-7"/></svg>"#;

#[derive(Clone)]
pub(crate) enum Command {
    Edit(u64),
    Cancel,
    Row(u64, Key),
}

#[derive(Default)]
pub(super) struct Panel {
    keys: HashMap<String, u64>,
    rows: Rows,
    compact_rows: Option<Box<Rows>>,
    edit: Option<QueueEdit>,
    prior_chips: Vec<ContextChip>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct SavedEdit {
    pub id: String,
    pub prior_draft: String,
    pub prior_chips: Vec<ContextChip>,
}

impl Conversation {
    pub(super) fn saved_edit(&self) -> Option<SavedEdit> {
        self.panel.edit.as_ref().map(|edit| SavedEdit {
            id: edit.id.clone(),
            prior_draft: edit.prior_draft.clone(),
            prior_chips: self.panel.prior_chips.clone(),
        })
    }

    pub(super) fn restore_rows(&mut self, id: &str, edit: Option<SavedEdit>, last: &mut u64) {
        for row in self.queue.for_thread(id) {
            *last += 1;
            self.panel.keys.insert(row.id, *last);
        }
        if let Some(edit) = edit {
            self.panel.prior_chips = edit.prior_chips;
            self.panel.edit = Some(QueueEdit {
                id: edit.id,
                prior_draft: edit.prior_draft,
            });
        }
        self.refresh_queue(id);
    }
    pub(super) fn editing(&self) -> bool {
        self.panel.edit.is_some()
    }

    pub(super) fn add_row(&mut self, thread_id: &str, id: String, key: u64) {
        self.panel.keys.insert(id, key);
        self.refresh_queue(thread_id);
    }

    fn refresh_queue(&mut self, thread_id: &str) {
        let prompts = self.queue.for_thread(thread_id);
        let command = |key, label: &'static str| RowCommand {
            key,
            label: label.into(),
        };
        let earlier = command(EARLIER, "Move queued message earlier");
        let later = command(LATER, "Move queued message later");
        let idle: std::sync::Arc<[RowCommand]> = std::sync::Arc::new([
            earlier.clone(),
            later.clone(),
            command(EDIT, "Edit queued message"),
            command(REMOVE, "Remove queued message"),
        ]);
        let editing: std::sync::Arc<[RowCommand]> = std::sync::Arc::new([
            earlier,
            later,
            command(SAVE, "Save queued message"),
            command(CANCEL, "Cancel editing queued message"),
        ]);
        let icon = |path| crate::appearance::icon(path, "").bytes;
        let buttons = [
            (EARLIER, icon(bruhs_ui::icons::ARROW_UP)),
            (LATER, ARROW_DOWN),
            (EDIT, icon(bruhs_ui::icons::PENCIL)),
            (SAVE, icon(bruhs_ui::icons::CHECK)),
            (REMOVE, icon(bruhs_ui::icons::CLOSE)),
            (CANCEL, icon(bruhs_ui::icons::CLOSE)),
        ]
        .map(|(key, icon)| RowButton {
            key,
            width: BUTTON,
            icon: Some(icon),
        });
        let edited = self.panel.edit.as_ref().map(|edit| edit.id.as_str());
        let rows = Rows::with_buttons(
            prompts.into_iter().map(|prompt| {
                let mut disabled = Vec::new();
                if !self.queue.can_nudge(&prompt.id, true) {
                    disabled.push(EARLIER);
                }
                if !self.queue.can_nudge(&prompt.id, false) {
                    disabled.push(LATER);
                }
                let commands = if edited == Some(prompt.id.as_str()) {
                    editing.clone()
                } else {
                    idle.clone()
                };
                Item::new(
                    self.panel.keys[&prompt.id],
                    prompt.text.replace(['\r', '\n'], " "),
                )
                .leading("Queued")
                .context_menu(commands)
                .disable_commands(disabled)
            }),
            buttons,
        )
        .expect("unique prompt keys")
        .with_leading_buttons(2);
        if rows.items().is_empty() {
            self.panel.compact_rows = None;
            self.panel.rows = rows;
        } else {
            self.panel.compact_rows = Some(Box::new(prompt_rows(
                rows.clone(),
                COMPACT_ROW,
                COMPACT_MAX,
            )));
            self.panel.rows = prompt_rows(rows, ROW, MAX_ROWS);
        }
    }

    fn row_id(&self, thread_id: &str, key: u64) -> Option<String> {
        let index = self.panel.rows.position(key)?;
        Some(self.queue.for_thread(thread_id).into_iter().nth(index)?.id)
    }

    fn finish_edit(&mut self, thread: &mut Thread, removed: bool) {
        let Some(edit) = self.panel.edit.take() else {
            return;
        };
        let chips = mem::take(&mut self.panel.prior_chips);
        if !removed || !edit.prior_draft.is_empty() {
            thread.draft = edit.prior_draft;
            thread.chips = chips;
        }
    }

    pub(super) fn row_left(&mut self, thread_id: &str, thread: &mut Thread, id: &str) {
        self.panel.keys.remove(id);
        if self.panel.edit.as_ref().is_some_and(|edit| edit.id == id) {
            self.finish_edit(thread, true);
        }
        if self.queue.is_empty() {
            self.held = false;
        }
        self.refresh_queue(thread_id);
    }

    pub(super) fn save_edit(&mut self, thread_id: &str, thread: &mut Thread) {
        let Some(edit) = self.panel.edit.as_ref() else {
            return;
        };
        if self
            .queue
            .set_body(&edit.id, &thread.draft, thread.chips.clone())
        {
            self.finish_edit(thread, false);
            self.refresh_queue(thread_id);
        }
    }

    pub(super) fn edit_latest(&mut self, thread_id: &str, thread: &mut Thread) {
        if let Some(key) = self.panel.rows.items().last().map(|item| item.id) {
            self.edit_row(thread_id, thread, key);
        }
    }

    fn edit_row(&mut self, thread_id: &str, thread: &mut Thread, key: u64) {
        let Some(index) = self.panel.rows.position(key) else {
            return;
        };
        let Some(item) = self.queue.for_thread(thread_id).into_iter().nth(index) else {
            return;
        };
        if self
            .panel
            .edit
            .as_ref()
            .is_some_and(|edit| edit.id == item.id)
        {
            return;
        }
        self.finish_edit(thread, false);
        self.panel.edit = Some(QueueEdit {
            id: item.id,
            prior_draft: mem::replace(&mut thread.draft, item.text),
        });
        self.panel.prior_chips = mem::replace(&mut thread.chips, item.chips);
        self.refresh_queue(thread_id);
    }
}

fn prompt_rows(rows: Rows, pitch: u16, capacity: usize) -> Rows {
    use crate::appearance;
    use bruhs_ui::controls::Controls;
    use peel::{label, ControlStyle, Rgb, SelectionStyle, TextStyle};

    let palette = appearance::prose().palette;
    let surface = queue_fill();
    let font = appearance::small_label();
    let text = Rgb::from_hex(palette.text[1]);
    let ink = super::composer::tone(0xa1cbff, 0x214d7c);
    let tint = super::composer::tone(0x3a7fcb, 0x255b9d);
    let badge_fill = appearance::overlay(surface, tint, 15);
    let hover = appearance::overlay(surface, Rgb::from_hex(palette.text[0]), 10);
    let accent = Rgb::from_hex(palette.accent[4]);
    let percent = if appearance::theme().dark { 24 } else { 18 };
    let rows = rows
        .with_hover_fill(hover)
        .with_cells(pitch - 2, move |item, _| {
            let style = |ink| ControlStyle {
                text: TextStyle {
                    foreground: Some(ink),
                    ..font
                },
                ..Default::default()
            };
            let status = item.leading.as_deref().unwrap_or_default();
            let badge = label("queue-status", status)
                .control_style(ControlStyle {
                    centered: true,
                    ..style(ink)
                })
                .background(badge_fill)
                .corner_radius(4)
                .height(20)
                .width(Controls::small_width(status, false) - 4)
                .no_shrink();
            let prompt = label("queue-prompt", item.label.as_ref())
                .control_style(style(text))
                .height(18);
            row([badge, prompt]).center_items().gap(6)
        })
        .with_selection(SelectionStyle {
            fill: appearance::overlay(surface, accent, percent),
            radius: 4,
        });
    if rows.items().len() <= capacity {
        rows.with_full_width_cells()
    } else {
        rows
    }
}

fn queue_fill() -> peel::Rgb {
    use crate::appearance;
    appearance::overlay(
        appearance::composer().fill,
        peel::Rgb::from_hex(appearance::prose().palette.surface[0]),
        35,
    )
}

impl Live {
    pub(crate) fn composer_queue(
        &self,
        thread: &Thread,
        compact: bool,
        width: f64,
    ) -> Option<(View<Action>, u16)> {
        use crate::appearance;
        use bruhs_ui::tokens;
        use peel::{column, spacer, Rgb};

        let state = self.conversations.get(&thread.key)?;
        if state.queue.is_empty() {
            return None;
        }
        let panel = &state.panel;
        let active = panel.edit.as_ref().map_or(0, |edit| panel.keys[&edit.id]);
        let rows = if compact {
            panel.compact_rows.as_deref().unwrap_or(&panel.rows)
        } else {
            &panel.rows
        };
        let list = list_box("queued", "Queued messages", rows.clone(), |key| {
            Action::Queue(Command::Edit(key))
        })
        .active_row(active)
        .on_context_menu(|key, command| Action::Queue(Command::Row(key, command)));
        let (row_height, capacity) = if compact {
            (COMPACT_ROW, COMPACT_MAX)
        } else {
            (ROW, MAX_ROWS)
        };
        let count = u16::try_from(state.queue.len().min(capacity)).expect("at most three rows");
        let height = row_height * count + 12;
        let palette = appearance::prose().palette;
        let fill = queue_fill();
        let list = column([list])
            .padding_xy(8, 6)
            .height(height)
            .background(fill)
            .corner_radius(tokens::CHAT_COMPOSER_RADIUS - 1)
            .square_corners(false, true);
        let divider = spacer()
            .height(1)
            .background(Rgb::from_hex(palette.surface[2]));
        let banner = panel
            .edit
            .as_ref()
            .map(|_| self.queue_banner(thread, compact, width));
        let total = height + 1 + banner.as_ref().map_or(0, |(_, h)| *h);
        let content = column(
            [list, divider]
                .into_iter()
                .chain(banner.map(|(view, _)| view)),
        )
        .gap(0)
        .height(total);
        Some((content, total))
    }

    fn queue_banner(&self, thread: &Thread, compact: bool, width: f64) -> (View<Action>, u16) {
        use crate::appearance;
        use bruhs_ui::{controls::Controls, icons, tokens};
        use peel::{label, spacer, ControlStyle, Rgb, TextStyle};
        let control = if compact { 44 } else { 24 };
        let surface = appearance::composer().fill;
        let fill = appearance::overlay(surface, Rgb::from_hex(0x3a7fcb), 10);
        let palette = appearance::prose().palette;
        let muted = Rgb::from_hex(palette.text[3]);
        let text = |ink| ControlStyle {
            text: TextStyle {
                foreground: Some(ink),
                ..appearance::small_label()
            },
            ..Default::default()
        };
        let ink_width = |title: &str| appearance::small_action_width(title, 12);
        let plain = |key, title: &'static str, spoken: &'static str, action, ink| {
            button(key, title, Action::Queue(action))
                .control_style(ControlStyle {
                    accessibility_label: Some(spoken.into()),
                    ..text(ink)
                })
                .width(Controls::small_width(title, false))
                .height(control)
                .background(fill)
                .corner_radius(4)
        };
        let title = "Editing queued message";
        let hint = self.send_shortcut.queue_edit_hint(&thread.draft);
        let blue = super::composer::tone(0xbfddff, 0x20385d);
        let mut buttons = vec![
            plain(
                "queue-cancel",
                "Cancel",
                "Cancel editing queued message",
                Command::Cancel,
                Rgb::from_hex(palette.text[2]),
            ),
            button("queue-save", "Save", Action::Submit)
                .control_style(ControlStyle {
                    accessibility_label: Some("Save queued message".into()),
                    ..text(blue)
                })
                .width(Controls::small_width("Save", false))
                .height(control)
                .background(appearance::overlay(fill, Rgb::from_hex(0x3a7fcb), 20))
                .corner_radius(4),
        ];
        let inset = tokens::CHAT_COMPOSER_INPUT_INSET;
        let used = 2 * inset
            + 12
            + 8
            + ink_width(title)
            + ["Cancel", "Save"]
                .into_iter()
                .map(|title| Controls::small_width(title, false))
                .sum::<u16>()
            + 4;
        let caption = if f64::from(used) <= width {
            title
        } else {
            "Editing"
        };
        let middle = |view: View<Action>, height: u16, width: u16| {
            peel::column([spacer().height((control - height) / 2), view.height(height)])
                .gap(0)
                .width(width)
        };
        let mut items = vec![
            spacer().width(inset - 6),
            middle(
                label("queue-editing-icon", "").control_style(ControlStyle {
                    svg: Some(appearance::icon(icons::PENCIL, "").bytes),
                    svg_size: Some(12),
                    centered: true,
                    ..text(super::composer::tone(0xa1cbff, 0x214d7c))
                }),
                12,
                12,
            ),
            spacer().width(8),
            middle(
                label("queue-editing", caption)
                    .control_style(text(blue))
                    .accessibility(title),
                16,
                ink_width(caption),
            ),
        ];
        if !compact && f64::from(used + 8 + ink_width(hint)) <= width {
            items.push(spacer().width(8));
            items.push(middle(
                label("queue-editing-hint", hint).control_style(text(muted)),
                16,
                ink_width(hint),
            ));
        }
        items.push(spacer());
        for (index, item) in buttons.drain(..).enumerate() {
            if index > 0 {
                items.push(spacer().width(4));
            }
            items.push(item);
        }
        items.push(spacer().width(inset - 6));
        let height = control + 12;
        let border = appearance::overlay(fill, super::composer::tone(0x5b9adf, 0x225b96), 20);
        (
            peel::column([
                row(items).gap(0).padding(6).height(height).background(fill),
                spacer().height(1).background(border),
            ])
            .gap(0)
            .height(height + 1),
            height + 1,
        )
    }
}

impl Sidebar {
    pub(crate) fn queue_command(&mut self, command: Command, cx: &mut Context<Action>) {
        if let Command::Row(_, SAVE) = command {
            return self.send_draft(false, cx);
        }
        let Some(live) = &mut self.live else { return };
        let thread = self.threads.get_mut(&self.current).expect("active thread");
        let Some(state) = live.conversations.get_mut(&thread.key) else {
            return;
        };
        match command {
            Command::Edit(key) | Command::Row(key, EDIT) => {
                state.edit_row(&self.current, thread, key);
            }
            Command::Cancel | Command::Row(_, CANCEL) => {
                state.finish_edit(thread, false);
                state.refresh_queue(&self.current);
            }
            Command::Row(key, REMOVE) => {
                let Some(id) = state.row_id(&self.current, key) else {
                    return;
                };
                state.queue.remove(&id);
                state.row_left(&self.current, thread, &id);
                if state.queue.is_empty() && state.running.is_none() {
                    self.refresh();
                }
            }
            Command::Row(key, command @ (EARLIER | LATER)) => {
                let Some(id) = state.row_id(&self.current, key) else {
                    return;
                };
                if state.queue.nudge(&id, command == EARLIER) {
                    state.refresh_queue(&self.current);
                }
            }
            Command::Row(..) => return,
        }
        cx.focus("draft");
    }
}
