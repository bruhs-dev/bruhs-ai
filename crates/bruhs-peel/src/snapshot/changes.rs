use super::{render::ICONS_DRAWN, History, Role, StoredMessage};
use crate::{appearance, panel::Event, Action};
use bruhs_ui::{
    diff::{changed_file_count, changed_files, turn_label, ChangedFile, FILE_PREVIEW},
    icons,
};
use peel::{
    CardPadding, Paragraph, Rgb, RunFrame, RunMark, TextAction, TextBuffer, TextDecoration,
    TextStyle, Trailing,
};
use std::{cell::OnceCell, rc::Rc, sync::Arc};

const CARD_PADDING: u16 = 8;
const CARD_RADIUS: u16 = 14;
const CARD_ROW: u16 = 28;
const CARD_LEAD: u16 = 12;
const CARD_TITLE_HALVES: u16 = 69;
const CARD_FILE_HALVES: u16 = 58;
const CARD_MORE_HALVES: u16 = 59;
const CARD_TITLE_GAP: u16 = 2;
const CARD_MORE_GAP: u16 = 3;
const CARD_MARGIN: u16 = 8;
const CARD_TEXT: u16 = 42;
const CARD_MARK: u16 = 22;
const CARD_TITLE: u16 = 38;
const CARD_END: u16 = 20;
const CARD_COUNTS_END: u16 = 22;
const CARD_COUNTS_GAP: u16 = 8;
const CARD_MARK_GAP: u16 = 13;
const CARD_ICON: u16 = 14;
const CARD_BUTTON: u16 = 28;
const CARD_BUTTON_ICON: u16 = 12;
const CARD_BUTTON_RADIUS: u16 = 8;
const CARD_BUTTON_PADDING: u16 = 11;
const CARD_ICON_GAP: u16 = 6;
/// The app font advances 0.62 of its size, so a space this size leaves the
/// desktop's 6 points between the heading's title and counts.
const CARD_GAP_SIZE: u16 = 10;

pub(super) type Links = Rc<[TextAction<Action>]>;

pub(super) fn retain_review_links(
    previous: &[TextAction<Action>],
    next: &mut [TextAction<Action>],
) {
    fn target(link: &TextAction<Action>) -> Option<(u64, usize, &str)> {
        match link.action {
            Action::Panel(Event::OpenDiff(thread, message)) => Some((thread, message, &link.name)),
            _ => None,
        }
    }

    let old = previous.iter().filter(|link| target(link).is_some());
    let new = next.iter_mut().filter(|link| target(link).is_some());
    for (before, after) in old.zip(new) {
        if target(before) == target(after) {
            let mut retained = before.clone();
            retained.utf16 = after.utf16.clone();
            *after = retained;
        }
    }
}

pub(crate) struct Change {
    pub message: usize,
    prompt: Option<usize>,
    pub label: String,
    pub files: usize,
    summary: OnceCell<Vec<ChangedFile>>,
}

impl History {
    pub(crate) fn record_branch(&mut self, branch: &str) {
        if self.branch.as_deref() != Some(branch) {
            self.branch = Some(Arc::from(branch));
        }
    }

    pub(crate) fn changes(&self) -> &[Change] {
        self.changes.get_or_init(|| {
            let mut turns = Vec::new();
            let mut user = None;
            for (message, item) in self.messages.iter().enumerate() {
                match Role::parse_lossy(&item.role) {
                    Role::User => user = Some(message),
                    Role::Tool => {}
                    Role::Assistant => {
                        let files = changed_file_count(&item.tool_calls, self.root.as_deref());
                        if files != 0 {
                            let prompt = user.take();
                            turns.push(Change {
                                summary: OnceCell::new(),
                                message,
                                prompt,
                                label: turn_label(prompt.map_or("", |i| &self.messages[i].content)),
                                files,
                            });
                        }
                    }
                }
            }
            turns
        })
    }

