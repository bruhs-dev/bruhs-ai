use super::*;

fn press(raw: &str, mod_is_command: bool) -> Chord {
    parse_chord(raw, mod_is_command).expect("chord")
}

#[test]
fn compiled_keymap_matches_order_conditions_and_platform_modifiers() {
    let mut rules = default_keybindings();
    for (key, command, when) in [
        ("z", "fallback", "  "),
        (
            "z",
            "override",
            "isDesktop && (calendarPageOpen || !editableFocus)",
        ),
        ("z", "broken", "isDesktop &&"),
        ("mod+shift+z", "other", "!editableFocus"),
        ("mod+f6", "named", "!editableFocus"),
        ("mod+alt+left", "arrow", ""),
        ("z", "", ""),
        ("mod+", "incomplete", ""),
    ] {
        rules.push(Keybinding {
            key: key.into(),
            command: command.into(),
            when: Some(when.into()),
        });
    }
    for mac in [false, true] {
        let map = Keymap::compile(rules.clone(), mac);
        for flags in 0..16 {
            let ctx = KeyContext {
                is_desktop: flags & 1 != 0,
                calendar_page_open: flags & 2 != 0,
                editable_focus: flags & 4 != 0,
                usage_page_open: flags & 8 != 0,
                ..KeyContext::default()
            };
            for chord in rules.iter().filter_map(|rule| parse_chord(&rule.key, mac)) {
                if (chord.command == mac && chord.ctrl != mac) || (!chord.command && !chord.ctrl) {
                    assert_eq!(
                        map.modified(
                            &chord.key,
                            chord.command || chord.ctrl,
                            chord.shift,
                            chord.alt,
                            &ctx
                        ),
                        map.resolve(&chord, &ctx)
                    );
                }
                assert_eq!(
                    map.resolve(&chord, &ctx),
                    resolve(&rules, &chord, &ctx, mac),
                    "{chord:?} {ctx:?}"
                );
            }
            for ch in ['z', 'j', 'c', '7', 'x'] {
                let chord = press(&ch.to_string(), mac);
                assert_eq!(map.unmodified(ch, &ctx), resolve(&rules, &chord, &ctx, mac));
            }
        }
    }
}

#[test]
fn crew_shortcuts_ship_bound() {
    let rows = default_keybindings();
    assert!(rows
        .iter()
        .any(|b| b.key == "mod+shift+b" && b.command == "crew.focus"));
    assert!(rows
        .iter()
        .any(|b| b.key == "mod+." && b.command == "agents.stopAll"));
    let stop = resolve(
        &rows,
        &chord_from_event("Period", ".", true, false, false, false),
        &KeyContext::default(),
        true,
    );
    assert_eq!(stop, Some("agents.stopAll"));
}

#[test]
fn mod_is_command_on_macos_and_control_elsewhere() {
    let mac = parse_chord("mod+shift+g", true).unwrap();
    assert!(mac.command && mac.shift && !mac.ctrl && mac.key == "g");
    let other = parse_chord("mod+shift+g", false).unwrap();
    assert!(other.ctrl && other.shift && !other.command);
    let command = parse_chord("cmd+k", false).unwrap();
    assert!(command.command && !command.ctrl && command.key == "k");
    assert!(parse_chord("mod", true).is_none());
    assert!(parse_chord("mod++k", true).is_some());
}

#[test]
fn event_codes_use_the_physical_key() {
    assert_eq!(event_key("KeyG", "©"), "g");
    assert_eq!(event_key("Digit1", "1"), "1");
    assert_eq!(event_key("Space", " "), "space");
    assert_eq!(event_key("Slash", "/"), "/");
    assert_eq!(event_key("BracketLeft", "["), "[");
    assert_eq!(event_key("Escape", "Escape"), "escape");
    assert_eq!(event_key("ArrowUp", "ArrowUp"), "up");
}

#[test]
fn the_last_matching_rule_wins() {
    let rules = vec![
        Keybinding {
            key: "mod+k".into(),
            command: "first".into(),
            when: None,
        },
        Keybinding {
            key: "mod+k".into(),
            command: "second".into(),
            when: Some("terminalFocus".into()),
        },
        Keybinding {
            key: "mod+k".into(),
            command: "third".into(),
            when: Some("!terminalFocus".into()),
        },
    ];
    let pressed = press("mod+k", true);
    let idle = KeyContext::default();
    assert_eq!(resolve(&rules, &pressed, &idle, true), Some("third"));
    let typing = KeyContext {
        terminal_focus: true,
        ..KeyContext::default()
    };
    assert_eq!(resolve(&rules, &pressed, &typing, true), Some("second"));
}

