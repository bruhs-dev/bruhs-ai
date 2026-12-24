use super::*;

const CHANGED: &str = "This binding changed on disk. Copy your edits before closing this draft.";
const CHANGED_ELSEWHERE: &str =
    "This binding or your access to it changed. Copy your edits before closing this draft.";

impl Sidebar {
    pub(in crate::dock) fn keyboard_page(
        &self,
        height: f64,
        width: f64,
        inset: u16,
        top: u16,
    ) -> View<Action> {
        let page = self.dock.keyboard.as_ref().expect("open keyboard settings");
        let links = &self.dock.shortcut_links;
        let (shown, editable) = (links.shown(&self.keybindings), links.editable());
        let remote = links.remote();
        if let Some(draft) = &page.draft {
            return draft::view(
                draft,
                &page.rules,
                &shown.map,
                top,
                inset,
                page.stale.then_some(if links.computers().is_empty() {
                    CHANGED
                } else {
                    CHANGED_ELSEWHERE
                }),
                width,
            );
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
        let nothing = if links.unavailable() {
            "Shortcuts appear once this computer is connected"
        } else {
            "No matching commands"
        };
        let header = WIDE_CARDS && !page.choosing;
        let list = if empty && !header {
            label("keyboard-empty", nothing)
        } else {
            if !empty {
                field = field.navigates(LIST);
            }
            let menu = page.rules.clone();
            let list = list_box(LIST, TITLE, rows.clone(), |key| change(Edit::Select(key)))
                .wrap_navigation()
                .on_context_menu(move |id, command| change(Edit::Menu(id, command, menu.clone())));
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
            tools.push(
                controls
                    .small_button(
                        "keyboard-new",
                        "Add shortcut",
                        Some(appearance::icon(icons::PLUS, "").bytes),
                        change(Edit::New),
                        outline,
                        surface,
                    )
                    .enabled(editable),
            );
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
                    .width(FILE_SIDE)
                    .height(FILE_SIDE)
                    .enabled(links.file().unwrap_or(self.dock.keymap.is_some())),
            );
            let sync = &self.dock.keymap_sync;
            if self.dock.keymap.is_some() && !sync.conflict && !remote {
                tools.push(
                    controls
                        .small_icon(
                            "keyboard-refresh",
                            "Reload keybindings.json",
                            appearance::icon(icons::REFRESH, "").bytes,
                            change(Edit::ReloadFile),
                            outline,
                            surface,
                        )
                        .enabled(!sync.busy && !sync.dirty),
                );
            }
            if links.computers().is_empty() {
                tools.extend(settings::restore_button(&shown.rules));
            }
        }
        let toolbar = row(tools)
            .center_items()
            .gap(TOOL_GAP)
            .height(TOOLBAR_HEIGHT);
        let mut parts = vec![toolbar];
        let mut above = TOOLBAR_HEIGHT;
        let mut plain = !page.choosing && !empty;
        if !page.choosing {
            if let Some((status, height)) = settings::linked_status(links, width) {
                above += TOOL_GAP + height;
                parts.push(status.height(height));
                plain = false;
            }
        }
        let sync = &self.dock.keymap_sync;
        if sync.conflict && !remote {
            plain = false;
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
        if let Some(error) = sync.error.as_ref().filter(|_| !remote) {
            plain = false;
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
            let gap = if plain { 0 } else { TOOL_GAP };
            return column([
                spacer().height(top),
                centered(column(parts).gap(gap), inset),
            ])
            .gap(0);
        }
        if empty {
            above += TOOL_GAP + LABEL_LINE;
            parts.push(label("keyboard-empty", nothing).height(LABEL_LINE));
        }
        let lead = top + above;
        let centering = LIST_SPARE_HEIGHT / 2.;
        let header = column([
            spacer().exact_height((f64::from(top) - centering).max(0.)),
            centered(column(parts).gap(TOOL_GAP), inset).height(above),
        ])
        .gap(0);
        let room = (height - LIST_SPARE_HEIGHT).max(f64::from(lead) + 1.);
        row([list
            .height(room.to_u16_saturating())
            .scroll_header(header, lead)])
        .center_items()
    }
}
