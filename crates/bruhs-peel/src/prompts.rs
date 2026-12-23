use super::{format_relative_ms, Action, EpochMs, RelativeTimeStyle, Sidebar};
use bruhs_models::logic::saved_prompt::{stash_preview, StashEntry, STASH_PREVIEW_CHARS};
use peel::{button, column, label, list_box, row, Context, Item, Rows, View};
use std::{collections::HashSet, io, sync::Arc};

#[derive(Clone)]
pub(super) enum Command {
    Open,
    Close,
    Stash,
    Save,
    ToggleDelete,
    Choose(u64),
}

#[derive(Default)]
pub(super) struct Prompts {
    entries: Vec<(u64, Arc<StashEntry>)>,
    next: u64,
    open: bool,
    deleting: bool,
}

impl Prompts {
    pub fn load(entries: Vec<StashEntry>) -> io::Result<Self> {
        let mut ids = HashSet::new();
        for item in &entries {
            let mut end = 0;
            if item.id.trim().is_empty()
                || !ids.insert(&item.id)
                || item.chips.iter().any(|chip| {
                    let invalid = chip.start < end
                        || chip.start >= chip.end
                        || item.text.get(chip.start..chip.end).is_none();
                    end = chip.end;
                    invalid
                })
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Invalid saved prompt",
                ));
            }
        }
        Ok(Self {
            next: entries.len() as u64,
            entries: (0..).zip(entries.into_iter().map(Arc::new)).collect(),
            ..Self::default()
        })
    }

    pub fn snapshot(&self) -> Vec<Arc<StashEntry>> {
        self.entries.iter().map(|(_, item)| item.clone()).collect()
    }

    pub fn close(&mut self) {
        self.open = false;
        self.deleting = false;
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn panel(&self, can_save: bool, compact: bool) -> View<Action> {
        let height = if compact { 44 } else { 32 };
        let now = EpochMs::now();
        let rows = Rows::new(self.entries.iter().map(|(key, entry)| {
            Item::new(*key, stash_preview(&entry.text, STASH_PREVIEW_CHARS)).detail(
                format_relative_ms(entry.at_ms, now, RelativeTimeStyle::Compact),
            )
        }))
        .expect("unique prompt keys");
        let list = if rows.items().is_empty() {
            label("empty-prompts", "No saved prompts")
        } else {
            list_box(
                "saved-prompts",
                if self.deleting {
                    "Delete saved prompt"
                } else {
                    "Saved prompts"
                },
                rows,
                |key| Action::Prompt(Command::Choose(key)),
            )
        };
        column([
            row([
                label(
                    "prompt-title",
                    if self.deleting {
                        "Choose a prompt to delete"
                    } else {
                        "Saved prompts"
                    },
                ),
                button("close-prompts", "Close", Action::Prompt(Command::Close)).width(74),
            ])
            .height(height),
            row([
                button(
                    "save-prompt",
                    "Save current prompt",
                    Action::Prompt(Command::Save),
                )
                .enabled(can_save && !self.deleting),
                button(
                    "delete-prompt",
                    if self.deleting { "Cancel" } else { "Delete…" },
                    Action::Prompt(Command::ToggleDelete),
                )
                .enabled(!self.entries.is_empty())
                .width(96),
            ])
            .height(height),
            list,
        ])
    }
}

impl Sidebar {
    const FOOTER_GAP: u16 = 4;
    pub(crate) const MODEL_AND_EFFORT: u16 = 104;
    pub(crate) const FULL_CHIPS: f64 = 210.;
    pub(crate) const FOOTER_INSETS: u16 = 2 * (12 + 12);

    fn prompt_control_height(compact: bool) -> u16 {
        if compact {
            44
        } else {
            bruhs_ui::tokens::CONTROL_HEIGHT
        }
    }

    pub(super) fn prompt_footer_height(&self, compact: bool, pane_width: f64) -> u16 {
        let height = Self::prompt_control_height(compact);
        if self.split_footer(compact, pane_width) {
            height * 2 + Self::FOOTER_GAP
        } else {
            height
        }
    }

    pub(super) fn split_footer(&self, compact: bool, pane_width: f64) -> bool {
        self.dictation().is_some()
            && pane_width
                < if cfg!(target_os = "macos") {
                    if compact {
                        50. + 96. + 44. + 78. + 50. + 8. + 72.
                    } else {
                        50. + 72. + 30. + 78. + 38. + 8. + 72.
                    }
                } else {
                    458.
                }
    }

