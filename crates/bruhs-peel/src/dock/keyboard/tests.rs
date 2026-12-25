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
            assert!(node.bounds.y >= list.y && node.bounds.y + node.bounds.height <= list.y + band);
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
        .any(|i| i.label.as_ref() == "Go back" && i.detail.as_deref() == Some("Outside terminal")));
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

#[test]
fn keyboard_alternates_with_long_conditions_keep_the_action_name_visible() {
    struct Cell(Vec<Keybinding>);
    impl peel::App for Cell {
        type Action = ();
        fn view(&self) -> View<()> {
            let item = Item::new(0, "Pin thread").detail("Conditional");
            command_shortcuts_cell(&item, appearance::theme(), &self.0)
        }
        fn update(&mut self, (): (), _: &mut Context<()>) {}
    }
    let mut rules = Vec::new();
    for i in 0..10 {
        rules.push(Keybinding {
            command: "thread.pin".into(),
            key: format!("mod+{i}"),
            when: Some("composerFocus || ".repeat(58) + "terminalFocus"),
        });
    }
    let ui = Session::new(Cell(rules), 704., 85.);
    assert!(
        ui.node("action").unwrap().bounds.width >= 120.,
        "Long conditions hid the shortcut name"
    );
    assert_eq!(
        ui.node("keyboard-more").unwrap().control.name(),
        "10 shortcuts"
    );
}

#[test]
fn keyboard_builder_handles_unknown_flags_invalid_syntax_and_empty_groups() {
    let mut ui = page();
    find(&mut ui, "Pin thread");
    assert!(ui.input("keyboard-builder", Input::Activate));
    assert!(ui.input("keyboard-when-group-0", Input::Activate));
    let expression = |ui: &Session<Sidebar>| {
        let peel::Control::Field { value, .. } = &ui.node("keyboard-when").unwrap().control else {
            panic!("When expression")
        };
        value.to_string()
    };
    assert_eq!(expression(&ui), "terminalFocus || !terminalFocus");
    assert!(ui.input("keyboard-when-remove-1", Input::Activate));
    assert_eq!(expression(&ui), "!terminalFocus");
    assert!(ui.input("keyboard-when-remove-0", Input::Activate));
    assert_eq!(expression(&ui), "");
    assert!(ui.input("keyboard-when-condition-0", Input::Activate));
    assert!(ui.input("keyboard-when-group-0", Input::Activate));
    assert_eq!(
        expression(&ui),
        "terminalFocus && (terminalFocus || !terminalFocus)"
    );
    assert!(ui.input("keyboard-when", Input::Edit("mysteryFocus".into())));
    assert!(ui
        .node("keyboard-unknown-0")
        .unwrap()
        .control
        .name()
        .contains("mysteryFocus"));
    assert!(ui.input("keyboard-when", Input::Edit("bad &&".into())));
    assert!(ui.node("keyboard-invalid-condition").is_some());
    assert!(ui.node("keyboard-when-group-0").is_none());
    assert!(ui.input("keyboard-condition-done", Input::Activate));
    assert_eq!(expression(&ui), "bad &&");
    assert!(!ui.input("keyboard-save", Input::Activate));
}

#[test]
fn keyboard_reload_button_reads_current_file_without_writes_and_preserves_filtered_alternative() {
    let disk = Arc::new(Disk::default());
    let mut ui = with_disk(disk.clone());
    let mut rules = default_keybindings();
    rules.reverse();
    assert!(ui.input(FILTER, Input::Edit("chat.new mod+shift+o".into())));
    disk.edit(rules.clone());
    assert!(ui.input("keyboard-refresh", Input::Activate));
    assert!(!ui.input("keyboard-refresh", Input::Activate));
    settle(&mut ui);
    assert_eq!(ui.model().keybindings.rules.as_ref(), &rules);
    assert!(disk.saved.lock().unwrap().is_empty());
    assert!(disk.opened.lock().unwrap().is_empty());
    assert!(ui.input(FILTER, Input::Activate));
    assert!(
        matches!(&ui.node("keyboard-key").unwrap().control,peel::Control::Field{value,..} if value=="mod+shift+o")
    );
}

