use super::*;
use bruhs_models::logic::{
    keybindings::{
        default_keybindings, parse_chord, when_syntax_ok, Chord, Keybinding, KeybindingEdit, Keymap,
    },
    settings_search::{normalize_search, rank},
};
use bruhs_models::num::ToIntSaturating;
use bruhs_ui::controls::overlay;
use bruhs_ui::shortcuts::{
    chord_caps, command_group, command_label, condition_label, GROUP_TITLES,
};
use peel::{input, CardStyle, Rgb, RowSearch, Shortcut, TextStyle};
use std::{cell::OnceCell, collections::BTreeMap, sync::Arc};

pub(super) const LINK: Key = "settings-keyboard";
pub(super) const TITLE: &str = "Keyboard shortcuts";
const LIST: Key = "keyboard-list";
const FILTER: Key = "keyboard-search";
const RECORD: Key = "keyboard-record";
const SHORTCUT_ROW_HEIGHT: u16 = 36;
const CARD_RULE: u16 = 1;
const CARD_RADIUS: u16 = 14;
const CONDITION_CAPTION_HEIGHT: u16 = 18;
const SECTION_GAP: u16 = 26;
const SECTION_TITLE_LINE: u16 = 20;
const SECTION_TITLE_GAP: u16 = 5;
const LABEL_LINE: u16 = 16;
const SECTION_TITLE_HEIGHT: u16 = SECTION_GAP + SECTION_TITLE_LINE + SECTION_TITLE_GAP;
const SECTION_TITLE_INSET: u16 = 14;
const ROW_LEADING_INSET: u16 = 11;
const ROW_TRAILING_INSET: u16 = 15;
const OPTIONS_WIDTH: u16 = 24;
const OPTIONS_GAP: u16 = 13;
const OPTIONS_DOT: u16 = 2;
const OPTIONS_DOT_GAP: u16 = 3;
const KEYCAP_TOP: u16 = 6;
const TOOLBAR_HEIGHT: u16 = 32;
const OR_TOP_INSET: u16 = 4;
const CAPTION_CHAR_WIDTH: u16 = 8;
const CAPTION_TEXT: u16 = 12;
const CAPTION_DROP: u16 = 2;
const UNSET: &str = "Set shortcut";
const OR_SEPARATOR_WIDTH: u16 = 29;
const FILE: Key = "keyboard-file";
const FILE_OPEN: Key = "keyboard-file-open";
const FILE_SAVE: Key = "keyboard-file-save";
const FILE_LABEL: &str = "Open keybindings.json";
const FIELD_HEIGHT: u16 = 32;
const TOOL_GAP: u16 = 8;
const FIELD_PADDING: (u16, u16) = (10, 8);
const PAGE_WIDTH: u16 = 704;
const CARD_MARGIN: u16 = 20;
const WIDE_CARDS: bool = cfg!(target_os = "macos");
pub(super) const COMMAND_BASE: u64 = 100;

/// The desktop's `keybindings.json`. Calls run on a worker thread.
pub trait KeymapFile: Send + Sync {
    /// Open the file with the system, writing `rules` first when there is
    /// no file. Returns the file's rules when it was edited outside the app.
    fn open(&self, rules: &[Keybinding]) -> Result<Option<Vec<Keybinding>>, String>;
    /// Write an in-app edit to a file in use that is unchanged on disk.
    fn save(&self, rules: &[Keybinding]) -> Result<(), String>;
}

pub(crate) struct Shortcuts {
    pub(crate) map: Keymap,
    rules: Arc<Vec<Keybinding>>,
    local: bool,
    catalog: OnceCell<Vec<Command>>,
}

struct Command {
    index: usize,
    indices: Vec<usize>,
    title: String,
    terms: String,
}

impl Shortcuts {
    pub(crate) fn new(rules: Vec<Keybinding>) -> Self {
        Self {
            map: Keymap::desktop(rules.clone()),
            rules: Arc::new(rules),
            local: false,
            catalog: OnceCell::new(),
        }
    }

    pub(crate) fn custom(rules: Vec<Keybinding>) -> Self {
        Self {
            local: true,
            ..Self::new(rules)
        }
    }

    pub(super) fn rules(&self) -> &Arc<Vec<Keybinding>> {
        &self.rules
    }

    pub(crate) fn saved(&self) -> Option<Arc<Vec<Keybinding>>> {
        self.local.then(|| self.rules.clone())
    }

    fn commands(&self) -> &[Command] {
        self.catalog.get_or_init(|| {
            let mut all = BTreeMap::new();
            for (index, rule) in self.rules.iter().enumerate() {
                let cmd = all.entry(&rule.command).or_insert_with(|| Command {
                    index,
                    indices: vec![],
                    title: command_label(&rule.command),
                    terms: rule.command.clone(),
                });
                cmd.indices.push(index);
                cmd.terms.push(' ');
                cmd.terms.push_str(&terms(rule));
            }
            let mut commands: Vec<_> = all.into_values().collect();
            commands.sort_by_key(|cmd| {
                (
                    bruhs_ui::shortcuts::command_group(&self.rules[cmd.index].command),
                    cmd.index,
                )
            });
            commands
        })
    }

    pub(super) fn settings_hits(&self, query: &str, hits: &mut Vec<(u8, u64, String)>) {
        for command in self.commands() {
            if let Some(score) = rank(query, &command.title, None, [TITLE; 2], &command.terms) {
                hits.push((
                    score,
                    COMMAND_BASE + command.index as u64,
                    command.title.clone(),
                ));
            }
        }
    }
}

pub(super) fn display(raw: &str) -> String {
    if raw.is_empty() {
        return "Unassigned".into();
    }
    let Some(chord) = parse_chord(raw, cfg!(target_os = "macos")) else {
        return raw.into();
    };
    let mut parts = Vec::new();
    if chord.ctrl {
        parts.push("Ctrl");
    }
    if chord.alt {
        parts.push(if cfg!(target_os = "macos") {
            "Option"
        } else {
            "Alt"
        });
    }
    if chord.shift {
        parts.push("Shift");
    }
    if chord.command {
        parts.push("Cmd");
    }
    let key = chord.key.to_uppercase();
    parts.push(&key);
    parts.join("+")
}