#[test]
fn a_broken_when_clause_is_skipped() {
    let rules = vec![
        Keybinding {
            key: "mod+f".into(),
            command: "broken".into(),
            when: Some("terminalFocus &&".into()),
        },
        Keybinding {
            key: "mod+f".into(),
            command: "chat.find".into(),
            when: Some("!terminalFocus && !previewFocus".into()),
        },
    ];
    let pressed = press("mod+f", true);
    assert_eq!(
        resolve(&rules, &pressed, &KeyContext::default(), true),
        Some("chat.find")
    );
    assert!(!when_syntax_ok("terminalFocus &&"));
    assert!(when_syntax_ok("a || b && c"));
    let ctx = KeyContext {
        terminal_focus: true,
        ..KeyContext::default()
    };
    assert!(!when_holds(Some("a || b && c"), &ctx));
    assert!(when_holds(Some("terminalFocus || madeUp"), &ctx));
    assert!(!when_holds(Some("madeUp"), &KeyContext::default()));
}

#[test]
fn and_binds_tighter_than_or_and_parentheses_group() {
    let ctx = KeyContext {
        terminal_open: true,
        ..KeyContext::default()
    };
    // `&&` binds tighter, so the open terminal makes this true.
    // The other grouping would require preview focus and be false.
    assert!(when_holds(
        Some("terminalOpen || terminalFocus && previewFocus"),
        &ctx
    ));
    assert!(!when_holds(
        Some("(terminalOpen || terminalFocus) && previewFocus"),
        &ctx
    ));
    assert!(when_holds(Some("!!terminalOpen"), &ctx));
}

#[test]
fn existing_profiles_receive_both_platform_variants_of_new_focus_shortcuts() {
    let defaults = default_keybindings();
    let saved: Vec<_> = defaults
        .iter()
        .filter(|rule| !rule.command.starts_with("workspace.focus"))
        .cloned()
        .collect();
    let migrated = fill_new_defaults(&saved, &defaults);
    let desktop = KeyContext {
        is_desktop: true,
        ..KeyContext::default()
    };
    let web = KeyContext {
        is_web: true,
        ..KeyContext::default()
    };
    for (native, browser, command) in [
        ("f6", "mod+f6", "workspace.focusNext"),
        ("shift+f6", "mod+shift+f6", "workspace.focusPrevious"),
    ] {
        let native = parse_chord(native, true).unwrap();
        let browser = parse_chord(browser, true).unwrap();
        assert_eq!(resolve(&migrated, &native, &desktop, true), Some(command));
        assert_eq!(resolve(&migrated, &native, &web, true), Some(command));
        assert_eq!(resolve(&migrated, &browser, &web, true), Some(command));
        assert_eq!(resolve(&migrated, &browser, &desktop, true), None);
    }
}

#[test]
fn new_defaults_keep_a_customized_command_and_append_a_new_one() {
    let defaults = default_keybindings();
    assert!(defaults.iter().all(|rule| {
        rule.key.is_empty() && UNBOUND_BY_DEFAULT.contains(&rule.command.as_str())
            || parse_chord(&rule.key, true).is_some()
    }));
    assert_eq!(fill_new_defaults(&defaults, &defaults), defaults);

    let mut saved = defaults.clone();
    let palette = saved
        .iter_mut()
        .find(|rule| rule.command == "command.palette")
        .unwrap();
    palette.key = "mod+shift+k".into();
    let extra = Keybinding {
        key: "mod+shift+h".into(),
        command: "host.cycle".into(),
        when: None,
    };
    let mut with_new = defaults.clone();
    with_new.push(extra);
    let filled = fill_new_defaults(&saved, &with_new);
    assert_eq!(
        filled
            .iter()
            .find(|rule| rule.command == "command.palette")
            .map(|rule| rule.key.as_str()),
        Some("mod+shift+k")
    );
    assert_eq!(
        filled.last().map(|rule| rule.command.as_str()),
        Some("host.cycle")
    );
    assert_eq!(
        filled
            .iter()
            .filter(|rule| rule.command == "chat.new")
            .count(),
        3
    );
    assert_eq!(stored_keybindings(None).len(), defaults.len());
    assert_eq!(
        gpui_shortcut("mod+shift+g").as_deref(),
        Some(if cfg!(target_os = "macos") {
            "cmd-shift-g"
        } else {
            "ctrl-shift-g"
        })
    );
    assert_eq!(gpui_shortcut("alt+w").as_deref(), Some("alt-w"));
    assert_eq!(gpui_shortcut("/").as_deref(), Some("/"));
    let palette = press("mod+k", true);
    assert!(chord_claimed(&defaults, &palette, true));
    let mut cleared = defaults;
    cleared
        .iter_mut()
        .find(|rule| rule.command == "command.palette")
        .expect("palette")
        .key
        .clear();
    assert!(!chord_claimed(&cleared, &palette, true));
}

#[test]
fn model_picker_hides_the_thread_jumps() {
    let rules = default_keybindings();
    let pressed = chord_from_event("Digit1", "1", true, false, false, false);
    assert_eq!(
        resolve(&rules, &pressed, &KeyContext::default(), true),
        Some("thread.jump.1")
    );
    let picking = KeyContext {
        model_picker_open: true,
        ..KeyContext::default()
    };
    assert_eq!(resolve(&rules, &pressed, &picking, true), None);
}