    pub fn prompt_footer(&self, compact: bool, pane_width: f64) -> View<Action> {
        use peel::spacer;
        let count = self.prompts.entries.len();
        let action = if self.prompts.is_open() {
            Command::Close
        } else {
            Command::Open
        };
        let attach = self.live.as_ref().is_some_and(|live| live.store.is_some());
        let camera = self.live.as_ref().filter(|live| {
            live.store
                .as_ref()
                .is_some_and(crate::chat::FileStore::can_capture)
        });
        let height = Self::prompt_control_height(compact);
        let native_files = attach && cfg!(target_os = "macos");
        let file_gap = if native_files { 4 } else { 0 };
        let slot = height + file_gap;
        let camera_width = if camera.is_some() { slot } else { 0 };
        let file_width = if attach {
            slot + u16::from(native_files) + camera_width
        } else {
            0
        };
        let split = self.split_footer(compact, pane_width);
        let mic_gap = if native_files { 6 } else { 4 };
        let mic_width = if self.dictation().is_none() {
            0
        } else if native_files {
            height + mic_gap
        } else if pane_width >= 600. {
            142
        } else {
            56
        };
        let mic_size = mic_width.saturating_sub(mic_gap);
        let tight = attach && pane_width - f64::from(camera_width + mic_width) < 360.;
        let short = !cfg!(target_os = "macos")
            && pane_width - f64::from(mic_width) < if attach { 464. } else { 420. };
        let title = format!("Saved prompts ({count})");
        let footer_text = || peel::TextStyle {
            foreground: Some(crate::appearance::composer().action),
            ..crate::appearance::small_action()
        };
        let action_button = |button, radius| {
            crate::appearance::composer().composer_action(
                button,
                radius,
                crate::appearance::drop_fill(),
            )
        };
        let mac = cfg!(target_os = "macos");
        let chip = mac && !compact;
        let show_count =
            mac && count > 0 && (split || pane_width - f64::from(file_width + mic_width) >= 350.);
        let caption = if show_count {
            count.to_string()
        } else if short {
            "Saved".to_owned()
        } else {
            title.clone()
        };
        let count_width = if show_count {
            34 + crate::appearance::small_action_width(&caption, footer_text().size)
        } else {
            0
        };
        let trigger = button("stash", caption, Action::Prompt(action))
            .expanded(self.prompts.is_open())
            .control_style(peel::ControlStyle {
                text: footer_text(),
                accessibility_label: Some(title),
                radius: 4,
                svg: mac.then(|| crate::appearance::icon(crate::icons::BOOKMARK, "").bytes),
                svg_size: Some(12),
                icon_only: mac && !show_count,
                ..Default::default()
            });
        let trigger = action_button(trigger, 4);
        let mut controls = vec![spacer().width(if native_files { 12 } else { 11 })];
        if attach {
            let title = if cfg!(target_os = "macos") {
                "Attach files"
            } else {
                "+"
            };
            controls.push(action_button(
                button("attach", title, Action::Files(crate::chat::FileEvent::Pick))
                    .control_style(peel::ControlStyle {
                        text: footer_text(),
                        accessibility_label: Some("Attach files".into()),
                        ..Default::default()
                    })
                    .icon(crate::appearance::icon(crate::icons::PAPERCLIP, "").bytes)
                    .width(height)
                    .height(height),
                8,
            ));
            controls.push(spacer().width(file_gap));
        }
        if let Some(live) = camera {
            controls.push(action_button(
                button(
                    "capture",
                    "Capture a window",
                    Action::Files(crate::chat::FileEvent::Capture),
                )
                .enabled(!live.capturing)
                .control_style(peel::ControlStyle {
                    text: footer_text(),
                    ..Default::default()
                })
                .icon(crate::appearance::icon(crate::icons::CAMERA, "").bytes)
                .width(height)
                .height(height),
                8,
            ));
            controls.push(spacer().width(file_gap));
        }
        let left;
        if mac {
            let (width, chip_height) = if chip { (30, 24) } else { (height, height) };
            left = width.max(count_width);
            controls.push(trigger.width(left).height(chip_height));
        } else {
            left = if tight {
                60
            } else if short {
                78
            } else {
                174
            };
            controls.push(trigger.width(left).height(height));
        }
        controls.push(spacer());
        let top = if split {
            let leading = std::mem::replace(&mut controls, vec![spacer().width(11), spacer()]);
            Some(row(leading).gap(0).center_items().height(height))
        } else {
            None
        };
        let access = self
            .live
            .as_ref()
            .and_then(|live| live.access_for(&self.threads[&self.current]).chip(height));
        let access_gap = 6;
        let context = self.threads[&self.current]
            .reply
            .latest_context_reading()
            .map(crate::chat::context_meter::ring);
        let fixed = if split { 0 } else { left + file_width }
            + access.as_ref().map_or(0, |(_, width)| width + access_gap)
            + context
                .as_ref()
                .map_or(0, |_| crate::chat::context_meter::BOX + access_gap)
            + mic_width;
        let action_gap = if native_files {
            6
        } else if mac {
            8
        } else {
            0
        };
        let mut stop = None;
        let submit = match &self.live {
            Some(live) => Some(
                self.mention_button(height)
                    .or_else(|| self.local_button(height))
                    .unwrap_or_else(|| {
                        let thread = &self.threads[&self.current];
                        stop = live.stop_button(thread, height).filter(|_| !compact);
                        let icon_only = if chip && native_files {
                            let required = fixed
                                + u16::from(native_files)
                                + Self::FOOTER_INSETS
                                + action_gap
                                + crate::chat::Live::INTERRUPT_WIDTH
                                + Self::MODEL_AND_EFFORT;
                            pane_width < f64::from(required)
                        } else {
                            tight
                        };
                        live.button(thread, height, icon_only)
                    }),
            ),
            None if chip => Some((crate::chat::disabled_send_button(height), height)),
            None => None,
        };
        let trailing = u16::from(native_files);
        let offline = self.live.is_none() && submit.is_some();
        let lead = if offline { 9 + height + 6 } else { action_gap };
        let stop_gap = crate::chat::STOP_GAP;
        let stop_width = stop.as_ref().map_or(0, |_| {
            if cfg!(target_os = "macos") {
                height
            } else {
                72
            }
        });
        let reserved = fixed
            + trailing
            + stop_width
            + if stop.is_some() { stop_gap } else { 0 }
            + submit.as_ref().map_or(0, |(_, width)| width + lead);
        let spare = mic_gap.saturating_sub(1) + lead;
        let room = pane_width - f64::from(reserved + Self::FOOTER_INSETS);
        let packed = chip
            && native_files
            && mic_width > 0
            && room >= f64::from(Self::MODEL_AND_EFFORT)
            && room + f64::from(spare) < Self::FULL_CHIPS;
        let reserved = if packed { reserved - spare } else { reserved };
        let unused = self.model_controls(&mut controls, height, pane_width, reserved);
        let (mic_gap, lead) = if packed {
            let before = unused.div_ceil(2).min(lead);
            (mic_gap.min(1 + unused - before), before)
        } else {
            (mic_gap, lead)
        };
        if let Some((chip, _)) = access {
            controls.push(spacer().width(access_gap));
            controls.push(chip);
        }
        if let Some(ring) = context {
            controls.push(spacer().width(access_gap));
            controls.push(ring);
        }
        if let Some((button, _)) = submit {
            controls.push(spacer().width(lead));
            if let Some((title, compact_title, enabled)) = self.dictation_button() {
                use crate::chat::DictationCommand::Start;
                controls.push(action_button(
                    peel::button(
                        "dictate",
                        if native_files || pane_width >= 600. {
                            title
                        } else {
                            compact_title
                        },
                        Action::Dictate(Start(None, None)),
                    )
                    .enabled(enabled)
                    .on_editor_selection("draft", |range| Action::Dictate(Start(Some(range), None)))
                    .control_style(peel::ControlStyle {
                        text: footer_text(),
                        accessibility_label: Some(title.into()),
                        ..Default::default()
                    })
                    .icon(crate::appearance::icon(crate::icons::MIC, "").bytes)
                    .width(mic_size)
                    .height(height),
                    8,
                ));
                controls.push(spacer().width(mic_gap));
            }
            if let Some(stop) = stop {
                controls.push(stop);
                controls.push(spacer().width(stop_gap));
            }
            controls.push(button);
            controls.push(spacer().width(if offline { 12 } else { 11 + trailing }));
        }
        let footer = row(controls).gap(0);
        if let Some(top) = top {
            column([top, footer.height(height)])
                .gap(Self::FOOTER_GAP)
                .height(self.prompt_footer_height(compact, pane_width))
        } else if chip {
            footer.center_items().height(height)
        } else {
            footer.height(height)
        }
    }