fn terms(rule: &Keybinding) -> String {
    let named = rule.key.replace(
        "mod",
        if cfg!(target_os = "macos") {
            "cmd"
        } else {
            "ctrl"
        },
    );
    let readable = display(&rule.key);
    let symbols = readable
        .replace("Ctrl+", "⌃")
        .replace("Option+", "⌥")
        .replace("Shift+", "⇧")
        .replace("Cmd+", "⌘");
    let when = rule.when.as_deref().unwrap_or("");
    format!(
        "{} {named} {readable} {symbols} {when} {}",
        rule.key,
        condition_label(when)
    )
}

fn caps(raw: &str) -> Option<(Vec<String>, String)> {
    let mac = cfg!(target_os = "macos");
    parse_chord(raw, mac).map(|chord| chord_caps(&chord, mac))
}

fn line_height(item: &Item) -> u16 {
    SHORTCUT_ROW_HEIGHT
        + if item.detail.is_some() {
            CONDITION_CAPTION_HEIGHT
        } else {
            0
        }
}

fn row_height(item: &Item) -> u16 {
    line_height(item)
        + CARD_RULE
        + if item.leading.is_some() {
            SECTION_TITLE_HEIGHT + CARD_RULE
        } else {
            0
        }
}

fn options_dots(color: Rgb) -> View<()> {
    let dot = || {
        spacer()
            .width(OPTIONS_DOT)
            .height(OPTIONS_DOT)
            .background(color)
            .corner_radius(OPTIONS_DOT / 2)
    };
    let gap = || spacer().width(OPTIONS_DOT_GAP);
    let inset = (OPTIONS_WIDTH - 3 * OPTIONS_DOT - 2 * OPTIONS_DOT_GAP) / 2;
    column([
        spacer().height((24 - OPTIONS_DOT) / 2),
        row([
            spacer().width(inset),
            dot(),
            gap(),
            dot(),
            gap(),
            dot(),
            spacer(),
        ])
        .gap(0)
        .height(OPTIONS_DOT),
    ])
    .gap(0)
    .height(24)
}

pub(super) fn section_cards() -> CardStyle {
    let palette = appearance::prose().palette;
    let fill = Rgb::from_hex(palette.surface[1]);
    let ink = if appearance::theme().dark {
        Rgb(255, 255, 255)
    } else {
        Rgb(0, 0, 0)
    };
    CardStyle {
        fill,
        ring: overlay(fill, ink, 5),
        divider: overlay(fill, Rgb::from_hex(palette.surface[2]), 70),
        radius: CARD_RADIUS,
        max_width: if WIDE_CARDS { PAGE_WIDTH } else { 0 },
        margin: if WIDE_CARDS { CARD_MARGIN } else { 0 },
    }
}

fn command_shortcuts_cell(item: &Item, theme: peel::Theme, rules: &[Keybinding]) -> View<()> {
    let controls = appearance::controls();
    let captioned = item.detail.is_some();
    let caption = TextStyle {
        size: CAPTION_TEXT,
        foreground: Some(Rgb::from_hex(appearance::prose().palette.text[3])),
        ..theme.body
    };
    let command = usize::try_from(item.id)
        .ok()
        .and_then(|i| rules.get(i))
        .map(|rule| rule.command.as_str());
    let mut keys = Vec::new();
    let mut widths = Vec::new();
    for (n, rule) in rules
        .iter()
        .filter(|rule| Some(rule.command.as_str()) == command)
        .enumerate()
    {
        if n > 0 {
            let or = label("keyboard-or", "or").control_style(ControlStyle {
                text: caption,
                centered: true,
                ..Default::default()
            });
            keys.push(
                column([spacer().height(OR_TOP_INSET), or.height(24 - OR_TOP_INSET)])
                    .gap(0)
                    .width(OR_SEPARATOR_WIDTH),
            );
            widths.push(OR_SEPARATOR_WIDTH);
        }
        let (group, group_width) = match caps(&rule.key) {
            Some((caps, _)) => {
                let w = caps
                    .iter()
                    .map(|cap| bruhs_ui::controls::Controls::keycap_width(cap) + 4)
                    .sum::<u16>()
                    - 4;
                let caps = caps.iter().map(|cap| controls.keycap("keyboard-cap", cap));
                (row(caps).gap(4), w)
            }
            None => {
                let text = if rule.key.is_empty() {
                    UNSET
                } else {
                    &rule.key
                };
                let w = u16::try_from(text.chars().count()).unwrap_or(32) * 8 + 8;
                (
                    row([column([
                        spacer().height((24 - LABEL_LINE) / 2),
                        label("keyboard-unset", text)
                            .control_style(ControlStyle {
                                text: theme.secondary,
                                trailing: true,
                                ..Default::default()
                            })
                            .height(LABEL_LINE),
                    ])
                    .gap(0)]),
                    w,
                )
            }
        };
        let group = group.width(group_width).height(24);
        widths.push(if captioned {
            let scope = rule
                .when
                .as_deref()
                .filter(|w| !w.is_empty())
                .map(condition_label);
            let scope_width = scope.map_or(0, |s| {
                u16::try_from(s.chars().count()).unwrap_or(48) * CAPTION_CHAR_WIDTH + 4
            });
            let w = group_width.max(scope_width);
            let under = match scope {
                Some(scope) => label("keyboard-when", scope).control_style(ControlStyle {
                    text: caption,
                    trailing: true,
                    ..Default::default()
                }),
                None => spacer(),
            };
            keys.push(
                column([
                    row([spacer(), group]).height(24),
                    spacer().height(CAPTION_DROP),
                    under.height(CONDITION_CAPTION_HEIGHT - CAPTION_DROP),
                ])
                .gap(0)
                .width(w),
            );
            w
        } else {
            keys.push(group);
            group_width
        });
    }
    let width = widths.iter().sum::<u16>();
    let height = line_height(item);
    let title_top = (height - LABEL_LINE) / 2;
    let options = options_dots(Rgb::from_hex(appearance::prose().palette.text[3]));
    let line = row([
        spacer().width(ROW_LEADING_INSET),
        column([
            spacer().height(title_top),
            label("action", item.label.as_ref())
                .control_style(ControlStyle {
                    text: theme.body,
                    ..Default::default()
                })
                .height(24),
        ])
        .gap(0),
        column([
            spacer().height(KEYCAP_TOP),
            row(keys).gap(0).height(height - KEYCAP_TOP),
        ])
        .gap(0)
        .width(width),
        spacer().width(OPTIONS_GAP),
        column([spacer().height((height - 24) / 2), options])
            .gap(0)
            .width(OPTIONS_WIDTH),
        spacer().width(ROW_TRAILING_INSET),
    ])
    .gap(0)
    .height(height);
    let edge = || spacer().height(CARD_RULE);
    match item.leading.as_deref() {
        Some(title) => column([
            spacer().height(SECTION_GAP),
            label("keyboard-section", title)
                .control_style(ControlStyle {
                    text: TextStyle {
                        foreground: Some(Rgb::from_hex(appearance::prose().palette.text[0])),
                        ..theme.body
                    },
                    ..Default::default()
                })
                .height(SECTION_TITLE_LINE)
                .padding_xy(SECTION_TITLE_INSET, 0),
            spacer().height(SECTION_TITLE_GAP),
            edge(),
            line,
            edge(),
        ])
        .gap(0),
        None => column([line, edge()]).gap(0),
    }
}

