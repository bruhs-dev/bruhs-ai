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
use peel::{input, CardStyle, Rgb, RowCommand, RowSearch, Shortcut, TextStyle};
use std::{
    borrow::Cow,
    cell::OnceCell,
    collections::BTreeMap,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

pub(super) const LINK: Key = "settings-keyboard";
pub(super) const TITLE: &str = "Keyboard shortcuts";
const LIST: Key = "keyboard-list";
const FILTER: Key = "keyboard-search";
const RECORD: Key = "keyboard-record";
const SHORTCUT_ROW_HEIGHT: u16 = 36;
const CARD_RULE: u16 = 1;
const CARD_RADIUS: u16 = 14;
const CONDITION_CAPTION_HEIGHT: u16 = 18;
const SECTION_GAP: u16 = 25;
const SECTION_TITLE_LINE: u16 = 20;
const SECTION_TITLE_GAP: u16 = 6;
const LABEL_LINE: u16 = 16;
const SECTION_TITLE_HEIGHT: u16 = SECTION_GAP + SECTION_TITLE_LINE + SECTION_TITLE_GAP;
const SECTION_TITLE_INSET: u16 = 14;
const ROW_LEADING_INSET: u16 = 11;
const ROW_TRAILING_INSET: u16 = 15;
const OPTIONS_WIDTH: u16 = 24;
const OPTIONS_GAP: u16 = 13;
const OPTIONS_ICON: u16 = 16;
const KEYCAP_TOP: u16 = 6;
const TOOLBAR_HEIGHT: u16 = 32;
const OR_TOP_INSET: u16 = 4;
const CAPTION_CHAR_WIDTH: u16 = 8;
const CAPTION_TEXT: u16 = 12;
const CAPTION_DROP: u16 = 2;
const CAPTION_OVERHANG: u16 = 4;
const MENU_ADD: Key = "keyboard-menu-add";
const MENU_RESET: &str = "keyboard-menu-reset-";
const MENU_REMOVE: &str = "keyboard-menu-remove-";
const UNSET: &str = "Set shortcut";
const OR_SEPARATOR_WIDTH: u16 = 29;
const FILE: Key = "keyboard-file";
const FILE_SYNC: Key = "keyboard-file-sync";
const FILE_POLL: Key = "keyboard-file-poll";
const POLL_INTERVAL: Duration = Duration::from_secs(2);
const FILE_LABEL: &str = "Open keybindings.json";
const FILE_RELOAD: Key = "keyboard-file-reload";
const FILE_RELOAD_LABEL: &str = "Load from disk";
const CONFLICT_GAP: u16 = 4;
const CONFLICT: &str = "Keybindings changed on disk. Load the file to resolve the conflict.";
const FIELD_HEIGHT: u16 = 32;
const TOOL_GAP: u16 = 8;
const FIELD_PADDING: (u16, u16) = (10, 8);
const PAGE_WIDTH: u16 = 704;
const CARD_MARGIN: u16 = 20;
const WIDE_CARDS: bool = cfg!(target_os = "macos");
pub(super) const COMMAND_BASE: u64 = 100;

/// What a `keybindings.json` call found on disk.
#[derive(Clone, Debug, PartialEq)]
pub enum KeymapDisk {
    /// The file holds what the app last read or wrote, or there is none.
    Current,
    /// The file was edited outside the app and holds these rules.
    Changed(Vec<Keybinding>),
    /// The file changed on disk since the app last read it, so the in-app
    /// rules were not written.
    Conflict,
}

/// The desktop's `keybindings.json`. Calls run on a worker thread, one at
/// a time. The app adopts a changed file unless it holds an in-app edit
/// not yet written; then it keeps both and asks to load the file.
pub trait KeymapFile: Send + Sync {
    /// Open the file with the system, writing `rules` first when there is
    /// no file or it is unchanged on disk. A file edited outside the app is
    /// read instead of written.
    fn open(&self, rules: &[Keybinding]) -> Result<KeymapDisk, String>;
    /// Open the file with the system as it is on disk.
    fn show(&self) -> Result<(), String>;
    /// Write an in-app edit to a file in use, unless the file changed on
    /// disk since the last read or write.
    fn save(&self, rules: &[Keybinding]) -> Result<KeymapDisk, String>;
    /// Read the file when it changed on disk since the last read or write.
    fn reload(&self) -> Result<KeymapDisk, String>;
    /// Read the file as it is on disk, setting aside the last read.
    fn load(&self) -> Result<KeymapDisk, String>;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum KeymapJob {
    Open,
    Show,
    Save,
    Reload,
    Load,
}

#[derive(Default)]
pub(crate) struct KeymapSync {
    busy: bool,
    again: bool,
    open: bool,
    load: bool,
    dirty: bool,
    conflict: bool,
    edits: u64,
    error: Option<String>,
}

fn menu_key(prefix: &'static str, n: usize) -> Key {
    static KEYS: Mutex<BTreeMap<(&str, usize), Key>> = Mutex::new(BTreeMap::new());
    let mut keys = KEYS.lock().unwrap_or_else(PoisonError::into_inner);
    let key: &mut Key = keys
        .entry((prefix, n))
        .or_insert_with(|| Box::leak(format!("{prefix}{n}").into_boxed_str()));
    key
}

fn menu_position(prefix: &str, command: Key) -> Option<usize> {
    command
        .strip_prefix(prefix)?
        .parse::<usize>()
        .ok()?
        .checked_sub(1)
}

fn key_text(raw: &str) -> Option<String> {
    match caps(raw) {
        Some((caps, _)) if cfg!(target_os = "macos") => Some(caps.concat()),
        Some((caps, _)) => Some(caps.join("+")),
        None if raw.is_empty() => None,
        None => Some(raw.to_owned()),
    }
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

fn options_mark(color: Rgb, theme: peel::Theme, item: &Item) -> View<()> {
    if item.commands.is_none() {
        return spacer().width(OPTIONS_WIDTH).height(OPTIONS_WIDTH);
    }
    label("keyboard-options", "")
        .control_style(ControlStyle {
            svg: Some(appearance::icon(icons::ELLIPSIS, "").bytes),
            svg_size: Some(OPTIONS_ICON),
            text: TextStyle {
                foreground: Some(color),
                ..theme.body
            },
            ..Default::default()
        })
        .width(OPTIONS_WIDTH)
        .height(OPTIONS_WIDTH)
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
    let mut overhang = 0;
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
            let width = OR_SEPARATOR_WIDTH - overhang;
            keys.push(
                row([
                    column([spacer().height(OR_TOP_INSET), or.height(24 - OR_TOP_INSET)])
                        .gap(0)
                        .width(width - overhang),
                    spacer(),
                ])
                .gap(0)
                .width(width),
            );
            widths.push(width);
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
            overhang = if scope.is_some() { CAPTION_OVERHANG } else { 0 };
            let w = group_width.max(scope_width) + overhang;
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
                    row([spacer(), group, spacer().width(overhang)])
                        .gap(0)
                        .height(24),
                    spacer().height(CAPTION_DROP),
                    under.height(CONDITION_CAPTION_HEIGHT - CAPTION_DROP),
                ])
                .gap(0)
                .width(w),
            );
            w
        } else {
            overhang = 0;
            keys.push(group);
            group_width
        });
    }
    let width = widths.iter().sum::<u16>();
    let height = line_height(item);
    let title_top = (height - LABEL_LINE) / 2;
    let options = options_mark(
        Rgb::from_hex(appearance::prose().palette.text[3]),
        theme,
        item,
    );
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
        spacer().width(OPTIONS_GAP - overhang),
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
    Menu(u64, Key),
    OpenFile,
    LoadFile,
    Poll,
    Synced {
        job: KeymapJob,
        edits: u64,
        local: Arc<Vec<Keybinding>>,
        result: Result<KeymapDisk, String>,
    },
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

    fn commands(&self, rules: &[Keybinding], defaults: &[Keybinding]) -> Vec<RowCommand> {
        let unassigned = self.indices.len() == 1 && rules[self.index].key.is_empty();
        let mut commands = Vec::new();
        if !unassigned {
            commands.push(RowCommand {
                key: MENU_ADD,
                label: "Add another shortcut".into(),
            });
        }
        let mut originals = defaults
            .iter()
            .filter(|r| r.command == rules[self.index].command);
        for (n, &index) in self.indices.iter().enumerate() {
            let rule = &rules[index];
            let suffix = if self.indices.len() > 1 {
                let key = key_text(&rule.key).unwrap_or_else(|| "Unassigned".into());
                let scope = rule
                    .when
                    .as_deref()
                    .map(|when| format!(" ({})", condition_label(when)))
                    .unwrap_or_default();
                format!(" {key}{scope}")
            } else {
                String::new()
            };
            let label = |title: &str| -> Cow<'static, str> { format!("{title}{suffix}").into() };
            if originals.next().is_some_and(|default| default != rule) {
                commands.push(RowCommand {
                    key: menu_key(MENU_RESET, n + 1),
                    label: label("Reset"),
                });
            }
            if !unassigned {
                commands.push(RowCommand {
                    key: menu_key(MENU_REMOVE, n + 1),
                    label: label("Remove"),
                });
            }
        }
        commands
    }

    fn row(&self, rules: &[Keybinding], defaults: &[Keybinding]) -> Item {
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
                key_text(&rule.key).unwrap_or_else(|| UNSET.into())
            })
            .collect::<Vec<_>>()
            .join(" or ");
        let item = Item::new(self.index as u64, self.title.as_str())
            .trailing(keys)
            .context_menu(self.commands(rules, defaults));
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
}

