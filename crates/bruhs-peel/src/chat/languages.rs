use super::{Action, Sidebar, Thread};
use crate::appearance;
use bruhs_models::logic::menu::{menu_origin, MenuRect};
use bruhs_ui::{
    controls::{ButtonStyle, LanguagePicker},
    input::code_fence::{blocks, Fence, MAX_INLINE_HEADERS},
    tokens,
};
use peel::{
    column, edit::TextEdit, heading, list_box, row, spacer, Context, Dialog, Item, Rect, Rows, View,
};
use std::{cell::RefCell, ops::Range, rc::Rc};

#[derive(Default)]
pub(crate) struct State {
    index: RefCell<Option<Rc<Index>>>,
    menu: Option<Menu>,
    next_block: u64,
}

struct Index {
    source: String,
    fences: Vec<Fence>,
}

struct Menu {
    owner: u64,
    anchor: Option<Rect>,
    index: Rc<Index>,
    selection: Range<usize>,
    page: Page,
}

enum Page {
    Blocks(Rows),
    Languages(usize, LanguagePicker),
}

#[derive(Clone)]
pub(crate) enum Event {
    Open(Option<usize>, Option<Range<usize>>),
    Block(u64),
    Search(String),
    Choose(u64),
    Close,
}

pub(crate) fn header(start: Option<usize>, selection: Range<usize>) -> Action {
    action(Event::Open(start, Some(selection)))
}

fn action(event: Event) -> Action {
    Action::Language(event)
}

impl Index {
    fn label(&self, fence: &Fence) -> String {
        LanguagePicker::label(&self.source[fence.tag.clone()])
    }

    fn page(&self, position: usize) -> Page {
        let tag = &self.source[self.fences[position].tag.clone()];
        Page::Languages(position, LanguagePicker::new(tag))
    }

    fn block_at(&self, range: &Range<usize>) -> Option<usize> {
        if self.fences.len() == 1 {
            return Some(0);
        }
        self.fences.iter().position(|fence| {
            let end = fence.closing.end;
            fence.header.start <= range.start
                && range.end <= end
                && (range.start < end || end == self.source.len())
        })
    }
}

impl State {
    pub(crate) fn is_open(&self) -> bool {
        self.menu.is_some()
    }

    fn index(&self, text: &str) -> Option<Rc<Index>> {
        let mut cache = self.index.borrow_mut();
        if !text.contains("```") && !text.contains("~~~") {
            *cache = None;
            return None;
        }
        if cache.as_ref().is_none_or(|index| index.source != text) {
            *cache = Some(Rc::new(Index {
                source: text.to_owned(),
                fences: blocks(text).collect(),
            }));
        }
        cache.clone().filter(|index| !index.fences.is_empty())
    }

    pub(crate) fn trigger(&self, text: &str) -> Option<View<Action>> {
        if cfg!(target_os = "macos")
            && text
                .matches("```")
                .chain(text.matches("~~~"))
                .nth(MAX_INLINE_HEADERS)
                .is_none()
        {
            self.index.borrow_mut().take();
            return None;
        }
        let index = self.index(text)?;
        if cfg!(target_os = "macos") && index.fences.len() <= MAX_INLINE_HEADERS {
            return None;
        }
        let label = match index.fences.as_slice() {
            [one] => index.label(one),
            many => format!("{} blocks", many.len()),
        };
        let controls = appearance::controls();
        let title = format!("Code language: {label} ▾");
        let width = u16::try_from(title.chars().take(30).count()).expect("bounded label") * 8 + 24;
        let trigger = controls
            .button(
                "draft-language",
                &title,
                action(Event::Open(None, None)),
                ButtonStyle::Outline,
                appearance::composer().fill,
            )
            .on_editor_selection("draft", |range| header(None, range))
            .width(width)
            .fill_height();
        Some(
            row([trigger, spacer()])
                .padding_xy(10, 3)
                .height(tokens::CONTROL_HEIGHT),
        )
    }

    fn open(
        &mut self,
        thread: &Thread,
        start: Option<usize>,
        selection: Option<Range<usize>>,
        cx: &mut Context<Action>,
    ) {
        let Some(index) = self.index(&thread.draft) else {
            return;
        };
        let end = thread.draft.len();
        let selection = selection.unwrap_or(end..end);
        if thread.draft.get(selection.clone()).is_none() {
            return;
        }
        let target = if let Some(start) = start {
            let Ok(position) = index
                .fences
                .binary_search_by_key(&start, |f| f.header.start)
            else {
                return;
            };
            Some(position)
        } else {
            index.block_at(&selection)
        };
        let page = if let Some(position) = target {
            cx.focus("language-search");
            index.page(position)
        } else {
            cx.focus("language-blocks");
            let rows = Rows::new(index.fences.iter().enumerate().map(|(i, fence)| {
                self.next_block += 1;
                let line = index.source[fence.body.clone()]
                    .lines()
                    .find(|line| !line.trim().is_empty())
                    .unwrap_or("");
                Item::new(
                    self.next_block,
                    format!("Block {}: {}", i + 1, index.label(fence)),
                )
                .detail(line.trim().chars().take(80).collect::<String>())
            }))
            .expect("unique block ids");
            Page::Blocks(rows)
        };
        self.menu = Some(Menu {
            owner: thread.key,
            anchor: cx.button_anchor(),
            index,
            selection,
            page,
        });
    }
}