fn centered(view: View<Action>, inset: u16) -> View<Action> {
    column([view.width(PAGE_WIDTH)])
        .gap(0)
        .center_items()
        .padding_xy(inset, 0)
}

fn record_key(press: Shortcut) -> Option<String> {
    let mut key = String::from(if press.primary { "mod+" } else { "" });
    if press.alt {
        key.push_str("alt+");
    }
    if press.shift {
        key.push_str("shift+");
    }
    key.push_str(press.key.name(&mut [0; 4])?);
    Some(key)
}

#[derive(Clone)]
pub(crate) enum Edit {
    Filter(String),
    Select(u64),
    New,
    Another,
    Next,
    Record,
    Key(String),
    When(String),
    Save,
    Cancel,
    Reset,
    Remove,
    OpenFile,
    FileOpened(Result<Option<Vec<Keybinding>>, String>),
    FileSaved(Result<(), String>),
}

fn change(edit: Edit) -> Action {
    action(Event::Keyboard(edit))
}

impl Command {
    fn matching_index(&self, rules: &[Keybinding], query: &str) -> usize {
        if query.is_empty() || self.indices.len() == 1 {
            return self.index;
        }
        let query = normalize_search(query);
        self.indices
            .iter()
            .copied()
            .find(|&i| {
                let rule = &rules[i];
                let fields =
                    normalize_search(&format!("{} {} {}", self.title, rule.command, terms(rule)));
                query.split_whitespace().all(|word| fields.contains(word))
            })
            .unwrap_or(self.index)
    }

    fn row(&self, rules: &[Keybinding]) -> Item {
        let mut scopes = Vec::new();
        let keys = self
            .indices
            .iter()
            .map(|&index| {
                let rule = &rules[index];
                if let Some(when) = rule.when.as_deref().filter(|w| !w.is_empty()) {
                    let scope = condition_label(when);
                    if !scopes.contains(&scope) {
                        scopes.push(scope);
                    }
                }
                match caps(&rule.key) {
                    Some((caps, _)) if cfg!(target_os = "macos") => caps.concat(),
                    Some((caps, _)) => caps.join("+"),
                    None if rule.key.is_empty() => UNSET.into(),
                    None => rule.key.clone(),
                }
            })
            .collect::<Vec<_>>()
            .join(" or ");
        let item = Item::new(self.index as u64, self.title.as_str()).trailing(keys);
        if scopes.is_empty() {
            item
        } else {
            item.detail(scopes.join(", "))
        }
    }
}

struct Draft {
    index: usize,
    new: bool,
    original: Option<Keybinding>,
    alternates: Vec<usize>,
    recording: bool,
    key: String,
    when: String,
}

impl Draft {
    fn new(index: usize, rules: &[Keybinding], new: bool) -> Self {
        let rule = &rules[index];
        let original = if new {
            None
        } else {
            let nth = rules[..index]
                .iter()
                .filter(|r| r.command == rule.command)
                .count();
            default_keybindings()
                .into_iter()
                .filter(|r| r.command == rule.command)
                .nth(nth)
        };
        Self {
            index,
            new,
            original,
            alternates: if new {
                vec![]
            } else {
                rules
                    .iter()
                    .enumerate()
                    .filter_map(|(i, r)| (r.command == rule.command).then_some(i))
                    .collect()
            },
            recording: false,
            key: if new { String::new() } else { rule.key.clone() },
            when: if new {
                String::new()
            } else {
                rule.when.clone().unwrap_or_default()
            },
        }
    }

    fn proposal(&self, rules: &[Keybinding]) -> Result<(Keybinding, Chord), &'static str> {
        let key = self.key.trim();
        if key.is_empty() {
            return Err("Record a shortcut or type a key combination.");
        }
        let Some(chord) = parse_chord(key, cfg!(target_os = "macos")) else {
            return Err("Enter a shortcut with one key.");
        };
        if key.len() > 256
            || key.split('+').any(|part| part.trim().is_empty())
            || !(matches!(
                chord.key.as_str(),
                "up" | "down"
                    | "space"
                    | "left"
                    | "right"
                    | "escape"
                    | "enter"
                    | "backspace"
                    | "delete"
                    | "insert"
                    | "tab"
                    | "home"
                    | "end"
                    | "pageup"
                    | "pagedown"
            ) || chord
                .key
                .strip_prefix('f')
                .and_then(|v| v.parse::<u8>().ok())
                .is_some_and(|n| (1..=24).contains(&n))
                || (chord.key.chars().count() == 1 && !chord.key.contains(char::is_control)))
        {
            return Err("Enter a valid shortcut.");
        }
        let when = self.when.trim();
        if when.len() > 1024 || !when_syntax_ok(when) {
            return Err("Check the condition and its variable names.");
        }
        let rule = Keybinding {
            command: rules[self.index].command.clone(),
            key: key.into(),
            when: (!when.is_empty()).then(|| when.into()),
        };
        if rules
            .iter()
            .enumerate()
            .any(|(i, r)| (i != self.index || self.new) && *r == rule)
        {
            return Err("This command already has that shortcut and condition.");
        }
        Ok((rule, chord))
    }

    fn message(
        &self,
        map: &Keymap,
        proposal: &Result<(Keybinding, Chord), &'static str>,
    ) -> String {
        if self.recording {
            return if cfg!(target_os = "macos") {
                "Press a shortcut with Command or Option."
            } else {
                "Press a shortcut with Ctrl or Alt."
            }
            .into();
        }
        let (rule, target) = match proposal {
            Ok(pair) => pair,
            Err(e) => return (*e).into(),
        };
        let mac = cfg!(target_os = "macos");
        let primary = target.command == mac && target.ctrl != mac;
        let calendar = Sidebar::calendar_key(&rule.command).is_some()
            && !target.command
            && !target.ctrl
            && !target.shift
            && !target.alt
            && target.key.len() == 1;
        if !target.command && !target.ctrl && target.alt {
            return "Alt shortcuts leave text editing to the system.".into();
        }
        if !primary && !calendar {
            return if mac {
                "Peel needs Command or Option for this shortcut."
            } else {
                "Peel needs Ctrl or Alt for this shortcut."
            }
            .into();
        }
        if let Some(command) = map.sharing(target, (!self.new).then_some(self.index)) {
            return format!(
                "Also used by {}. The last matching rule wins.",
                command_label(command)
            );
        }
        "Leave the condition blank to use the shortcut everywhere.".into()
    }
}