    pub(crate) fn substantial_change(&self) -> Option<usize> {
        let last = self.messages.last()?;
        if last.streaming || last.stopped || last.error.is_some() || last.tool_calls.is_empty() {
            return None;
        }
        let turn = self.changes().last()?;
        if turn.message + 1 != self.messages.len() {
            return None;
        }
        let substantial = turn.files >= 3
            || turn.files_for(self).iter().fold(0usize, |count, file| {
                count
                    .saturating_add(file.additions)
                    .saturating_add(file.deletions)
            }) >= 50;
        substantial.then_some(turn.message)
    }

    pub(crate) fn change_prompt(&self, turn: &Change) -> &str {
        turn.prompt.map_or("", |i| &self.messages[i].content)
    }

    pub(crate) fn change_source(&self, index: usize) -> Arc<StoredMessage> {
        self.messages[index].data.clone()
    }

    pub(super) fn refresh_changes(&mut self) {
        let Some(turns) = self.changes.get_mut() else {
            return;
        };
        let [.., prompt, answer] = self.messages.as_slice() else {
            return;
        };
        let message = self.messages.len() - 1;
        if turns.last().is_some_and(|t| t.message == message) {
            turns.pop();
        }
        let files = changed_file_count(&answer.tool_calls, self.root.as_deref());
        if files > 0 {
            turns.push(Change {
                summary: OnceCell::new(),
                message,
                prompt: Some(message - 1),
                label: turn_label(&prompt.content),
                files,
            });
        }
    }
}

impl StoredMessage {
    pub(crate) fn edits(&self) -> &[bruhs_models::logic::transcript::ToolCall] {
        &self.tool_calls
    }
}

#[derive(Clone, Copy)]
pub(crate) enum CardAction {
    Fold,
    More,
}

#[derive(Default)]
pub(super) struct Card {
    open: Option<bool>,
    all: bool,
}

impl History {
    pub(crate) fn actions(&self) -> Rc<[TextAction<Action>]> {
        self.actions.get().cloned().unwrap_or_default()
    }

    pub(crate) fn toggle_card(&mut self, index: usize, action: CardAction) {
        let latest = self
            .messages
            .iter()
            .rposition(|m| Role::parse_lossy(&m.role) == Role::Assistant);
        let Some(message) = self.messages.get_mut(index) else {
            return;
        };
        let card = &mut message.card;
        match action {
            CardAction::Fold => card.open = Some(!card.open.unwrap_or(latest == Some(index))),
            CardAction::More => {
                card.open = Some(true);
                card.all = !card.all;
            }
        }
        self.invalidate();
    }
}

impl Change {
    fn files_for(&self, history: &History) -> &[ChangedFile] {
        self.summary.get_or_init(|| {
            changed_files(
                &history.messages[self.message].tool_calls,
                history.root.as_deref(),
            )
        })
    }

