use super::*;
mod quick;
const ALWAYS_HELP: &str = "Leave the condition blank to use the shortcut everywhere.";

pub(super) struct Draft {
    pub(super) index: usize,
    pub(super) new: bool,
    pub(super) original: Option<Keybinding>,
    pub(super) alternates: Vec<usize>,
    pub(super) recording: bool,
    pub(super) quick: bool,
    pub(super) key: String,
    pub(super) when: String,
    pub(super) picking: bool,
    builder: Option<condition::Builder>,
}

impl Draft {
    pub(super) fn new(index: usize, rules: &[Keybinding], new: bool) -> Self {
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
            quick: false,
            builder: None,
            picking: false,
            key: if new { String::new() } else { rule.key.clone() },
            when: if new {
                String::new()
            } else {
                rule.when.clone().unwrap_or_default()
            },
        }
    }

    pub(super) fn proposal(
        &self,
        rules: &[Keybinding],
    ) -> Result<(Keybinding, Chord), &'static str> {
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
                "Press a letter, number, symbol, function key or key combination. Esc cancels."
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
        let plain =
            (mac && !matches!(
                rule.command.as_str(),
                "draft.stash" | "voice.dictate" | "dialog.dismiss"
            ) || Sidebar::calendar_key(&rule.command).is_some()
                || matches!(
                    rule.command.as_str(),
                    "task.new"
                        | "composer.focus"
                        | "view.knowledge"
                        | "view.inbox"
                        | "navigation.back"
                        | "navigation.forward"
                        | "thread.continueInWorkbench"
                        | "agents.stopAll"
                )
                || rule.command.starts_with("usage."))
                && !target.command
                && !target.ctrl
                && !target.shift
                && !target.alt
                && target.key.len() == 1;
        if !target.command && !target.ctrl && target.alt {
            return "Alt shortcuts leave text editing to the system.".into();
        }
        if !primary
            && !plain
            && !target
                .key
                .strip_prefix('f')
                .is_some_and(|n| n.parse::<u8>().is_ok())
        {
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
        ALWAYS_HELP.into()
    }
}

pub(super) const ALTERNATES: Key = "keyboard-alternate-list";
const CHOOSE: Key = "keyboard-alternates";
pub(super) const BUILDER: Key = "keyboard-builder";

impl Draft {
    pub(super) fn unchanged(&self, rule: &Keybinding) -> bool {
        !self.recording
            && self.key == rule.key
            && self.when == rule.when.as_deref().unwrap_or_default()
    }

    pub(super) fn rebase(&mut self, old: &[Keybinding], fresh: &[Keybinding]) -> bool {
        let before = &old[self.index];
        let mut matches = fresh.iter().enumerate().filter(|(_, rule)| *rule == before);
        let Some((index, _)) = matches.next() else {
            self.recording = false;
            return false;
        };
        if matches.next().is_some() {
            self.recording = false;
            return false;
        }
        let next = Self::new(index, fresh, self.new);
        self.index = next.index;
        self.original = next.original;
        self.alternates = next.alternates;
        true
    }

    pub(super) fn nested(&mut self, edit: &Edit, stale: bool, cx: &mut Context<Action>) -> bool {
        if self.picking {
            match edit {
                Edit::Cancel => {
                    self.picking = false;
                    cx.focus(CHOOSE);
                }
                Edit::Choose(_) if !stale => return false,
                _ => {}
            }
            return true;
        }
        if let Some(builder) = &mut self.builder {
            if builder.update(edit, &mut self.when, cx) {
                self.builder = None;
                cx.focus(BUILDER);
            }
            return true;
        }
        if matches!(edit, Edit::Builder) {
            self.recording = false;
            self.builder = Some(condition::Builder::default());
            cx.focus("keyboard-when");
            return true;
        }
        false
    }

    fn alternatives(&self, rules: &[Keybinding]) -> View<Action> {
        let rows = Rows::new(self.alternates.iter().map(|&index| {
            let rule = &rules[index];
            let scope = rule
                .when
                .as_deref()
                .filter(|s| !s.is_empty())
                .map_or("Always", condition_label);
            Item::new(index as u64, display(&rule.key)).detail(scope)
        }))
        .expect("distinct shortcut indices");
        column([
            row([
                heading("keyboard-title", command_label(&rules[self.index].command)),
                button("keyboard-back", "Back", change(Edit::Cancel)).width(72),
            ])
            .height(32)
            .center_items(),
            list_box(ALTERNATES, "Choose a shortcut", rows, |id| {
                change(Edit::Choose(id))
            })
            .active_row(self.index as u64),
        ])
        .gap(10)
    }
}