impl Sidebar {
    pub(crate) fn reconcile_language(&mut self) {
        if self.languages.menu.as_ref().is_some_and(|menu| {
            self.dock.page.away()
                || self.dock.open()
                || self.threads.get(&self.current).is_none_or(|thread| {
                    thread.key != menu.owner || thread.draft != menu.index.source
                })
        }) {
            self.languages.menu = None;
        }
    }

    pub(crate) fn language_event(&mut self, event: Event, cx: &mut Context<Action>) {
        self.reconcile_language();
        if let Event::Open(start, selection) = event {
            self.close_mentions(cx);
            self.languages
                .open(&self.threads[&self.current], start, selection, cx);
            return;
        }
        let Some(menu) = &mut self.languages.menu else {
            return;
        };
        match (event, &mut menu.page) {
            (Event::Search(query), Page::Languages(_, picker)) => picker.filter(query),
            (Event::Block(id), Page::Blocks(rows)) => {
                let Some(position) = rows.position(id) else {
                    return;
                };
                menu.page = menu.index.page(position);
                cx.focus("language-search");
            }
            (Event::Close, _) => {
                cx.focus_selection("draft", menu.selection.clone());
                self.languages.menu = None;
            }
            (Event::Choose(id), Page::Languages(position, picker)) => {
                let Some(tag) = picker.choice(id) else { return };
                let source = &menu.index.source;
                let fence = &menu.index.fences[*position];
                let (range, value) = fence.language_edit(source, tag);
                if source[range.clone()] == *value {
                    cx.focus_selection("draft", menu.selection.clone());
                    self.languages.menu = None;
                    return;
                }
                let offset = |byte: usize| {
                    if byte <= range.start {
                        byte
                    } else {
                        byte.max(range.end) - range.len() + value.len()
                    }
                };
                let selection = offset(menu.selection.start)..offset(menu.selection.end);
                let mut next = source.clone();
                next.replace_range(range.clone(), value);
                cx.focus_after_edit(
                    "draft",
                    TextEdit {
                        range,
                        text: value.into(),
                        selection,
                    },
                );
                self.languages.menu = None;
                self.edit_draft(next, None, cx);
                self.schedule_checkpoint(cx, false);
            }
            _ => {}
        }
    }

    pub(crate) fn language_dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        let menu = self.languages.menu.as_ref()?;
        let controls = appearance::controls();
        let close = action(Event::Close);
        let view = match &menu.page {
            Page::Blocks(rows) => column([
                row([
                    heading("language-heading", "Choose code block"),
                    controls
                        .button(
                            "language-cancel",
                            "Cancel",
                            close.clone(),
                            ButtonStyle::Ghost,
                            controls.theme.surface,
                        )
                        .width(80),
                ])
                .center_items()
                .height(tokens::CONTROL_HEIGHT),
                list_box("language-blocks", "Code blocks", rows.clone(), |id| {
                    action(Event::Block(id))
                })
                .wrap_navigation(),
            ]),
            Page::Languages(_, picker) => picker.view(
                &controls,
                |s| action(Event::Search(s)),
                |id| action(Event::Choose(id)),
                close.clone(),
            ),
        };
        let width = (bounds.width - 16.).clamp(0., 336.);
        let height = (bounds.height - 16.).clamp(0., 352.);
        let (x, y) = if let Some(anchor) = menu.anchor {
            menu_origin(
                MenuRect {
                    left: anchor.x,
                    top: anchor.y,
                    width: anchor.width,
                    height: anchor.height,
                },
                (width, height),
                (bounds.width, bounds.height),
            )
        } else {
            ((bounds.width - width) / 2., (bounds.height - height) / 2.)
        };
        Some(Dialog {
            bounds: Rect {
                x,
                y,
                width,
                height,
            },
            body: column([view
                .padding(8)
                .background(peel::Rgb::from_hex(controls.prose.palette.surface[2]))
                .corner_radius(9)])
            .padding(1)
            .background(peel::Rgb::from_hex(controls.prose.palette.surface[3]))
            .corner_radius(10),
            dismiss: close,
        })
    }
}