#[cfg(target_os = "macos")]
#[test]
fn keyboard_keycap_records_only_the_pressed_alternative_and_retains_its_condition() {
    let disk = Arc::new(Disk::default());
    let mut ui = with_disk(disk.clone());
    let mut rules = default_keybindings();
    let index = rules
        .iter()
        .position(|r| r.command == "sidebar.toggle")
        .unwrap();
    let mut extra = rules[index].clone();
    extra.key = "mod+r".into();
    extra.when = Some("composerFocus && !turnRunning".into());
    rules.push(extra.clone());
    disk.edit(rules.clone());
    ui.dispatch(change(Edit::Poll));
    settle(&mut ui);
    assert!(ui.input(FILTER, Input::Edit("Toggle sidebar".into())));
    assert!(
        ui.input(LIST, Input::ContextMenu(index as u64, "keyboard-capture-2")),
        "second keycap must record the second shortcut"
    );
    assert_eq!(ui.take_focus(), Some(RECORD));
    assert!(ui.shortcut(Shortcut::character('y', true, false), Some(RECORD)));
    assert!(ui.input("keyboard-save", Input::Activate));
    settle(&mut ui);
    extra.key = "mod+shift+y".into();
    *rules.last_mut().unwrap() = extra;
    assert_eq!(disk.contents().as_ref(), Some(&rules));
    assert!(ui.input(
        LIST,
        Input::ContextMenu(index as u64, "keyboard-menu-remove-2")
    ));
    settle(&mut ui);
    assert_eq!(disk.contents(), Some(default_keybindings()));
}

#[test]
fn keyboard_recording_is_suspended_while_the_condition_field_has_focus() {
    let mut ui = page();
    find(&mut ui, "Toggle sidebar");
    assert!(ui.input(RECORD, Input::Activate));
    assert!(
        !ui.shortcut(
            Shortcut::character('a', false, false),
            Some("keyboard-when")
        ),
        "editing the condition must not record Select All"
    );
    assert!(!ui.input("keyboard-save", Input::Activate));
    assert!(ui.shortcut(Shortcut::character('r', false, false), Some(RECORD)));
}

#[test]
fn keyboard_outside_edits_invalidate_pending_removal_from_the_old_menu() {
    let disk = Arc::new(Disk::default());
    let mut ui = with_disk(disk.clone());
    let mut rules = default_keybindings();
    let index = rules
        .iter()
        .position(|r| r.command == "sidebar.toggle")
        .unwrap();
    let peel::Control::List {
        context: Some(choose),
        ..
    } = &ui.node(LIST).unwrap().control
    else {
        panic!("menu")
    };
    let pending = choose(index as u64, "keyboard-menu-remove-1");
    rules[index].key = "mod+shift+y".into();
    disk.edit(rules.clone());
    ui.dispatch(change(Edit::Poll));
    settle(&mut ui);
    ui.dispatch(pending);
    settle(&mut ui);
    assert!(
        disk.saved.lock().unwrap().is_empty(),
        "a stale menu must not remove the replacement shortcut"
    );
    assert_eq!(ui.model().keybindings.rules.as_ref(), &rules);
}

#[cfg(target_os = "macos")]
fn editable_chat() -> Session<Sidebar> {
    let data = br#"{"threads":[{"id":"t","title":"Title","project_name":"","messages":[]}]}"#;
    let model = crate::snapshot::decode(data, crate::EpochMs::now()).unwrap();
    Session::new(model, 1280., 740.)
}

