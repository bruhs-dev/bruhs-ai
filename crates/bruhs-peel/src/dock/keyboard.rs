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
const TITLE_LINE: f64 = 19.5;
const LIST_SPARE_HEIGHT: f64 = 1.;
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
const CAPTURE: &str = "keyboard-capture-";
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
const FILE_SIDE: u16 = 29;
const TOOL_GAP: u16 = 8;
const FIELD_PADDING: (u16, u16) = (appearance::FIELD_TEXT_INSET, 8);
const PAGE_WIDTH: u16 = 704;
const CARD_MARGIN: u16 = 24;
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

pub(in crate::dock) fn menu_key(prefix: &'static str, n: usize) -> Key {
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

mod cells;
mod condition;
mod draft;
mod labels;
pub(crate) mod linked;
mod page;
mod sync;
use draft::Draft;
use labels::key_text;

pub(crate) struct Shortcuts {
    pub(crate) map: Keymap,
    pub(crate) hints: labels::Hints,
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
            hints: labels::Hints::new(&rules),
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

    pub(crate) fn rules(&self) -> &Arc<Vec<Keybinding>> {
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

pub(super) use cells::section_cards;
use cells::{command_shortcuts_cell, row_height};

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
    Customize,
    Builder,
    Condition(Box<condition::Event>),
    Alternates,
    Choose(u64),
    Key(String),
    When(String),
    Save,
    Cancel,
    Reset,
    Remove,
    Menu(u64, Key, Arc<Vec<Keybinding>>),
    ReloadFile,
    OpenFile,
    LoadFile,
    Poll,
    Linked(linked::Change),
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

    fn row(&self, rules: &[Keybinding], defaults: &[Keybinding], editable: bool) -> Item {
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
            .context_menu(if editable {
                self.commands(rules, defaults)
            } else {
                Vec::new()
            });
        #[cfg(target_os = "macos")]
        let item = item.cell_commands(
            self.indices
                .iter()
                .enumerate()
                .filter(|_| editable)
                .map(|(n, &i)| {
                    let rule = &rules[i];
                    let mut label = if rule.key.is_empty() {
                        format!("Set {} shortcut", self.title)
                    } else {
                        let chord =
                            caps(&rule.key).map_or_else(|| rule.key.clone(), |(_, name)| name);
                        format!("Change {} shortcut, {chord}", self.title)
                    };
                    if let Some(scope) = rule.when.as_deref().filter(|scope| !scope.is_empty()) {
                        label.push_str(", ");
                        label.push_str(condition_label(scope));
                    }
                    RowCommand {
                        key: menu_key(CAPTURE, n + 1),
                        label: label.into(),
                    }
                })
                .collect::<Vec<_>>(),
        );
        if scopes.is_empty() {
            item
        } else {
            item.detail(scopes.join(", "))
        }
    }
}

pub(super) struct Keyboard {
    query: String,
    list: RowSearch,
    sectioned: Rows,
    rules: Arc<Vec<Keybinding>>,
    choosing: bool,
    editable: bool,
    stale: bool,
    draft: Option<Draft>,
}

impl Keyboard {
    fn new(bindings: &Shortcuts, query: String, choosing: bool, editable: bool) -> Self {
        let mut commands: Vec<_> = bindings.commands().iter().collect();
        if choosing {
            commands.sort_by_key(|cmd| &cmd.title);
        }
        let defaults = default_keybindings();
        let rows = Rows::new(commands.iter().map(|cmd| {
            if choosing {
                Item::new(cmd.index as u64, cmd.title.as_str())
            } else {
                cmd.row(&bindings.rules, &defaults, editable)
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
            editable,
            stale: false,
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

    fn reloaded(&mut self, fresh: &Shortcuts, editable: bool) {
        if self.editable == editable && Arc::ptr_eq(&self.rules, &fresh.rules) {
            return;
        }
        if let Some(draft) = &mut self.draft {
            if !draft.rebase(&self.rules, &fresh.rules) || !editable {
                draft.recording = false;
                self.stale = true;
                self.editable = false;
                return;
            }
        }
        let draft = self.draft.take();
        let choosing = self.choosing && (editable || draft.is_some());
        *self = Self::new(fresh, std::mem::take(&mut self.query), choosing, editable);
        self.draft = draft;
    }

    pub(super) fn cancel(&self) -> Option<Action> {
        (self.draft.is_some() || self.choosing).then(|| change(Edit::Cancel))
    }
}

impl Dock {
    pub(crate) fn record_character(&self, ch: char, focus: Option<Key>) -> Option<Action> {
        if !cfg!(target_os = "macos") || focus != Some(RECORD) || !ch.is_ascii_graphic() {
            return None;
        }
        self.keyboard
            .as_ref()?
            .draft
            .as_ref()?
            .recording
            .then(|| change(Edit::Key(ch.to_string())))
    }

    pub(crate) fn record_key(
        &self,
        shortcut: Shortcut,
        focus: Option<peel::ShortcutFocus>,
    ) -> Option<Action> {
        focus.filter(|field| field.key == RECORD)?;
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
        self.sync_links();
        let links = &self.dock.shortcut_links;
        let (shown, editable) = (links.shown(&self.keybindings), links.editable());
        let entry = id
            .checked_sub(COMMAND_BASE)
            .and_then(|n| usize::try_from(n).ok())
            .and_then(|i| shown.rules.get(i).map(|rule| (i, rule)));
        let query = entry
            .map(|(_, rule)| command_label(&rule.command))
            .unwrap_or_default();
        let mut keyboard = Keyboard::new(shown, query, false, editable);
        if let Some((i, _)) = entry.filter(|_| editable) {
            keyboard.draft = Some(Draft::new(i, &shown.rules, false));
            cx.focus(RECORD);
        } else {
            cx.focus(LINK);
        }
        self.dock.overlay = Overlay::Keyboard(origin);
        self.dock.keyboard = Some(keyboard);
        self.watch_links(cx);
    }

    pub(super) fn keyboard_event(&mut self, edit: Edit, cx: &mut Context<Action>) {
        match edit {
            Edit::Linked(event) => return self.shortcut_link_event(event, cx),
            Edit::ReloadFile => {
                let sync = &mut self.dock.keymap_sync;
                if !sync.conflict
                    && !sync.busy
                    && !sync.dirty
                    && self
                        .dock
                        .keyboard
                        .as_ref()
                        .is_some_and(|page| page.draft.is_none())
                {
                    sync.load = true;
                    self.sync_keymap(cx);
                }
                return;
            }
            Edit::OpenFile => {
                if self.open_linked_file(cx) {
                    return;
                }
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
        if let Some(draft) = &mut page.draft {
            if draft.nested(&edit, page.stale, cx) {
                return;
            }
            if page.stale && !matches!(edit, Edit::Key(_) | Edit::When(_) | Edit::Cancel) {
                return;
            }
        }
        let links = &self.dock.shortcut_links;
        let (shown, editable) = (links.shown(&self.keybindings), links.editable());
        if !editable && matches!(edit, Edit::New | Edit::Select(_) | Edit::Menu(..)) {
            if let Some(status) = links.status() {
                cx.announce(&status);
            }
            return;
        }
        let rules = &shown.rules;
        let mut saved = None;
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
                *page = Keyboard::new(shown, String::new(), true, true);
                cx.focus(FILTER);
            }
            Edit::Select(key) if page.draft.is_none() && page.rows().position(key).is_some() => {
                let index = usize::try_from(key).expect("keyboard index");
                let index = shown
                    .commands()
                    .iter()
                    .find(|cmd| cmd.index == index)
                    .map_or(index, |cmd| cmd.matching_index(rules, &page.query));
                page.draft = Some(Draft::new(index, rules, page.choosing));
                cx.focus(RECORD);
            }
            Edit::Menu(id, command, menu)
                if page.draft.is_none()
                    && !page.choosing
                    && Arc::ptr_eq(&menu, rules)
                    && page.rows().position(id).is_some() =>
            {
                let Some(cmd) = shown.commands().iter().find(|cmd| cmd.index as u64 == id) else {
                    return;
                };
                let pick = |prefix| {
                    menu_position(prefix, command).and_then(|n| cmd.indices.get(n).copied())
                };
                if let Some(index) = pick(CAPTURE) {
                    let mut draft = Draft::new(index, rules, false);
                    draft.recording = true;
                    draft.quick = true;
                    page.draft = Some(draft);
                    cx.focus(RECORD);
                    return;
                }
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
                if page.stale {
                    let query = std::mem::take(&mut page.query);
                    *page = Keyboard::new(shown, query, false, editable);
                    cx.focus(FILTER);
                } else if let Some(draft) = page.draft.take() {
                    cx.select(
                        LIST,
                        draft.alternates.first().copied().unwrap_or(draft.index) as u64,
                    );
                    cx.focus(LIST);
                } else if page.choosing {
                    *page = Keyboard::new(shown, String::new(), false, editable);
                    cx.focus("keyboard-new");
                }
            }
            _ => {
                let Some(draft) = &mut page.draft else {
                    return;
                };
                let before = &page.rules[draft.index];
                let edit = match edit {
                    Edit::Alternates if draft.alternates.len() > 1 && draft.unchanged(before) => {
                        draft.picking = true;
                        cx.focus(draft::ALTERNATES);
                        return;
                    }
                    Edit::Choose(id) if draft.picking && draft.unchanged(before) => {
                        let Some(&index) =
                            draft.alternates.iter().find(|&&index| index as u64 == id)
                        else {
                            return;
                        };
                        *draft = Draft::new(index, rules, false);
                        cx.focus(RECORD);
                        return;
                    }
                    Edit::Next if draft.alternates.len() > 1 && draft.unchanged(before) => {
                        let Some(pos) = draft.alternates.iter().position(|&i| i == draft.index)
                        else {
                            return;
                        };
                        let index = draft.alternates[(pos + 1) % draft.alternates.len()];
                        *draft = Draft::new(index, rules, false);
                        cx.focus(RECORD);
                        return;
                    }
                    Edit::Another if !draft.new && draft.unchanged(before) => {
                        *draft = Draft::new(draft.index, rules, true);
                        cx.focus(RECORD);
                        return;
                    }
                    Edit::Customize if draft.quick => {
                        draft.quick = false;
                        draft.recording = false;
                        cx.focus("keyboard-key");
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
                        if &rule == before {
                            return;
                        }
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
                saved = Some(edit);
            }
        }
        if let Some(edit) = saved.filter(|_| editable) {
            self.save_shortcut(edit, cx);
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
}
#[cfg(test)]
mod tests;