    pub(super) fn append_card(
        &self,
        history: &History,
        owner: u64,
        latest: bool,
        text: &mut TextBuffer,
        actions: &mut Vec<TextAction<Action>>,
    ) {
        let message = &history.messages[self.message];
        let card = &message.card;
        let files = self.files_for(history);
        let open = card.open.unwrap_or(latest);
        let title = format!(
            "{} changed file{}",
            self.files,
            if self.files == 1 { "" } else { "s" }
        );
        let action = |kind| Event::Card(owner, self.message, kind);
        let review = || Event::OpenDiff(owner, self.message);
        let link = |text: &TextBuffer, start: usize, name: String, event| {
            TextAction::new(
                start..text.snapshot().utf16_len(),
                name,
                Action::Panel(event),
            )
        };
        let theme = appearance::theme();
        let base = TextStyle {
            background: (!ICONS_DRAWN).then_some(theme.surface),
            ..appearance::small_label()
        };
        let look = Look::new(base, theme.body.foreground);
        let counts = |text: &mut TextBuffer, style, gap: (&str, TextStyle), plus, minus| {
            let (lead, space) = gap;
            text.push_styled(lead, space);
            text.push_styled(&format!("+{plus}"), tinted(style, look.added));
            text.push_styled(" ", space);
            text.push_styled(&format!("−{minus}"), tinted(style, look.removed));
        };
        let title_gap = if ICONS_DRAWN { " " } else { "  " };
        let margin = if ICONS_DRAWN { "" } else { "  " };
        let mark_gap = if ICONS_DRAWN { "\t" } else { "  " };
        text.push("\n");
        if ICONS_DRAWN {
            text.set_paragraph(Some(Paragraph {
                line_height: CARD_LEAD,
                line_halves: CARD_LEAD * 2,
                ..Paragraph::default()
            }));
            text.push_styled("\n", base);
        } else {
            text.push("\n");
        }
        let shown = if !open {
            0
        } else if card.all {
            files.len()
        } else {
            files.len().min(FILE_PREVIEW)
        };
        let folds = open && files.len() > FILE_PREVIEW;
        let last = shown + usize::from(folds);
        let row = |at| card_row(theme.surface, at, last, folds);
        let heading = row(0);
        let start = text.snapshot().utf16_len();
        if ICONS_DRAWN {
            text.set_paragraph(Some(Paragraph {
                mark: Some(look.arrow(open)),
                ..heading
            }));
        } else {
            text.set_paragraph(Some(heading));
            let arrow = if open { "⌄" } else { "›" };
            text.push_styled(&format!("{margin}{arrow}  "), base);
        }
        text.push_styled(&title, look.title);
        counts(
            text,
            base,
            (title_gap, look.gap),
            files.iter().map(|f| f.additions).sum::<usize>(),
            files.iter().map(|f| f.deletions).sum::<usize>(),
        );
        let mut fold = link(text, start, title, action(CardAction::Fold));
        fold.expanded = Some(open);
        actions.push(fold);
        if ICONS_DRAWN {
            text.set_paragraph(Some(heading));
            text.push_styled("\t", base);
            text.set_paragraph(Some(Paragraph {
                mark: Some(look.button(theme.surface)),
                ..heading
            }));
        } else {
            text.push_styled("    ", base);
        }
        let at = text.snapshot().utf16_len();
        text.push_styled("Open diff", look.action);
        actions.push(link(text, at, "Open diff".into(), review()));
        if open {
            for (at, file) in files.iter().take(shown).enumerate() {
                text.push_styled("\n", look.file);
                text.set_paragraph(Some(row(at + 1)));
                let at = text.snapshot().utf16_len();
                text.push_styled(
                    &format!("{margin}{}{mark_gap}", if file.added { "A" } else { "M" }),
                    tinted(
                        look.file,
                        if file.added {
                            added_mark()
                        } else {
                            appearance::fruit(bruhs_ui::tokens::DURIAN_400_DARK, 0x7f5707)
                        },
                    ),
                );
                let path = file.path.replace(['\r', '\n', '\t'], " ");
                let split = path.rfind('/').map_or(0, |i| i + 1);
                text.push_styled(&path[..split], look.file);
                text.push_styled(&path[split..], look.name);
                let gap = (mark_gap, look.file);
                counts(text, look.file, gap, file.additions, file.deletions);
                actions.push(link(text, at, format!("Open diff for {path}"), review()));
            }
            if folds {
                let label = if card.all {
                    "Show fewer files".into()
                } else {
                    format!("Show {} more", files.len() - FILE_PREVIEW)
                };
                text.push_styled("\n", look.file);
                text.set_paragraph(Some(row(last)));
                text.push_styled(margin, look.file);
                let at = text.snapshot().utf16_len();
                text.push_styled(&label, look.more);
                let mut more = link(text, at, label, action(CardAction::More));
                more.expanded = Some(card.all);
                actions.push(more);
            }
        }
        text.set_paragraph(None);
    }
}

struct Look {
    title: TextStyle,
    gap: TextStyle,
    file: TextStyle,
    name: TextStyle,
    action: TextStyle,
    more: TextStyle,
    added: Rgb,
    removed: Rgb,
    quiet: Rgb,
}