pub(super) struct Keyboard {
    query: String,
    list: RowSearch,
    sectioned: Rows,
    rules: Arc<Vec<Keybinding>>,
    choosing: bool,
    draft: Option<Draft>,
    file_error: Option<String>,
}

impl Keyboard {
    fn new(bindings: &Shortcuts, query: String, choosing: bool) -> Self {
        let mut commands: Vec<_> = bindings.commands().iter().collect();
        if choosing {
            commands.sort_by_key(|cmd| &cmd.title);
        }
        let rows = Rows::new(commands.iter().map(|cmd| {
            if choosing {
                Item::new(cmd.index as u64, cmd.title.as_str())
            } else {
                cmd.row(&bindings.rules)
            }
        }))
        .expect("distinct keyboard rows");
        let rows = if choosing {
            rows
        } else {
            let rules = bindings.rules.clone();
            rows.with_variable_cells(SHORTCUT_ROW_HEIGHT, row_height, move |item, theme| {
                command_shortcuts_cell(item, theme, &rules)
            })
            .with_headers(|item| {
                if item.leading.is_some() {
                    SECTION_TITLE_HEIGHT
                } else {
                    0
                }
            })
            .with_cards(section_cards())
        };
        let mut commands = commands.into_iter();
        let mut list = rows.searchable(normalize_search, |_| {
            let cmd = commands.next().expect("one field per keyboard row");
            format!("{} {}", cmd.title, cmd.terms)
        });
        list.set_query(&query);
        let mut page = Self {
            query,
            sectioned: list.rows().clone(),
            list,
            rules: bindings.rules.clone(),
            choosing,
            draft: None,
            file_error: None,
        };
        page.title_first_row_of_each_group();
        page
    }

    fn rows(&self) -> &Rows {
        &self.sectioned
    }

    fn filter(&mut self, query: &str) {
        if self.list.set_query(query) {
            self.title_first_row_of_each_group();
        }
    }

    fn title_first_row_of_each_group(&mut self) {
        if self.choosing {
            self.sectioned = self.list.rows().clone();
            return;
        }
        let rules = &self.rules;
        let mut last = None;
        self.sectioned = self.list.rows().map_items(|item| {
            let group = usize::try_from(item.id)
                .ok()
                .and_then(|i| rules.get(i))
                .map(|rule| command_group(&rule.command));
            let next = item.clone();
            if group == last {
                return next;
            }
            last = group;
            match group.and_then(|g| GROUP_TITLES.get(g)) {
                Some(title) => next.leading(*title),
                None => next,
            }
        });
    }

    pub(super) fn cancel(&self) -> Option<Action> {
        (self.draft.is_some() || self.choosing).then(|| change(Edit::Cancel))
    }
}

impl Dock {
    pub(crate) fn record_key(&self, shortcut: Shortcut) -> Option<Action> {
        self.keyboard
            .as_ref()?
            .draft
            .as_ref()?
            .recording
            .then_some(())?;
        Some(change(Edit::Key(record_key(shortcut)?)))
    }
}

impl Sidebar {
    pub(super) fn open_keyboard(&mut self, origin: Key, id: u64, cx: &mut Context<Action>) {
        let entry = id
            .checked_sub(COMMAND_BASE)
            .and_then(|n| usize::try_from(n).ok())
            .and_then(|i| self.keybindings.rules.get(i).map(|rule| (i, rule)));
        let query = entry
            .map(|(_, rule)| command_label(&rule.command))
            .unwrap_or_default();
        let mut keyboard = Keyboard::new(&self.keybindings, query, false);
        if let Some((i, _)) = entry {
            keyboard.draft = Some(Draft::new(i, &self.keybindings.rules, false));
            cx.focus(RECORD);
        } else {
            cx.focus(LINK);
        }
        self.dock.overlay = Overlay::Keyboard(origin);
        self.dock.keyboard = Some(keyboard);
    }