#[cfg(target_os = "macos")]
#[test]
fn keyboard_records_slash_before_settings_search_and_uses_the_matching_rule_only_outside_text() {
    let mut ui = editable_chat();
    assert!(ui.input("settings", Input::Activate));
    assert!(ui.input(LINK, Input::Activate));
    find(&mut ui, "Toggle sidebar");
    assert!(ui.input("keyboard-add", Input::Activate));
    assert!(ui.input(RECORD, Input::Activate));
    assert!(ui.character('/', Some(RECORD)));
    assert_eq!(
        ui.take_focus(),
        Some("keyboard-when"),
        "the recorder must handle slash before Settings search"
    );
    assert!(ui.input(
        "keyboard-when",
        Input::Edit("composerDraft && !editableFocus".into())
    ));
    assert!(ui.input("keyboard-save", Input::Activate));
    assert!(ui.input("settings-close", Input::Activate));
    let _ = ui.take_focus();
    assert!(ui.model().threads[&ui.model().current].draft.is_empty());
    assert!(ui.character('/', None));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(ui.input("draft", Input::Edit("Keep this 🍊".into())));
    assert!(!ui.character('/', Some("draft")));
    assert!(!ui.character('/', Some("filter")));
    assert!(ui.node("threads").is_some());
    assert!(ui.character('/', None));
    assert!(ui.node("threads").is_none());
    assert!(ui.character('/', None));
    assert!(ui.node("threads").is_some());
    assert_eq!(
        ui.model().threads[&ui.model().current].draft,
        "Keep this 🍊"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn keyboard_unmodified_palette_binding_keeps_text_and_respects_context_after_reload() {
    let disk = Arc::new(Disk::default());
    let mut ui = with_disk(disk.clone());
    let mut rules = default_keybindings();
    rules.push(Keybinding {
        command: "command.palette".into(),
        key: "g".into(),
        when: Some("isDesktop && !editableFocus".into()),
    });
    disk.edit(rules);
    ui.dispatch(change(Edit::Poll));
    settle(&mut ui);
    assert!(ui.input("settings-close", Input::Activate));
    assert!(!ui.character('g', Some("draft")));
    assert!(!ui.character('g', Some("filter")));
    assert!(
        ui.character('g', Some("threads")),
        "a matching unmodified key should open the palette"
    );
    assert!(ui.node("command-query").is_some());
    assert!(!ui.character('g', Some("command-query")));
    assert!(ui.input("command-query", Input::Cancel));
    assert_eq!(ui.take_focus(), Some("threads"));
    disk.edit(default_keybindings());
    ui.dispatch(change(Edit::Poll));
    settle(&mut ui);
    assert!(!ui.character('g', Some("threads")));
    assert!(disk.saved.lock().unwrap().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn keyboard_palette_chords_leave_the_project_chooser_open_and_preserve_its_query() {
    let mut ui = editable_chat();
    assert!(ui.input("draft", Input::Edit("Keep my draft".into())));
    assert!(ui.input("choose", Input::Activate));
    assert!(ui.input("project-filter", Input::Edit("orchard".into())));
    assert!(
        !ui.shortcut(
            Shortcut::character('k', false, false),
            Some("project-filter")
        ),
        "palette chord must not dismiss the project chooser"
    );
    assert!(
        matches!(&ui.node("project-filter").unwrap().control, peel::Control::Field{value,..} if value == "orchard")
    );
    assert!(!ui.shortcut(
        Shortcut::character('b', false, false),
        Some("project-filter")
    ));
    assert!(ui.input("project-filter", Input::Cancel));
    assert_eq!(
        ui.model().threads[&ui.model().current].draft,
        "Keep my draft"
    );
}

#[test]
#[cfg(target_os = "macos")]
fn cards_line_up_with_the_search_row() {
    let mut ui = page();
    ui.resize(800., 700.);
    let list = ui.node(LIST).unwrap().bounds;
    let search = ui.node(FILTER).unwrap().bounds;
    let file = ui.node(FILE).unwrap().bounds;
    let margin = f64::from(CARD_MARGIN);
    assert_eq!(list.x + margin, search.x, "{list:?} {search:?}");
    assert_eq!(
        list.x + list.width - margin,
        file.x + file.width,
        "{list:?} {file:?}"
    );
}

#[test]
fn keyboard_condition_caption_fills_its_line_below_the_keys() {
    struct Captioned;
    impl peel::App for Captioned {
        type Action = ();
        fn view(&self) -> View<()> {
            let item = Item::new(0, "Find in conversation").detail("Conditional");
            let rules = [Keybinding {
                command: "chat.find".into(),
                key: "f10".into(),
                when: Some("!terminalFocus".into()),
            }];
            command_shortcuts_cell(&item, appearance::theme(), &rules)
        }
        fn update(&mut self, (): (), _: &mut peel::Context<()>) {}
    }
    let ui = Session::new(Captioned, 600., 80.);
    let caption = ui.node("keyboard-when").expect("the condition caption");
    let keys = f64::from(KEYCAP_TOP + 24);
    assert_eq!(caption.bounds.y, keys + 2.);
    let peel::Control::Label {
        style: Some(style), ..
    } = &caption.control
    else {
        panic!("the condition is a styled label")
    };
    assert_eq!(caption.bounds.height, 18., "the caption is cut short");
    assert_eq!(style.line_height, Some(18.));
}