impl Keyboard {
    fn new(bindings: &Shortcuts, query: String, choosing: bool) -> Self {
        let mut commands: Vec<_> = bindings.commands().iter().collect();
        if choosing {
            commands.sort_by_key(|cmd| &cmd.title);
        }
        let defaults = default_keybindings();
        let rows = Rows::new(commands.iter().map(|cmd| {
            if choosing {
                Item::new(cmd.index as u64, cmd.title.as_str())
            } else {
                cmd.row(&bindings.rules, &defaults)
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
            .with_menu_mark(ROW_TRAILING_INSET, OPTIONS_WIDTH)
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

    pub(crate) fn watch_keymap(&mut self, cx: &mut Context<Action>) {
        if self.dock.keymap.is_some() {
            cx.after(FILE_POLL, POLL_INTERVAL, change(Edit::Poll));
        }
    }

    fn sync_keymap(&mut self, cx: &mut Context<Action>) {
        let Some(file) = self.dock.keymap.clone() else {
            return;
        };
        let sync = &mut self.dock.keymap_sync;
        if sync.busy {
            sync.again = true;
            return;
        }
        let job = if std::mem::take(&mut sync.load) {
            sync.again |= sync.open;
            KeymapJob::Load
        } else if sync.conflict {
            if !std::mem::take(&mut sync.open) {
                return;
            }
            KeymapJob::Show
        } else if std::mem::take(&mut sync.open) {
            KeymapJob::Open
        } else if sync.dirty {
            KeymapJob::Save
        } else {
            KeymapJob::Reload
        };
        let edits = sync.edits;
        let rules = self.keybindings.rules.clone();
        sync.busy = cx.submit(FILE_SYNC, move || {
            let result = match job {
                KeymapJob::Open => file.open(&rules),
                KeymapJob::Show => file.show().map(|()| KeymapDisk::Current),
                KeymapJob::Save => file.save(&rules),
                KeymapJob::Reload => file.reload(),
                KeymapJob::Load => file.load(),
            };
            change(Edit::Synced {
                job,
                edits,
                local: rules,
                result,
            })
        });
        if !sync.busy {
            match job {
                KeymapJob::Open | KeymapJob::Show => sync.open = true,
                KeymapJob::Load => sync.load = true,
                KeymapJob::Save | KeymapJob::Reload => {}
            }
            sync.again = true;
        }
    }

    fn keymap_synced(
        &mut self,
        job: KeymapJob,
        edits: u64,
        local: &[Keybinding],
        result: Result<KeymapDisk, String>,
        cx: &mut Context<Action>,
    ) {
        let sync = &mut self.dock.keymap_sync;
        sync.busy = false;
        let current = sync.edits == edits;
        let wrote = matches!(job, KeymapJob::Open | KeymapJob::Save);
        match result {
            Err(error) => sync.error = Some(error),
            Ok(KeymapDisk::Current) => {
                sync.error = None;
                sync.dirty &= !(wrote && current);
            }
            Ok(KeymapDisk::Conflict) => sync.conflict = true,
            Ok(KeymapDisk::Changed(rules)) if rules == *self.keybindings.rules => {
                sync.error = None;
                sync.dirty &= !current;
            }
            Ok(KeymapDisk::Changed(rules)) if current && !sync.dirty => {
                sync.error = None;
                sync.dirty = false;
                let removed = (0..self.keybindings.rules.len()).rev();
                self.keybindings = Shortcuts::custom(rules);
                if let Some(page) = &mut self.dock.keyboard {
                    let editing = page.draft.is_some() || page.choosing;
                    let query = if page.choosing {
                        String::new()
                    } else {
                        std::mem::take(&mut page.query)
                    };
                    *page = Keyboard::new(&self.keybindings, query, false);
                    if editing {
                        cx.focus(if page.rows().items().is_empty() {
                            FILTER
                        } else {
                            LIST
                        });
                    }
                }
                self.shortcuts_saved(removed, false, cx);
            }
            Ok(KeymapDisk::Changed(rules)) => {
                sync.error = None;
                sync.conflict |= rules != local;
            }
        }
        if std::mem::take(&mut self.dock.keymap_sync.again) {
            self.sync_keymap(cx);
        }
    }

    pub(super) fn keyboard_event(&mut self, edit: Edit, cx: &mut Context<Action>) {
        match edit {
            Edit::OpenFile => {
                self.dock.keymap_sync.open = true;
                self.sync_keymap(cx);
                return;
            }
            Edit::LoadFile => {
                let sync = &mut self.dock.keymap_sync;
                if sync.conflict {
                    sync.conflict = false;
                    sync.dirty = false;
                    sync.load = true;
                    self.sync_keymap(cx);
                }
                return;
            }
            Edit::Poll => {
                self.sync_keymap(cx);
                self.watch_keymap(cx);
                return;
            }
            Edit::Synced {
                job,
                edits,
                local,
                result,
            } => {
                self.keymap_synced(job, edits, &local, result, cx);
                return;
            }
            _ => {}
        }
        let Some(page) = &mut self.dock.keyboard else {
            return;
        };
        let rules = &self.keybindings.rules;
        let mut replacement = None;
        let mut follow = None;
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
            Edit::Menu(id, command) if page.draft.is_none() && !page.choosing => {
                let Some(cmd) = self
                    .keybindings
                    .commands()
                    .iter()
                    .find(|cmd| cmd.index as u64 == id)
                else {
                    return;
                };
                let pick = |prefix| {
                    menu_position(prefix, command).and_then(|n| cmd.indices.get(n).copied())
                };
                let (index, edit) = if command == MENU_ADD {
                    page.draft = Some(Draft::new(cmd.index, rules, true));
                    cx.focus(RECORD);
                    return;
                } else if let Some(index) = pick(MENU_RESET) {
                    (index, Edit::Reset)
                } else if let Some(index) = pick(MENU_REMOVE) {
                    (index, Edit::Remove)
                } else {
                    return;
                };
                page.draft = Some(Draft::new(index, rules, false));
                follow = Some(edit);
            }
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
        if let Some(edit) = follow {
            self.keyboard_event(edit, cx);
            if let Some(page) = &mut self.dock.keyboard {
                if page.draft.take().is_some() {
                    cx.focus(LIST);
                }
            }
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
        if file && self.dock.keymap.is_some() {
            let sync = &mut self.dock.keymap_sync;
            sync.dirty = true;
            sync.edits += 1;
            self.sync_keymap(cx);
        }
    }

    pub(super) fn keyboard_page(&self, height: f64, inset: u16, top: u16) -> View<Action> {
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
            return column([
                spacer().height(top),
                centered(column(content).gap(8), inset),
            ])
            .gap(0);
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
        let empty = rows.items().is_empty();
        let header = WIDE_CARDS && !page.choosing;
        let list = if empty && !header {
            label("keyboard-empty", "No matching commands")
        } else {
            if !empty {
                field = field.navigates(LIST);
            }
            let list = list_box(LIST, TITLE, rows.clone(), |key| change(Edit::Select(key)))
                .wrap_navigation()
                .on_context_menu(|id, command| change(Edit::Menu(id, command)));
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
        let sync = &self.dock.keymap_sync;
        if sync.conflict {
            let height = LABEL_LINE + CONFLICT_GAP + TOOLBAR_HEIGHT;
            above += TOOL_GAP + height;
            parts.push(
                column([
                    label("keyboard-file-conflict", CONFLICT)
                        .control_style(ControlStyle {
                            text: appearance::small_label(),
                            ..Default::default()
                        })
                        .height(LABEL_LINE),
                    row([
                        controls.small_button(
                            FILE_RELOAD,
                            FILE_RELOAD_LABEL,
                            None,
                            change(Edit::LoadFile),
                            outline,
                            surface,
                        ),
                        spacer(),
                    ])
                    .center_items()
                    .height(TOOLBAR_HEIGHT),
                ])
                .gap(CONFLICT_GAP)
                .height(height),
            );
        }
        if let Some(error) = &sync.error {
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
        if !header {
            parts.push(list);
            let gap = if !page.choosing && !empty && sync.error.is_none() && !sync.conflict {
                0
            } else {
                TOOL_GAP
            };
            return column([
                spacer().height(top),
                centered(column(parts).gap(gap), inset),
            ])
            .gap(0);
        }
        if empty {
            above += TOOL_GAP + LABEL_LINE;
            parts.push(label("keyboard-empty", "No matching commands").height(LABEL_LINE));
        }
        let lead = top + above;
        let header = column([
            spacer().height(top),
            centered(column(parts).gap(TOOL_GAP), inset).height(above),
        ])
        .gap(0);
        let room = (height - 1.).max(f64::from(lead) + 1.);
        row([list
            .height(room.to_u16_saturating())
            .scroll_header(header, lead)])
        .center_items()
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
        file: std::sync::Mutex<Option<Vec<Keybinding>>>,
        unread: std::sync::atomic::AtomicBool,
        saved: std::sync::Mutex<Vec<Vec<Keybinding>>>,
        opened: std::sync::Mutex<Vec<usize>>,
        shown: std::sync::atomic::AtomicUsize,
        broken: bool,
    }

    impl Disk {
        fn edit(&self, rules: Vec<Keybinding>) {
            *self.file.lock().unwrap() = Some(rules);
            self.unread.store(true, std::sync::atomic::Ordering::SeqCst);
        }

        fn read(&self) -> KeymapDisk {
            if self.unread.swap(false, std::sync::atomic::Ordering::SeqCst) {
                KeymapDisk::Changed(self.file.lock().unwrap().clone().unwrap_or_default())
            } else {
                KeymapDisk::Current
            }
        }

        fn contents(&self) -> Option<Vec<Keybinding>> {
            self.file.lock().unwrap().clone()
        }
    }

    impl KeymapFile for Disk {
        fn open(&self, rules: &[Keybinding]) -> Result<KeymapDisk, String> {
            if self.broken {
                return Err("Couldn’t open keybindings.json.".into());
            }
            self.opened.lock().unwrap().push(rules.len());
            Ok(self.read())
        }

        fn show(&self) -> Result<(), String> {
            self.shown.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        }

        fn save(&self, rules: &[Keybinding]) -> Result<KeymapDisk, String> {
            if self.unread.load(std::sync::atomic::Ordering::SeqCst) {
                return Ok(KeymapDisk::Conflict);
            }
            *self.file.lock().unwrap() = Some(rules.to_vec());
            self.saved.lock().unwrap().push(rules.to_vec());
            Ok(KeymapDisk::Current)
        }

        fn reload(&self) -> Result<KeymapDisk, String> {
            Ok(self.read())
        }

        fn load(&self) -> Result<KeymapDisk, String> {
            self.unread
                .store(false, std::sync::atomic::Ordering::SeqCst);
            Ok(self
                .contents()
                .map_or(KeymapDisk::Current, KeymapDisk::Changed))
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
        loop {
            let ready: Vec<_> = ui
                .take_requests()
                .into_iter()
                .filter(|request| request.delay().is_none())
                .collect();
            if ready.is_empty() {
                return;
            }
            for request in ready {
                assert!(ui.complete(request.run().unwrap()));
            }
        }
    }

    fn without(command: &str) -> Vec<Keybinding> {
        let mut rules = default_keybindings();
        rules.retain(|rule| rule.command != command);
        rules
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
        let edited = without("thread.pin");
        disk.edit(edited.clone());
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
    fn keybindings_file_is_polled_and_outside_edits_load_without_the_button() {
        let timers = |ui: &mut Session<Sidebar>| {
            ui.take_requests()
                .iter()
                .filter(|request| request.delay() == Some(POLL_INTERVAL))
                .count()
        };
        let mut plain = Session::new(Sidebar::fixture(), 1100., 720.);
        let unwatched = timers(&mut plain);
        let disk = Arc::new(Disk::default());
        let mut model = Sidebar::fixture();
        model.dock.keymap = Some(disk.clone());
        let mut ui = Session::new(model, 1100., 720.);
        assert_eq!(timers(&mut ui), unwatched + 1, "the file is watched");
        let edited = without("thread.pin");
        disk.edit(edited.clone());
        ui.dispatch(change(Edit::Poll));
        let requests = ui.take_requests();
        assert_eq!(
            requests
                .iter()
                .filter(|request| request.delay() == Some(POLL_INTERVAL))
                .count(),
            1,
            "each poll arms the next"
        );
        for request in requests {
            if request.delay().is_none() {
                assert!(ui.complete(request.run().unwrap()));
            }
        }
        settle(&mut ui);
        assert_eq!(ui.model().keybindings.saved().as_deref(), Some(&edited));
        assert!(
            disk.opened.lock().unwrap().is_empty(),
            "polling never opens"
        );
        assert!(
            disk.saved.lock().unwrap().is_empty(),
            "loading never writes"
        );
        ui.dispatch(change(Edit::Poll));
        settle(&mut ui);
        assert_eq!(ui.model().keybindings.saved().as_deref(), Some(&edited));
    }

    fn remove(ui: &mut Session<Sidebar>, command: &str) -> Vec<Keybinding> {
        find(ui, command);
        assert!(ui.input("keyboard-remove", Input::Activate));
        ui.model().keybindings.rules.as_ref().clone()
    }

    #[test]
    fn keybindings_file_adopts_any_outside_edit_once_in_app_edits_are_written() {
        let disk = Arc::new(Disk::default());
        let mut ui = with_disk(disk.clone());
        let restored = without("chat.new");
        let mine = remove(&mut ui, "Toggle sidebar");
        settle(&mut ui);
        assert_eq!(disk.contents().as_ref(), Some(&mine));
        disk.edit(restored.clone());
        ui.dispatch(change(Edit::Poll));
        settle(&mut ui);
        assert_eq!(
            *ui.model().keybindings.rules,
            restored,
            "a file restored after an in-app edit is adopted"
        );
        assert_eq!(disk.saved.lock().unwrap().len(), 1, "and never overwritten");
        assert!(ui.node("keyboard-file-conflict").is_none());
    }

    #[test]
    fn keybindings_file_conflicts_instead_of_overwriting_and_loads_from_disk() {
        let disk = Arc::new(Disk::default());
        let mut ui = with_disk(disk.clone());
        let outside = without("thread.pin");
        disk.edit(outside.clone());
        let mine = remove(&mut ui, "Toggle sidebar");
        settle(&mut ui);
        assert_eq!(*ui.model().keybindings.rules, mine, "the in-app edit stays");
        assert_eq!(disk.contents().as_ref(), Some(&outside), "the file stays");
        assert!(disk.saved.lock().unwrap().is_empty());
        assert_eq!(
            ui.node("keyboard-file-conflict").unwrap().control.name(),
            CONFLICT
        );
        assert_eq!(
            ui.node(FILE_RELOAD).unwrap().control.name(),
            FILE_RELOAD_LABEL
        );
        ui.dispatch(change(Edit::Poll));
        settle(&mut ui);
        let mine = remove(&mut ui, "Pin thread");
        settle(&mut ui);
        assert_eq!(*ui.model().keybindings.rules, mine);
        assert!(disk.saved.lock().unwrap().is_empty(), "nothing is written");
        assert!(ui.input(FILE, Input::Activate));
        settle(&mut ui);
        assert_eq!(disk.shown.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(
            disk.opened.lock().unwrap().is_empty(),
            "showing never writes"
        );
        assert!(ui.input(FILE_RELOAD, Input::Activate));
        settle(&mut ui);
        assert_eq!(*ui.model().keybindings.rules, outside, "the file wins");
        assert!(ui.node("keyboard-file-conflict").is_none());
        assert!(ui.node(FILE_RELOAD).is_none());
        assert!(disk.saved.lock().unwrap().is_empty());
        let next = remove(&mut ui, "Toggle sidebar");
        settle(&mut ui);
        assert_eq!(disk.saved.lock().unwrap().as_slice(), [next]);
    }

    #[test]
    fn keybindings_file_conflicts_when_an_outside_edit_lands_during_an_in_app_edit() {
        let disk = Arc::new(Disk::default());
        let mut ui = with_disk(disk.clone());
        ui.dispatch(change(Edit::Poll));
        let reload: Vec<_> = ui
            .take_requests()
            .into_iter()
            .filter(|request| request.delay().is_none())
            .collect();
        assert_eq!(reload.len(), 1, "one file job at a time");
        let mine = remove(&mut ui, "Toggle sidebar");
        disk.edit(without("thread.pin"));
        for request in reload {
            assert!(ui.complete(request.run().unwrap()));
        }
        settle(&mut ui);
        assert_eq!(*ui.model().keybindings.rules, mine);
        assert!(disk.saved.lock().unwrap().is_empty());
        assert!(ui.node("keyboard-file-conflict").is_some());
        assert!(ui.input(FILE_RELOAD, Input::Activate));
        settle(&mut ui);
        assert_eq!(*ui.model().keybindings.rules, without("thread.pin"));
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
    fn keyboard_toolbar_scrolls_with_the_shortcuts_and_keeps_keyboard_order() {
        let mut ui = page();
        let order = |ui: &Session<Sidebar>, key: &str| {
            ui.nodes().iter().position(|node| node.key == key).unwrap()
        };
        for key in [FILTER, "keyboard-new", FILE] {
            assert!(
                order(&ui, key) < order(&ui, LIST),
                "{key} precedes the rows"
            );
            let node = ui.node(key).unwrap();
            assert_eq!(node.header_of, WIDE_CARDS.then_some(LIST), "{key}");
            let list = ui.node(LIST).unwrap().bounds;
            let rows = |ui: &Session<Sidebar>| {
                let peel::Control::List { rows, .. } = &ui.node(LIST).unwrap().control else {
                    panic!("shortcut rows")
                };
                rows.clone()
            };
            if WIDE_CARDS {
                let band = f64::from(rows(&ui).header_height_at(0) - SECTION_TITLE_HEIGHT);
                assert!(
                    node.bounds.y >= list.y && node.bounds.y + node.bounds.height <= list.y + band
                );
            }
        }
        assert!(ui.input(FILTER, Input::Edit("no command has this name".into())));
        assert!(ui.node("keyboard-empty").is_some());
        assert_eq!(
            ui.node(FILTER).unwrap().header_of,
            WIDE_CARDS.then_some(LIST),
            "typing that empties the list keeps the field in place"
        );
        assert!(ui.input(FILTER, Input::Edit(String::new())));
        assert!(ui.input("keyboard-new", Input::Activate));
        assert_eq!(
            ui.node(FILTER).unwrap().header_of,
            None,
            "the chooser has plain rows"
        );
    }

    #[test]
    fn keyboard_row_menu_adds_resets_and_removes_each_shortcut() {
        let mut ui = page();
        let item = |ui: &Session<Sidebar>, title: &str| {
            let peel::Control::List { rows, .. } = &ui.node(LIST).unwrap().control else {
                panic!("shortcut rows")
            };
            rows.items()
                .iter()
                .find(|item| item.label.as_ref() == title)
                .cloned()
                .unwrap()
        };
        let labels = |item: &Item| {
            item.commands
                .as_deref()
                .unwrap_or_default()
                .iter()
                .map(|c| c.label.to_string())
                .collect::<Vec<_>>()
        };
        let close = item(&ui, "Close right panel");
        let alt = key_text("alt+w").unwrap();
        assert_eq!(
            labels(&close),
            [
                "Add another shortcut".to_owned(),
                format!("Remove {}", key_text("mod+w").unwrap()),
                format!("Remove {alt}"),
            ]
        );
        assert!(ui.input(LIST, Input::ContextMenu(close.id, "keyboard-menu-remove-2")));
        assert_eq!(ui.take_focus(), Some(LIST));
        let close = item(&ui, "Close right panel");
        assert_eq!(labels(&close), ["Add another shortcut", "Remove"]);
        assert!(!close.trailing.as_deref().unwrap().contains(" or "));
        let pin = item(&ui, "Pin thread");
        assert!(ui.input(LIST, Input::ContextMenu(pin.id, "keyboard-menu-remove-1")));
        let pin = item(&ui, "Pin thread");
        assert_eq!(pin.trailing.as_deref(), Some(UNSET));
        assert_eq!(
            labels(&pin),
            ["Reset"],
            "an unassigned command can only be reset"
        );
        assert!(ui.input(LIST, Input::ContextMenu(pin.id, "keyboard-menu-reset-1")));
        assert_ne!(item(&ui, "Pin thread").trailing.as_deref(), Some(UNSET));
        assert!(ui.input(LIST, Input::ContextMenu(pin.id, MENU_ADD)));
        assert_eq!(ui.take_focus(), Some(RECORD));
        assert_eq!(
            ui.node("keyboard-title").unwrap().control.name(),
            "Pin thread"
        );
        assert!(ui.node("keyboard-remove").is_none(), "a new shortcut");
    }

    #[test]
    fn keyboard_row_menu_names_every_shortcut_it_changes() {
        let mut rules = default_keybindings();
        rules.retain(|rule| rule.command != "thread.pin");
        for (n, key) in ["mod+1", "mod+2", "mod+3", "mod+4", "mod+5"]
            .iter()
            .enumerate()
        {
            rules.push(Keybinding {
                command: "thread.pin".into(),
                key: (*key).into(),
                when: (n == 4).then(|| "composerFocus".into()),
            });
        }
        rules.push(Keybinding {
            command: "chat.find".into(),
            key: String::new(),
            when: None,
        });
        let mut model = Sidebar::fixture();
        model.keybindings = Shortcuts::custom(rules);
        let mut ui = Session::new(model, 1100., 720.);
        ui.take_requests();
        assert!(ui.input("settings", Input::Activate));
        assert!(ui.input(LINK, Input::Activate));
        let peel::Control::List { rows, .. } = &ui.node(LIST).unwrap().control else {
            panic!("shortcut rows")
        };
        let pin = rows
            .items()
            .iter()
            .find(|item| item.label.as_ref() == "Pin thread")
            .unwrap()
            .clone();
        let removals = pin
            .commands
            .as_deref()
            .unwrap()
            .iter()
            .filter(|c| c.key.starts_with(MENU_REMOVE))
            .map(|c| c.label.to_string())
            .collect::<Vec<_>>();
        assert_eq!(removals.len(), 5, "every shortcut has its own command");
        assert_eq!(
            removals[4],
            format!("Remove {} (In composer)", key_text("mod+5").unwrap())
        );
        assert!(ui.input(LIST, Input::ContextMenu(pin.id, "keyboard-menu-remove-5")));
        let keys = ui
            .model()
            .keybindings
            .rules
            .iter()
            .filter(|r| r.command == "thread.pin")
            .map(|r| r.key.as_str())
            .collect::<Vec<_>>();
        assert_eq!(keys, ["mod+1", "mod+2", "mod+3", "mod+4"]);
    }

    struct Cell(Item);

    impl peel::App for Cell {
        type Action = ();
        fn view(&self) -> View<()> {
            let rules = [Keybinding {
                command: "chat.find".into(),
                key: String::new(),
                when: None,
            }];
            command_shortcuts_cell(&self.0, appearance::theme(), &rules)
        }
        fn update(&mut self, (): (), _: &mut peel::Context<()>) {}
    }

    #[test]
    fn keyboard_options_mark_leaves_its_space_without_a_menu() {
        let item = Item::new(0, "Find in conversation");
        let width = |ui: &Session<Cell>| {
            let caps = ui.node("keyboard-unset").unwrap().bounds;
            caps.x + caps.width
        };
        let plain = Session::new(Cell(item.clone()), 600., 80.);
        assert!(plain.node("keyboard-options").is_none());
        let marked = Session::new(
            Cell(item.context_menu([RowCommand {
                key: MENU_ADD,
                label: "Add another shortcut".into(),
            }])),
            600.,
            80.,
        );
        assert!(marked.node("keyboard-options").is_some());
        assert_eq!(width(&plain), width(&marked), "the keys keep their place");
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
        let lead = full.header_height_at(0) - SECTION_TITLE_HEIGHT;
        assert_eq!(lead > 0, WIDE_CARDS, "the toolbar scrolls with the rows");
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