    pub(super) fn keyboard_event(&mut self, edit: Edit, cx: &mut Context<Action>) {
        let edit = match edit {
            Edit::OpenFile => {
                if let Some(file) = self.dock.keymap.clone() {
                    let rules = self.keybindings.rules.clone();
                    cx.latest(FILE_OPEN, move || {
                        change(Edit::FileOpened(file.open(&rules)))
                    });
                }
                return;
            }
            Edit::FileOpened(Ok(Some(rules))) => {
                let removed = (0..self.keybindings.rules.len()).rev();
                self.keybindings = Shortcuts::custom(rules);
                if let Some(page) = &mut self.dock.keyboard {
                    let query = std::mem::take(&mut page.query);
                    *page = Keyboard::new(&self.keybindings, query, false);
                }
                self.shortcuts_saved(removed, false, cx);
                return;
            }
            Edit::FileOpened(result) => Edit::FileSaved(result.map(|_| ())),
            edit => edit,
        };
        let Some(page) = &mut self.dock.keyboard else {
            return;
        };
        let rules = &self.keybindings.rules;
        let mut replacement = None;
        match edit {
            Edit::Filter(query) if page.draft.is_none() => {
                page.filter(&query);
                page.query = query;
                if let Some(first) = page.rows().items().first() {
                    cx.select(LIST, first.id);
                }
            }
            Edit::New if !page.choosing && page.draft.is_none() => {
                *page = Keyboard::new(&self.keybindings, String::new(), true);
                cx.focus(FILTER);
            }
            Edit::Select(key) if page.draft.is_none() && page.rows().position(key).is_some() => {
                let index = usize::try_from(key).expect("keyboard index");
                let index = self
                    .keybindings
                    .commands()
                    .iter()
                    .find(|cmd| cmd.index == index)
                    .map_or(index, |cmd| cmd.matching_index(rules, &page.query));
                page.draft = Some(Draft::new(index, rules, page.choosing));
                cx.focus(RECORD);
            }
            Edit::FileSaved(result) => page.file_error = result.err(),
            Edit::Cancel => {
                if let Some(draft) = page.draft.take() {
                    cx.select(
                        LIST,
                        draft.alternates.first().copied().unwrap_or(draft.index) as u64,
                    );
                    cx.focus(LIST);
                } else if page.choosing {
                    *page = Keyboard::new(&self.keybindings, String::new(), false);
                    cx.focus("keyboard-new");
                }
            }
            _ => {
                let Some(draft) = &mut page.draft else {
                    return;
                };
                let before = &rules[draft.index];
                let edit = match edit {
                    Edit::Next if draft.alternates.len() > 1 => {
                        let Some(pos) = draft.alternates.iter().position(|&i| i == draft.index)
                        else {
                            return;
                        };
                        let index = draft.alternates[(pos + 1) % draft.alternates.len()];
                        *draft = Draft::new(index, rules, false);
                        cx.focus(RECORD);
                        return;
                    }
                    Edit::Another if !draft.new => {
                        *draft = Draft::new(draft.index, rules, true);
                        cx.focus(RECORD);
                        return;
                    }
                    Edit::Record => {
                        draft.recording = !draft.recording;
                        cx.focus(RECORD);
                        return;
                    }
                    Edit::Key(value) => {
                        if draft.recording {
                            cx.focus("keyboard-when");
                        }
                        draft.key = value;
                        draft.recording = false;
                        return;
                    }
                    Edit::When(value) => {
                        draft.when = value;
                        draft.recording = false;
                        return;
                    }
                    Edit::Save if !draft.recording => {
                        let Ok((rule, _)) = draft.proposal(rules) else {
                            return;
                        };
                        KeybindingEdit::Upsert {
                            rule,
                            replace: (!draft.new).then(|| before.clone()),
                        }
                    }
                    Edit::Reset => {
                        let Some(rule) = draft.original.clone() else {
                            return;
                        };
                        KeybindingEdit::Upsert {
                            rule,
                            replace: Some(before.clone()),
                        }
                    }
                    Edit::Remove if !draft.new => KeybindingEdit::Remove {
                        rule: before.clone(),
                    },
                    _ => return,
                };
                let mut next = rules.as_ref().clone();
                if edit.apply(&mut next).is_err() {
                    return;
                }
                let removed = (next.len() < rules.len()).then(|| {
                    rules
                        .iter()
                        .position(|r| r == before)
                        .expect("bound command")
                });
                replacement = Some((next, removed));
            }
        }
        if let Some((next, removed)) = replacement {
            self.keybindings = Shortcuts::custom(next);
            let query = if page.choosing {
                String::new()
            } else {
                std::mem::take(&mut page.query)
            };
            *page = Keyboard::new(&self.keybindings, query, false);
            cx.focus(if page.rows().items().is_empty() {
                FILTER
            } else {
                LIST
            });
            self.shortcuts_saved(removed, true, cx);
        }
    }

    pub(super) fn shortcuts_saved(
        &mut self,
        removed: impl IntoIterator<Item = usize>,
        file: bool,
        cx: &mut Context<Action>,
    ) {
        if let Some(copy) = &mut self.workspace_copy {
            copy.save_shortcuts(self.keybindings.rules.clone(), removed, cx);
        }
        self.schedule_checkpoint(cx, false);
        if let Some(keymap) = self.dock.keymap.clone().filter(|_| file) {
            let rules = self.keybindings.rules.clone();
            cx.latest(FILE_SAVE, move || {
                change(Edit::FileSaved(keymap.save(&rules)))
            });
        }
    }