impl Look {
    fn new(base: TextStyle, primary: Option<Rgb>) -> Self {
        if !ICONS_DRAWN {
            let primary = TextStyle {
                foreground: primary,
                ..base
            };
            return Self {
                title: primary,
                gap: base,
                file: base,
                name: primary,
                action: primary,
                more: primary,
                added: appearance::fruit(0x7fcc6e, 0x245521),
                removed: appearance::danger_text(),
                quiet: Rgb::from_hex(appearance::transcript().palette.text[4]),
            };
        }
        let prose = appearance::transcript();
        let tone = |step: usize| Rgb::from_hex(prose.palette.text[step]);
        let file = TextStyle {
            font: prose.body.font,
            ..base
        };
        let interface = TextStyle {
            font: appearance::theme().body.font,
            ..base
        };
        Self {
            title: tinted(base, tone(0)),
            gap: TextStyle {
                size: CARD_GAP_SIZE,
                ..interface
            },
            file,
            name: tinted(file, tone(0)),
            action: tinted(base, tone(2)),
            more: tinted(interface, tone(2)),
            added: added_mark(),
            removed: appearance::danger_menu(),
            quiet: tone(4),
        }
    }

    fn arrow(&self, open: bool) -> RunMark {
        let path = if open {
            icons::CHEVRON_DOWN
        } else {
            icons::CHEVRON_RIGHT
        };
        RunMark {
            svg: appearance::tinted_icon(path, self.quiet),
            size: CARD_ICON,
            gap: CARD_ICON_GAP,
            frame: None,
        }
    }

    fn button(&self, fill: Rgb) -> RunMark {
        let ink = self.action.foreground.unwrap_or(self.quiet);
        RunMark {
            svg: appearance::tinted_icon(icons::FILE_DIFF, ink),
            size: CARD_BUTTON_ICON,
            gap: CARD_ICON_GAP,
            frame: Some(RunFrame {
                border: appearance::surface_ring(fill, 10),
                radius: CARD_BUTTON_RADIUS,
                height: CARD_BUTTON,
                padding: CARD_BUTTON_PADDING,
            }),
        }
    }
}

fn tinted(style: TextStyle, rgb: Rgb) -> TextStyle {
    TextStyle {
        foreground: Some(rgb),
        ..style
    }
}

fn added_mark() -> Rgb {
    appearance::fruit(bruhs_ui::tokens::PANDAN_400_DARK, 0x286924)
}

fn card_row(fill: Rgb, at: usize, last: usize, folds: bool) -> Paragraph {
    if !ICONS_DRAWN {
        return Paragraph {
            line_height: CARD_ROW,
            ..Paragraph::default()
        };
    }
    let (halves, before) = match at {
        0 => (CARD_TITLE_HALVES, CARD_PADDING),
        1 => (CARD_FILE_HALVES, CARD_TITLE_GAP),
        _ if folds && at == last => (CARD_MORE_HALVES, CARD_MORE_GAP),
        _ => (CARD_FILE_HALVES, 0),
    };
    let file = at > 0 && !(folds && at == last);
    Paragraph {
        inset: CARD_TEXT,
        first_line_inset: Some(if at == 0 { CARD_TITLE } else { CARD_MARK }),
        marker_gap: file.then_some(CARD_MARK_GAP),
        trailing: Some(if at == 0 {
            Trailing {
                end: CARD_END,
                gap: None,
            }
        } else {
            Trailing {
                end: CARD_COUNTS_END,
                gap: Some(CARD_COUNTS_GAP),
            }
        }),
        end_inset: CARD_END,
        card_padding: Some(CardPadding {
            left: CARD_TEXT,
            top: CARD_PADDING,
            right: CARD_END,
            bottom: CARD_PADDING,
        }),
        line_height: halves.div_ceil(2),
        line_halves: halves,
        before,
        after: if at == last {
            CARD_PADDING + CARD_MARGIN
        } else {
            0
        },
        decoration: Some(TextDecoration::Background {
            color: fill,
            radius: CARD_RADIUS,
            padding_x: CARD_PADDING,
            padding_y: CARD_PADDING,
            border: Some(appearance::surface_ring(fill, 5)),
        }),
        ..Paragraph::default()
    }
}
