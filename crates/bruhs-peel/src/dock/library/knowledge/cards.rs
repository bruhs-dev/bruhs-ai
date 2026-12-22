use super::*;
use peel::{Rgb, Theme};

const HEADER: u16 = 50;
const SHORT_HEADER: u16 = 26;
const RING_SPACE: u16 = 2;
const WIDTH: u16 = 976;

pub(super) fn item(id: u64, kind: Kind, card: &Card, count: Option<usize>) -> Item {
    let document = kind == Kind::Documents;
    let mut item = Item::new(id, card.title.as_str()).emphasized(document);
    let mut name = String::new();
    if let Some(count) = count {
        name = format!("{}, {count}. ", kind.label());
        item = item.leading(count.to_string());
    }
    name.push_str(if document {
        "Open document "
    } else {
        "Open source "
    });
    name.push_str(&card.title);
    let preview = card.preview.replace(['\n', '\r'], " ");
    if document {
        let tags = card
            .tags
            .iter()
            .map(|tag| format!("#{tag}"))
            .collect::<Vec<_>>()
            .join(" ");
        item = item.detail(preview).footer(tags, None);
    } else {
        item = item
            .detail(card.detail.as_str())
            .footer(preview.trim(), None);
    }
    item.check_label(name)
}

fn header<const COMPACT: bool>(item: &Item) -> u16 {
    if item.leading.is_some() {
        if COMPACT {
            SHORT_HEADER
        } else {
            HEADER
        }
    } else {
        0
    }
}

fn height<const COMPACT: bool>(item: &Item) -> u16 {
    let body = match (COMPACT, item.emphasized, item.footer.is_some()) {
        (true, _, true) => 60,
        (true, _, false) => 44,
        (false, true, true) => 88,
        (false, true, false) => 66,
        (false, false, true) => 80,
        (false, false, false) => 58,
    };
    header::<COMPACT>(item) + body + RING_SPACE
}

pub(super) fn styled<const COMPACT: bool>(rows: Rows) -> Rows {
    let desktop = appearance::Desktop::current();
    let theme = appearance::theme();
    rows.with_variable_cells(82, height::<COMPACT>, move |item, theme| {
        let _appearance = desktop.enter();
        cell::<COMPACT>(item, theme)
    })
    .with_headers(header::<COMPACT>)
    .with_hover_fill(appearance::card_ring(theme.window))
    .with_selection(peel::SelectionStyle {
        fill: appearance::overlay(
            theme.window,
            Rgb::from_hex(appearance::prose().palette.accent[4]),
            65,
        ),
        radius: 8,
    })
    .with_full_width_cells()
}

fn heading<A>(kind: Kind, count: &str, theme: Theme) -> View<A> {
    let (key, value) = if kind == Kind::Documents {
        ("knowledge-documents-heading", "knowledge-documents-count")
    } else {
        ("knowledge-sources-heading", "knowledge-sources-count")
    };
    column([
        spacer(),
        row([
            label(key, kind.label()).control_style(ControlStyle {
                text: TextStyle {
                    size: 13,
                    ..theme.heading
                },
                ..Default::default()
            }),
            label(value, count).control_style(ControlStyle {
                text: appearance::small_label(),
                trailing: true,
                ..Default::default()
            }),
        ])
        .height(20),
        spacer().height(8),
    ])
    .gap(0)
    .height(HEADER)
}

fn icon<A>(document: bool, ink: Rgb) -> View<A> {
    let path = if document {
        icons::FILE_TEXT
    } else {
        icons::BOOKMARK
    };
    label(
        if document {
            "knowledge-document-mark"
        } else {
            "knowledge-source-mark"
        },
        "",
    )
    .control_style(ControlStyle {
        text: TextStyle {
            foreground: Some(ink),
            ..appearance::theme().body
        },
        svg: Some(appearance::icon(path, "").bytes),
        svg_size: Some(if document { 16 } else { 14 }),
        ..Default::default()
    })
}

fn preview(theme: Theme) -> TextStyle {
    TextStyle {
        font: appearance::prose().code,
        size: 13,
        ..theme.secondary
    }
}