    pub fn prompt(&mut self, command: Command, cx: &mut Context<Action>) {
        let prompts = &mut self.prompts;
        let thread = self.threads.get_mut(&self.current).expect("current thread");
        match command {
            Command::Open => {
                self.picker = None;
                prompts.open = true;
                cx.focus(if prompts.entries.is_empty() {
                    "close-prompts"
                } else {
                    "saved-prompts"
                });
                return;
            }
            Command::Close => {
                prompts.close();
                cx.focus("stash");
                return;
            }
            Command::ToggleDelete => {
                prompts.deleting = !prompts.deleting;
                cx.focus("saved-prompts");
                return;
            }
            Command::Stash | Command::Save => {
                let Some(entry) = StashEntry::capture(
                    thread.draft.clone(),
                    Some(self.current.clone()),
                    &thread.chips,
                    EpochMs::now(),
                ) else {
                    return;
                };
                prompts.entries.insert(0, (prompts.next, Arc::new(entry)));
                prompts.next += 1;
                if matches!(command, Command::Stash) {
                    thread.draft.clear();
                    thread.chips.clear();
                }
                prompts.close();
                cx.focus("draft");
            }
            Command::Choose(key) => {
                let Some(index) = prompts.entries.iter().position(|(k, _)| *k == key) else {
                    return;
                };
                if !prompts.deleting {
                    (thread.draft, thread.chips) = prompts.entries[index]
                        .1
                        .insert_into(&thread.draft, &thread.chips);
                    prompts.close();
                    cx.focus("draft");
                    return;
                }
                prompts.entries.remove(index);
                prompts.deleting = false;
                cx.focus(if prompts.entries.is_empty() {
                    "close-prompts"
                } else {
                    "saved-prompts"
                });
            }
        }
        if let Some(writer) = &mut self.workspace_copy {
            writer.save(prompts, cx);
        }
    }
}