pub(super) fn view(
    draft: &Draft,
    rules: &[Keybinding],
    map: &Keymap,
    top: u16,
    inset: u16,
    stale: bool,
    width: f64,
) -> View<Action> {
    if let Some(builder) = &draft.builder {
        return builder.view(&draft.when, top, inset);
    }
    if draft.picking {
        return column([draft.alternatives(rules).width(PAGE_WIDTH)])
            .center_items()
            .padding_xy(inset, top);
    }
    let rule = &rules[draft.index];
    let proposed = draft.proposal(rules);
    let message = draft.message(map, &proposed);
    let valid = proposed.is_ok_and(|(next, _)| next != *rule) && !draft.recording && !stale;
    if draft.quick && !stale {
        let content = quick::view(draft, rule, valid, &message, width);
        return column([content.width(PAGE_WIDTH)])
            .center_items()
            .padding_xy(inset, top)
            .scroll_y_fit("keyboard-editor-scroll")
            .scroll_label("Edit shortcut");
    }
    let switch = !stale && draft.unchanged(rule);
    let cancel = change(Edit::Cancel);
    let theme = appearance::theme();
    let mut content = vec![heading("keyboard-title", command_label(&rule.command)).height(30)];
    if stale {
        content.push(
            label(
                "keyboard-stale",
                "This binding changed on disk. Copy your edits before closing this draft.",
            )
            .height(44)
            .control_style(ControlStyle {
                wrap_label: true,
                text: theme.body,
                ..Default::default()
            }),
        );
    }
    if draft.alternates.len() > 1 {
        let pos = draft
            .alternates
            .iter()
            .position(|&i| i == draft.index)
            .unwrap_or_default()
            + 1;
        content.push(
            row([
                button(CHOOSE, "Choose shortcut", change(Edit::Alternates)).enabled(switch),
                button(
                    "keyboard-next",
                    format!("Next ({pos} of {})", draft.alternates.len()),
                    change(Edit::Next),
                )
                .enabled(switch),
            ])
            .height(32),
        );
    }
    let scope = draft.when.trim();
    let name = if scope.is_empty() {
        "Always"
    } else if condition_label(scope) == scope {
        "Edit conditions"
    } else {
        condition_label(scope)
    };
    content.extend([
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
            .enabled(!stale)
            .width(126),
        ])
        .height(34),
        row([
            label("keyboard-when-title", "When").width(54),
            button(BUILDER, name, change(Edit::Builder))
                .control_style(appearance::outline(&theme, theme.surface))
                .accessibility(format!("Edit shortcut conditions, {name}")),
        ])
        .height(32)
        .center_items(),
        input(
            "keyboard-when",
            "Condition (optional)",
            &draft.when,
            |text| change(Edit::When(text)),
        )
        .on_submit(change(Edit::Save))
        .on_cancel(cancel.clone())
        .height(32),
        label("keyboard-feedback", message)
            .height(48)
            .control_style(ControlStyle {
                wrap_label: true,
                text: theme.secondary,
                ..Default::default()
            }),
        row([
            button("keyboard-cancel", "Cancel", cancel),
            button("keyboard-save", "Save", change(Edit::Save))
                .enabled(valid)
                .background(theme.selection)
                .corner_radius(7),
        ])
        .height(34),
    ]);
    if !draft.new {
        content.push(
            row([
                button("keyboard-add", "Add another", change(Edit::Another)).enabled(switch),
                button("keyboard-reset", "Reset", change(Edit::Reset))
                    .enabled(!stale && draft.original.as_ref().is_some_and(|r| r != rule)),
                button("keyboard-remove", "Remove", change(Edit::Remove))
                    .enabled(!stale && !rule.key.is_empty()),
            ])
            .height(34),
        );
    }
    column([column(content).gap(8).width(PAGE_WIDTH)])
        .center_items()
        .padding_xy(inset, top)
        .scroll_y_fit("keyboard-editor-scroll")
        .scroll_label("Edit shortcut")
}