    pub(super) fn keyboard_page(&self, height: f64, inset: u16) -> View<Action> {
        let page = self.dock.keyboard.as_ref().expect("open keyboard settings");
        let rules = &self.keybindings.rules;
        if let Some(draft) = &page.draft {
            let rule = &rules[draft.index];
            let proposed = draft.proposal(rules);
            let message = draft.message(&self.keybindings.map, &proposed);
            let valid = proposed.is_ok_and(|(next, _)| next != *rule) && !draft.recording;
            let cancel = change(Edit::Cancel);
            let mut content = vec![
                heading("keyboard-title", command_label(&rule.command)).height(30),
                row([
                    input("keyboard-key", "Shortcut", &draft.key, |text| {
                        change(Edit::Key(text))
                    })
                    .on_cancel(cancel.clone())
                    .select_on_focus(),
                    button(
                        RECORD,
                        if draft.recording {
                            "Stop recording"
                        } else {
                            "Record"
                        },
                        change(Edit::Record),
                    )
                    .width(126),
                ])
                .height(34),
                label("keyboard-when-title", "When").height(22),
                input(
                    "keyboard-when",
                    "Condition (optional)",
                    &draft.when,
                    |text| change(Edit::When(text)),
                )
                .on_submit(change(Edit::Save))
                .on_cancel(cancel.clone())
                .height(32),
                label("keyboard-feedback", message).height(48),
                row([
                    button("keyboard-cancel", "Cancel", cancel),
                    button("keyboard-save", "Save", change(Edit::Save)).enabled(valid),
                ])
                .height(34),
            ];
            if draft.alternates.len() > 1 {
                let pos = draft
                    .alternates
                    .iter()
                    .position(|&i| i == draft.index)
                    .unwrap_or_default()
                    + 1;
                content.insert(
                    1,
                    button(
                        "keyboard-next",
                        format!("Next shortcut ({pos} of {})", draft.alternates.len()),
                        change(Edit::Next),
                    )
                    .height(32),
                );
            }
            if !draft.new {
                content.push(
                    row([
                        button("keyboard-add", "Add another", change(Edit::Another)),
                        button("keyboard-reset", "Reset", change(Edit::Reset))
                            .enabled(draft.original.as_ref().is_some_and(|r| r != rule)),
                        button("keyboard-remove", "Remove", change(Edit::Remove))
                            .enabled(!rule.key.is_empty()),
                    ])
                    .height(34),
                );
            }
            return centered(column(content).gap(8), inset);
        }
        let mut field = input(
            FILTER,
            if page.choosing {
                "Choose a command"
            } else {
                "Search shortcuts"
            },
            &page.query,
            |text| change(Edit::Filter(text)),
        )
        .select_on_focus();
        if !page.query.is_empty() {
            field = field.on_cancel(change(Edit::Filter(String::new())));
        }
        let rows = page.rows();
        let list = if rows.items().is_empty() {
            label("keyboard-empty", "No matching commands")
        } else {
            field = field.navigates(LIST);
            let list = list_box(LIST, TITLE, rows.clone(), |key| change(Edit::Select(key)))
                .wrap_navigation();
            if page.query.is_empty() && !page.choosing {
                list.without_default_selection()
            } else {
                list
            }
        };
        let controls = appearance::controls();
        let surface = appearance::theme().window;
        let outline = bruhs_ui::controls::ButtonStyle::Outline;
        let field = field.height(FIELD_HEIGHT).control_style(ControlStyle {
            text_padding: Some(FIELD_PADDING),
            ..appearance::field_style(false, Some(surface))
        });
        let mut tools = vec![field];
        if page.choosing {
            tools.push(controls.small_button(
                "keyboard-back",
                "Back",
                None,
                change(Edit::Cancel),
                outline,
                surface,
            ));
        } else {
            tools.push(controls.small_button(
                "keyboard-new",
                "Add shortcut",
                Some(appearance::icon(icons::PLUS, "").bytes),
                change(Edit::New),
                outline,
                surface,
            ));
            tools.push(
                controls
                    .small_icon(
                        FILE,
                        FILE_LABEL,
                        appearance::icon(icons::FILE_TEXT, "").bytes,
                        change(Edit::OpenFile),
                        outline,
                        surface,
                    )
                    .enabled(self.dock.keymap.is_some()),
            );
            if let Some(restore) = settings::restore_button(rules) {
                tools.push(restore);
            }
        }
        let toolbar = row(tools)
            .center_items()
            .gap(TOOL_GAP)
            .height(TOOLBAR_HEIGHT);
        let mut parts = vec![toolbar];
        let mut above = TOOLBAR_HEIGHT;
        if let Some(error) = &page.file_error {
            above += TOOL_GAP + LABEL_LINE;
            parts.push(
                label("keyboard-file-error", error.as_str())
                    .control_style(ControlStyle {
                        text: appearance::small_label(),
                        ..Default::default()
                    })
                    .height(LABEL_LINE),
            );
        }
        let sectioned = !page.choosing && !rows.items().is_empty();
        if !(sectioned && WIDE_CARDS) {
            parts.push(list);
            let gap = if sectioned && page.file_error.is_none() {
                0
            } else {
                TOOL_GAP
            };
            return centered(column(parts).gap(gap), inset);
        }
        let room = (height - f64::from(above)).max(1.) - 1.;
        let list = row([list.height(room.to_u16_saturating())]).center_items();
        column([
            centered(column(parts).gap(TOOL_GAP), inset).height(above),
            list,
        ])
        .gap(0)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use peel::{Input, Session};
    fn page() -> Session<Sidebar> {
        let mut ui = Session::new(Sidebar::fixture(), 1100., 720.);
        assert!(ui
            .take_requests()
            .iter()
            .all(|request| request.delay().is_some()));
        assert!(ui.input("settings", Input::Activate));
        assert!(ui.input(LINK, Input::Activate));
        ui
    }
    fn find(ui: &mut Session<Sidebar>, q: &str) {
        assert!(ui.input(FILTER, Input::Edit(q.into())));
        assert!(ui.input(FILTER, Input::Activate));
        assert_eq!(ui.take_focus(), Some(RECORD));
    }

    #[derive(Default)]
    struct Disk {
        edited: std::sync::Mutex<Option<Vec<Keybinding>>>,
        saved: std::sync::Mutex<Vec<Vec<Keybinding>>>,
        opened: std::sync::Mutex<Vec<usize>>,
        broken: bool,
    }

    impl KeymapFile for Disk {
        fn open(&self, rules: &[Keybinding]) -> Result<Option<Vec<Keybinding>>, String> {
            if self.broken {
                return Err("Couldn’t open keybindings.json.".into());
            }
            self.opened.lock().unwrap().push(rules.len());
            Ok(self.edited.lock().unwrap().take())
        }

        fn save(&self, rules: &[Keybinding]) -> Result<(), String> {
            self.saved.lock().unwrap().push(rules.to_vec());
            Ok(())
        }
    }

    fn with_disk(disk: Arc<Disk>) -> Session<Sidebar> {
        let mut model = Sidebar::fixture();
        model.dock.keymap = Some(disk);
        let mut ui = Session::new(model, 1100., 720.);
        ui.take_requests();
        assert!(ui.input("settings", Input::Activate));
        assert!(ui.input(LINK, Input::Activate));
        ui
    }

    fn settle(ui: &mut Session<Sidebar>) {
        for request in ui.take_requests() {
            if request.delay().is_none() {
                assert!(ui.complete(request.run().unwrap()));
            }
        }
    }

    #[test]
    fn keybindings_file_opens_on_the_desktop_and_loads_outside_edits() {
        let mut ui = page();
        assert!(ui.node(FILE).is_some());
        assert!(!ui.input(FILE, Input::Activate), "a snapshot has no file");
        let disk = Arc::new(Disk::default());
        let mut ui = with_disk(disk.clone());
        let count = ui.model().keybindings.rules.len();
        assert!(ui.input(FILE, Input::Activate));
        settle(&mut ui);
        assert_eq!(*disk.opened.lock().unwrap(), [count]);
        assert!(ui.model().keybindings.saved().is_none());
        let mut edited = default_keybindings();
        edited.retain(|rule| rule.command != "thread.pin");
        *disk.edited.lock().unwrap() = Some(edited.clone());
        assert!(ui.input(FILE, Input::Activate));
        settle(&mut ui);
        assert_eq!(ui.model().keybindings.saved().as_deref(), Some(&edited));
        assert!(ui.node("keyboard-restore").is_some());
        assert!(
            disk.saved.lock().unwrap().is_empty(),
            "loading never writes"
        );
        find(&mut ui, "Toggle sidebar");
        assert!(ui.input("keyboard-remove", Input::Activate));
        settle(&mut ui);
        let saved = disk.saved.lock().unwrap();
        assert_eq!(saved.len(), 1, "an in-app edit keeps the file in step");
        assert_eq!(Some(&saved[0]), ui.model().keybindings.saved().as_deref());
        assert_ne!(saved[0], edited);
    }

    #[test]
    fn keybindings_file_errors_stay_beside_the_toolbar() {
        let mut ui = with_disk(Arc::new(Disk {
            broken: true,
            ..Disk::default()
        }));
        assert!(ui.input(FILE, Input::Activate));
        settle(&mut ui);
        assert_eq!(
            ui.node("keyboard-file-error").unwrap().control.name(),
            "Couldn’t open keybindings.json."
        );
        assert!(ui.node(LIST).is_some());
        assert_eq!(
            ui.node(FILE).unwrap().control.accessibility_label(),
            Some(FILE_LABEL)
        );
    }

    #[test]
    fn keyboard_condition_recognizes_task_search_as_editable() {
        let mut ui = page();
        find(&mut ui, "Toggle sidebar");
        assert!(ui.input("keyboard-key", Input::Edit("mod+r".into())));
        assert!(ui.input("keyboard-when", Input::Edit("editableFocus".into())));
        assert!(ui.input("keyboard-save", Input::Activate));
        assert!(ui.dismiss_dialog());
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(1)));
        assert!(ui.input("task-new", Input::Activate));
        assert!(ui.input("task-title", Input::Edit("Read notes".into())));
        assert!(ui.input("task-create", Input::Activate));
        assert!(ui.input("task-search", Input::Edit("notes".into())));
        let key = Shortcut::character('r', false, false);
        assert!(!ui.shortcut(key, Some("task-new")));
        assert!(ui.shortcut(key, Some("task-search")));
        assert!(ui.press_shortcut(key, Some("task-search"), 15, false, |_| None));
        assert!(!ui.shortcut(key, Some("task-new")));
    }

    #[test]
    fn keyboard_undo_only_consumes_the_key_while_there_is_a_thread_change() {
        let mut ui = Session::new(Sidebar::fixture(), 1100., 720.);
        let undo = Shortcut::character('z', false, false);
        assert!(!ui.shortcut(undo, Some("draft")));
        assert!(ui.shortcut(Shortcut::character('s', true, false), Some("threads")));
        assert!(ui.node("undo-shelf").is_some());
        assert!(ui.shortcut(undo, Some("threads")));
        assert!(ui.node("undo-shelf").is_none());
        assert!(!ui.shortcut(undo, Some("draft")));
    }

    #[test]
    fn shortcut_sections_keep_command_identity_and_follow_the_first_match() {
        let mut ui = page();
        let rows = |ui: &Session<Sidebar>| {
            let peel::Control::List { rows, .. } = &ui.node(LIST).unwrap().control else {
                panic!("shortcut list")
            };
            rows.clone()
        };
        let full = rows(&ui);
        let headings = |r: &Rows| {
            r.items()
                .iter()
                .filter_map(|item| item.leading.as_deref().map(str::to_owned))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            headings(&full),
            ["Navigation", "Threads", "Composer", "Workspace"],
            "shortcut section headings missing"
        );
        assert!(full.cell_height_at(0) > full.cell_height_at(1));
        assert_eq!(full.header_height_at(0), SECTION_TITLE_HEIGHT);
        assert_eq!(full.header_height_at(1), 0);
        let edges = |r: &Rows| {
            (0..r.items().len())
                .map(|i| r.card_at(i).map(|card| (card.first, card.last)).unwrap())
                .collect::<Vec<_>>()
        };
        let full_edges = edges(&full);
        let threads = full
            .items()
            .iter()
            .position(|item| item.leading.as_deref() == Some("Threads"))
            .unwrap();
        assert_eq!(full_edges[0], (true, false));
        assert_eq!(full_edges[threads - 1], (false, true));
        assert!(full_edges[threads].0);
        assert!(full_edges.last().unwrap().1);
        assert_eq!(
            full_edges.iter().filter(|(first, _)| *first).count(),
            GROUP_TITLES.len()
        );
        assert_eq!(
            full.cell_height_at(1),
            Some(SHORTCUT_ROW_HEIGHT + CARD_RULE)
        );
        let pin = full
            .items()
            .iter()
            .find(|item| item.label.as_ref() == "Pin thread")
            .unwrap();
        assert!(pin.leading.is_none());
        assert!(ui.input(FILTER, Input::Edit("Pin thread".into())));
        let filtered = rows(&ui);
        assert_eq!(headings(&filtered), ["Threads"]);
        assert_eq!(filtered.items()[0].id, pin.id);
        assert_eq!(filtered.cell_height_at(0), full.cell_height_at(0));
        assert_eq!(edges(&filtered), [(true, true)]);
        assert!(ui.input(FILTER, Input::Edit(String::new())));
        assert_eq!(rows(&ui).items(), full.items());
        assert!(ui.input(FILTER, Input::Edit("Outside terminal".into())));
        let scoped = rows(&ui);
        assert!(scoped
            .items()
            .iter()
            .any(|i| i.label.as_ref() == "Go back"
                && i.detail.as_deref() == Some("Outside terminal")));
        assert!(ui.input("keyboard-new", Input::Activate));
        assert!(headings(&rows(&ui)).is_empty());
    }

    #[test]
    fn keyboard_groups_alternatives_and_opens_the_matching_key() {
        let mut ui = page();
        assert!(ui.input(FILTER, Input::Edit("chat.new".into())));
        let peel::Control::List { rows, .. } = &ui.node(LIST).unwrap().control else {
            panic!("shortcut rows")
        };
        assert_eq!(rows.items().len(), 1);
        assert!(rows.items()[0]
            .trailing
            .as_deref()
            .unwrap()
            .contains(" or "));
        find(&mut ui, "chat.new mod+shift+o");
        assert!(ui.input("keyboard-remove", Input::Activate));
        assert!(ui.node("keyboard-empty").is_some());
        find(&mut ui, "chat.new");
        assert!(ui.input("keyboard-next", Input::Activate));
        assert!(ui.input("keyboard-remove", Input::Activate));
        let keys = ui
            .model()
            .keybindings
            .rules
            .iter()
            .filter(|r| r.command == "chat.new")
            .map(|r| r.key.as_str())
            .collect::<Vec<_>>();
        assert_eq!(keys, ["mod+n"]);
    }

    #[test]
    fn keyboard_alt_only_preserves_native_editing_and_is_distinct_from_primary_alt() {
        let mut ui = page();
        find(&mut ui, "Toggle sidebar");
        assert!(ui.input(RECORD, Input::Activate));
        let both = Shortcut::character('8', false, true);
        let alt = Shortcut {
            primary: false,
            ..both
        };
        assert!(ui.shortcut(alt, Some(RECORD)));
        assert!(ui.input("keyboard-save", Input::Activate));
        assert!(ui.dismiss_dialog());
        assert!(!ui.shortcut(alt, Some("draft")));
        assert!(!ui.press_shortcut(alt, Some("filter"), 28, false, |_| None));
        assert!(!ui.shortcut(both, Some("threads")));
        assert!(ui.shortcut(alt, Some("threads")));
        assert!(ui.node("threads").is_none());
    }

    #[test]
    fn keyboard_named_keys_can_be_recorded_and_dispatched() {
        let mut ui = page();
        find(&mut ui, "Toggle sidebar");
        assert!(ui.input("keyboard-key", Input::Edit("shift+left".into())));
        assert!(ui
            .node("keyboard-feedback")
            .unwrap()
            .control
            .name()
            .contains("Peel needs"));
        let f6 = Shortcut {
            primary: true,
            key: peel::ShortcutKey::Function(6),
            shift: false,
            alt: false,
        };
        assert!(ui.input(RECORD, Input::Activate));
        assert!(ui.shortcut(f6, Some(RECORD)));
        assert!(ui.input("keyboard-save", Input::Activate));
        assert!(ui.dismiss_dialog());
        assert!(ui.shortcut(f6, Some("draft")));
        assert!(ui.node("threads").is_none());
        assert!(ui.shortcut(f6, Some("draft")));
        assert!(ui.node("threads").is_some());
    }

    #[test]
    fn keyboard_recording_conflict_and_cancel_leave_matching_rules_unchanged() {
        let mut ui = page();
        let before = ui.model().keybindings.rules.clone();
        find(
            &mut ui,
            if cfg!(target_os = "macos") {
                "Cmd+K"
            } else {
                "Ctrl+K"
            },
        );
        assert!(ui.input(RECORD, Input::Activate));
        assert!(ui.shortcut(Shortcut::character('b', false, false), Some(RECORD)));
        assert_eq!(ui.take_focus(), Some("keyboard-when"));
        assert!(ui
            .node("keyboard-feedback")
            .unwrap()
            .control
            .name()
            .contains("Toggle sidebar"));
        assert!(ui.input("keyboard-when", Input::Edit("composerFocus &&".into())));
        assert!(!ui.input("keyboard-save", Input::Activate));
        assert!(ui.input(
            "keyboard-when",
            Input::Edit("composerFocus && !turnRunning".into())
        ));
        assert!(ui.input("keyboard-key", Input::Edit("mod+".into())));
        assert!(!ui.input("keyboard-save", Input::Activate));
        assert!(ui.input(RECORD, Input::Activate));
        assert!(ui.shortcut(Shortcut::character('f', false, false), Some(RECORD)));
        assert!(ui
            .node("keyboard-feedback")
            .unwrap()
            .control
            .name()
            .contains("Find in conversation"));
        assert!(ui.dismiss_dialog());
        assert_eq!(ui.take_focus(), Some(LIST));
        assert!(Arc::ptr_eq(&before, &ui.model().keybindings.rules));
        assert!(ui.take_requests().is_empty());
    }

    #[test]
    fn keyboard_search_activates_an_existing_binding_and_unassignment_can_be_reset() {
        let mut ui = page();
        ui.resize(650., 650.);
        assert!(ui.shortcut(Shortcut::character('f', false, false), Some(LINK)));
        assert!(ui.input("settings-search", Input::Edit("Pin thread".into())));
        assert!(ui.input("settings-search", Input::Activate));
        assert_eq!(ui.take_focus(), Some(RECORD));
        assert_eq!(
            ui.node("keyboard-title").unwrap().control.name(),
            "Pin thread"
        );
        assert!(ui.input("keyboard-remove", Input::Activate));
        assert!(ui.input("settings-close", Input::Activate));
        let pin = Shortcut::character('p', true, false);
        assert!(!ui.shortcut(pin, Some("draft")));
        assert!(ui.input("settings", Input::Activate));
        assert!(ui.input(LINK, Input::Activate));
        find(&mut ui, "pin thread unassigned");
        assert!(ui.input("keyboard-reset", Input::Activate));
        assert!(ui.node("keyboard-empty").is_some());
        assert!(ui.input(FILTER, Input::Cancel));
        assert!(ui.dismiss_dialog());
        assert!(ui.shortcut(pin, Some("draft")));
    }

    #[test]
    fn keyboard_add_another_dispatches_under_its_condition_and_remove_keeps_the_default() {
        let mut ui = page();
        assert!(ui.input("keyboard-new", Input::Activate));
        find(&mut ui, "Pin thread");
        assert!(ui.input("keyboard-key", Input::Edit("mod+r".into())));
        assert!(ui.input("keyboard-when", Input::Edit("composerFocus".into())));
        assert!(ui.input("keyboard-save", Input::Activate));
        assert!(ui.dismiss_dialog());
        let key = Shortcut::character('r', false, false);
        assert!(!ui.shortcut(key, Some("filter")));
        assert!(ui.shortcut(key, Some("draft")));
        assert!(ui.input("settings", Input::Activate));
        assert!(ui.input(LINK, Input::Activate));
        find(&mut ui, "pin thread mod+r");
        assert!(ui.input("keyboard-remove", Input::Activate));
        assert!(ui.dismiss_dialog());
        assert!(!ui.shortcut(key, Some("draft")));
        assert!(ui.shortcut(Shortcut::character('p', true, false), Some("draft")));
    }
}