fn cell<const COMPACT: bool>(item: &Item, theme: Theme) -> View<()> {
    let document = item.emphasized;
    let kind = if document {
        Kind::Documents
    } else {
        Kind::Sources
    };
    let blue = Rgb::from_hex(if theme.dark { 0x96bde7 } else { 0x225b96 });
    let tint = if document {
        blue
    } else {
        Rgb::from_hex(appearance::prose().palette.accent[3])
    };
    let side = if COMPACT {
        24
    } else if document {
        32
    } else {
        28
    };
    let mark = icon(document, tint)
        .background(appearance::overlay(theme.window, tint, 10))
        .corner_radius(6)
        .width(side)
        .height(side);
    let line = |key, text: &str, look| {
        label(key, text).control_style(ControlStyle {
            text: look,
            truncate_tail: true,
            ..Default::default()
        })
    };
    let accent = TextStyle {
        foreground: Some(blue),
        ..appearance::small_label()
    };
    let mut text = vec![
        line(
            "knowledge-row-title",
            &item.label,
            TextStyle {
                size: 13,
                ..theme.body
            },
        )
        .height(if COMPACT { 17 } else { 19 }),
        line(
            "knowledge-row-detail",
            item.detail.as_deref().unwrap_or_default(),
            if document { preview(theme) } else { accent },
        )
        .height(if document && !COMPACT { 19 } else { 17 }),
    ];
    if let Some(footer) = item.footer.as_deref() {
        text.push(
            line(
                "knowledge-row-extra",
                footer,
                if document { accent } else { preview(theme) },
            )
            .height(if COMPACT { 17 } else { 19 }),
        );
    }
    let contents = row([
        mark,
        column(text).gap(if document && !COMPACT { 2 } else { 1 }),
    ])
    .gap(if COMPACT { 8 } else { 12 })
    .padding_xy(
        12,
        if COMPACT {
            2
        } else if document {
            12
        } else {
            10
        },
    );
    let body = if document {
        column([contents
            .background(appearance::overlay(theme.window, theme.surface, 60))
            .corner_radius(7)])
        .padding(1)
        .background(appearance::card_ring(theme.window))
        .corner_radius(8)
    } else {
        contents.background(theme.window).corner_radius(7)
    };
    let head = item.leading.as_deref().map(|count| {
        let title = heading(kind, count, theme).height(header::<COMPACT>(item));
        if COMPACT {
            row([title, spacer().width(14)]).gap(0).height(SHORT_HEADER)
        } else {
            title
        }
    });
    column(head.into_iter().chain([column([body]).padding(1)])).gap(0)
}

fn empty(kind: Kind, narrow: bool) -> View<Action> {
    let document = kind == Kind::Documents;
    let (key, text) = if document {
        ("knowledge-empty-documents", "No documents match yet.")
    } else {
        (
            "knowledge-empty-sources",
            "Save a web source to cite it later.",
        )
    };
    let theme = appearance::theme();
    let ink = theme.secondary.foreground.unwrap_or(theme.selection);
    let message = row([
        icon(document, ink).width(16).height(16),
        label(key, text).control_style(ControlStyle {
            text: TextStyle {
                size: if narrow { 12 } else { 13 },
                ..preview(theme)
            },
            wrap_label: true,
            ..Default::default()
        }),
    ])
    .gap(12)
    .padding_xy(12, 4)
    .center_items()
    .background(appearance::overlay(theme.window, theme.surface, 30))
    .corner_radius(7);
    let card = column([message])
        .padding(1)
        .corner_radius(8)
        .height(46)
        .background(appearance::card_ring(theme.window));
    let head = if narrow { SHORT_HEADER } else { HEADER };
    column([heading(kind, "0", theme).height(head), card])
        .gap(0)
        .height(head + 46)
}

impl State {
    pub(in crate::dock::library) fn source_browser(
        &self,
        wide: bool,
        with_sidebar: bool,
    ) -> Option<View<Action>> {
        self.split_visible.set(wide);
        wide.then(|| self.browser_column(with_sidebar))
    }

    pub(super) fn browser_column(&self, with_sidebar: bool) -> View<Action> {
        let theme = appearance::theme();
        let content = self
            .result_column(false, with_sidebar)
            .padding_xy(20, 20)
            .background(theme.window);
        row([
            content,
            spacer()
                .background(appearance::card_ring(theme.window))
                .width(1),
        ])
        .gap(0)
        .width(320)
    }

    pub(in crate::dock::library) fn results(
        &self,
        width: f64,
        height: f64,
        with_sidebar: bool,
    ) -> View<Action> {
        let content = self.result_column(width < 540. || height < 500., with_sidebar);
        if width > f64::from(WIDTH) {
            row([spacer(), content.width(WIDTH), spacer()]).gap(0)
        } else {
            content
        }
    }
    fn result_column(&self, narrow: bool, with_sidebar: bool) -> View<Action> {
        let mut controls = vec![self.search_field().height(32).no_shrink()];
        if !with_sidebar {
            controls.extend([
                spacer().height(6),
                row(self.filters(false)).gap(4).height(32).no_shrink(),
            ]);
        }
        let documents = self.kind != Kind::Sources;
        let sources = self.kind != Kind::Documents;
        let trailing = sources && self.sources.matches.is_empty();
        if documents && self.documents.matches.is_empty() {
            controls.push(empty(Kind::Documents, narrow).no_shrink());
        }
        let rows = if narrow {
            self.compact_rows.as_deref()
        } else {
            self.rows.as_ref()
        };
        let matches = rows.filter(|rows| !rows.items().is_empty());
        if let Some(rows) = matches {
            let name = format!("Knowledge results, {}", self.match_count());
            let list = list_box(LIST, name, rows.clone(), |id| change(Edit::Open(id)))
                .background(appearance::theme().window);
            let list = if let Some(detail) = &self.detail {
                list.initial_selection(detail.row).active_row(detail.row)
            } else {
                list
            };
            controls.push(if trailing {
                let needed = (0..rows.items().len())
                    .map(|index| rows.cell_height_at(index).unwrap_or_default() + 2)
                    .sum::<u16>();
                list.height(needed)
            } else {
                list
            });
            self.append_pagers(&mut controls);
        }
        if trailing {
            controls.push(empty(Kind::Sources, narrow).no_shrink());
        }
        if trailing || matches.is_none() {
            controls.push(spacer());
        }
        column(controls).gap(0)
    }
}
