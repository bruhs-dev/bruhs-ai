use super::*;

fn kind_control(kind: Kind) -> (Key, &'static str) {
    match kind {
        Kind::Task => ("capture-task", icons::LIST_CHECKS),
        Kind::Note => ("capture-note", icons::BOOK_OPEN),
        Kind::Event => ("capture-event", icons::CALENDAR),
        Kind::Contact => ("capture-contact", icons::USERS),
        Kind::MessageDraft => ("capture-message", icons::INBOX),
    }
}

fn guidance(kind: Kind) -> &'static str {
    match kind {
        Kind::Task => "Creates a task in your backlog.",
        Kind::Note => "Creates a Markdown document in Knowledge.",
        Kind::Event => "Adds a one-hour event at the next half hour.",
        Kind::Contact => "Saves to People for later server sync.",
        Kind::MessageDraft => "Saves an unsent draft on this Mac.",
    }
}

impl Form {
    pub(in crate::dock) fn dialog(&self, bounds: Rect) -> Dialog<Action> {
        let width = (bounds.width - 24.).clamp(0., 548.);
        let compact = width < 484.;
        let height = (bounds.height - 24.).clamp(0., if compact { 404. } else { 368. });
        let stack_icons = cfg!(target_os = "macos") && width >= 320.;
        let theme = appearance::theme();
        let saving = self.pending.is_some();
        let editing = self.original.is_some();
        let choice = |&kind: &Kind| {
            let (key, icon) = kind_control(kind);
            let selected = self.kind == kind;
            let control = button(key, kind.label(), edit(Edit::Kind(kind)))
                .enabled(!saving && (!editing || selected))
                .radio_group("capture-kind", selected)
                .control_style(ControlStyle {
                    text: appearance::small_action(),
                    centered: true,
                    svg: (width >= 320.).then(|| appearance::icon(icon, "").bytes),
                    svg_above_title: stack_icons,
                    svg_spacing: if stack_icons { 0 } else { 5 },
                    text_padding: (!stack_icons).then_some((7, 0)),
                    svg_size: Some(if stack_icons { 16 } else { 14 }),
                    ..Default::default()
                });
            let control = if stack_icons {
                control.fill_height()
            } else {
                control
            };
            if selected {
                control.background(theme.selection).corner_radius(7)
            } else {
                control
            }
        };
        let mut children = vec![heading(
            "capture-title",
            if editing {
                "Edit capture"
            } else {
                "Capture anything"
            },
        )
        .height(26)];
        for group in Kind::ALL.chunks(if compact { 3 } else { 5 }) {
            children.push(row(group.iter().map(choice)).gap(3).height(if stack_icons {
                52
            } else {
                34
            }));
        }
        let hint = |key, text: &'static str| {
            let lines = appearance::wrapped_lines(text, width - 40., 8.5).clamp(1, 3);
            label(key, text)
                .control_style(ControlStyle {
                    text: theme.secondary,
                    wrap_label: true,
                    ..Default::default()
                })
                .height(21 * lines)
        };
        children.push(hint("capture-prompt", self.kind.placeholder()));
        children.push(if saving {
            label("capture-saving", "Saving capture…")
        } else {
            peel::editor(TEXT, "Capture text", self.id, &self.text, |text| {
                edit(Edit::Text(text))
            })
            .control_style(ControlStyle {
                tab_moves_focus: true,
                text_padding: Some((12, 10)),
                fill: Some(theme.surface),
                ..appearance::outline(&theme, theme.surface)
            })
        });
        if let Some(error) = self.error {
            children.push(hint("capture-error", error));
        } else if editing {
            let help = if self.kind == Kind::MessageDraft {
                "Updates this saved draft without sending it."
            } else {
                "Updates this saved note."
            };
            children.push(hint("capture-hint", help));
        } else {
            children.push(hint("capture-hint", guidance(self.kind)));
        }
        if cfg!(target_os = "macos") {
            let main = children.split_off(1);
            let body = column(main).gap(9);
            let minimum = body.natural_height() + 92.;
            use bruhs_models::num::ToIntSaturating;
            children.push(
                body.scroll_y("capture-fields", minimum.to_u16_saturating())
                    .scroll_label("Capture details"),
            );
        }
        children.push(
            row([
                spacer(),
                button("capture-cancel", "Cancel", edit(Edit::Cancel))
                    .control_style(appearance::outline(&theme, theme.surface))
                    .enabled(!saving)
                    .width(84),
                button(
                    "capture-save",
                    if saving {
                        "Saving…"
                    } else if editing {
                        "Save"
                    } else {
                        "Capture"
                    },
                    edit(Edit::Save),
                )
                .enabled(!saving && !self.text.trim().is_empty())
                .control_style(ControlStyle {
                    text: theme.body,
                    centered: true,
                    ..Default::default()
                })
                .accessibility(if editing { "Save capture" } else { "Capture" })
                .background(theme.selection)
                .corner_radius(8)
                .width(100),
            ])
            .gap(8)
            .height(34),
        );
        Dialog {
            bounds: Rect {
                x: (bounds.width - width) * 0.5,
                y: (bounds.height - height) * 0.5,
                width,
                height,
            },
            body: column(children)
                .padding(18)
                .gap(9)
                .background(theme.surface)
                .corner_radius(14),
            dismiss: edit(Edit::Cancel),
        }
    }
}
