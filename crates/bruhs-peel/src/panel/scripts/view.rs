use super::{action, Command, Field, Form, Popup, Sidebar};
use crate::{appearance, icons, Action};
use bruhs_ui::controls::ButtonStyle;
use peel::{button, column, input, label, list_box, row, ControlStyle, Dialog, Rect, Rgb, View};

impl Sidebar {
    pub(crate) fn script_row(&self) -> Option<View<Action>> {
        if !self.appearance.detail_rows.scripts {
            return None;
        }
        let scope = self.script_scope()?;
        let state = &self.panel.scripts;
        let primary = state.primary(scope);
        let (key, title, icon, command) = match primary {
            Some(script) => (
                "detail-run-script",
                format!("Run {}", script.name),
                icons::IconName::Play.path(),
                Command::Run(state.generation, script.id.clone()),
            ),
            None => (
                "detail-add-script",
                "Add project script".into(),
                icons::PLUS,
                Command::Add(state.generation),
            ),
        };
        let palette = appearance::prose().palette;
        let foreground = Rgb::from_hex(palette.text[0]);
        let hover = appearance::overlay(Rgb::from_hex(palette.surface[2]), foreground, 10);
        let run = button(key, title, action(command))
            .height(30)
            .control_style(ControlStyle {
                text: peel::TextStyle {
                    foreground: Some(foreground),
                    ..appearance::small_label()
                },
                leading: true,
                svg: Some(appearance::icon(icon, "").bytes),
                svg_size: Some(14),
                svg_spacing: 6,
                text_padding: Some((8, 0)),
                radius: 8,
                ..Default::default()
            })
            .enabled(state.pending.is_none())
            .corner_radius(8)
            .hover_background(hover);
        if primary.is_none() {
            return Some(run);
        }
        let picker = button(
            "detail-script-picker",
            "Project script options",
            action(Command::Menu(state.generation)),
        )
        .icon(appearance::icon(icons::CHEVRON_DOWN, "").bytes)
        .enabled(state.pending.is_none())
        .expanded(matches!(state.popup, Some(Popup::Menu(..))))
        .width(32)
        .height(30)
        .corner_radius(8)
        .hover_background(hover);
        Some(row([run, picker]).gap(0).height(30))
    }

    pub(crate) fn script_dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        let popup = self.panel.scripts.popup.as_ref()?;
        let menu = matches!(popup, Popup::Menu(..));
        let (body, max_height) = match popup {
            Popup::Menu(rows, _) => {
                let list = list_box(
                    "detail-script-options",
                    "Project script options",
                    rows.clone(),
                    |id| action(Command::Pick(id)),
                )
                .wrap_navigation();
                (
                    column([list]).padding(6),
                    12. + 32.
                        * f64::from(
                            u16::try_from(rows.items().len().min(8)).expect("bounded choices"),
                        ),
                )
            }
            Popup::Manage(rows) => {
                let head = label("script-heading", "Project scripts").height(24);
                let list = if rows.items().is_empty() {
                    label("script-empty", "No scripts saved for this project.")
                } else {
                    list_box("script-list", "Project scripts", rows.clone(), |id| {
                        action(Command::Edit(id))
                    })
                    .wrap_navigation()
                };
                let actions = row([
                    button("script-close", "Close", action(Command::Close)),
                    button("script-new", "Add project script", action(Command::New)),
                ])
                .gap(8)
                .height(32);
                (column([head, list, actions]).gap(10).padding(16), 320.)
            }
            Popup::Edit(form) => (editor(form), if form.error.is_some() { 598. } else { 552. }),
        };
        let width = (bounds.width - 16.).clamp(0., if menu { 266. } else { 460. });
        let height = (bounds.height - 16.).clamp(0., max_height);
        let (x, y) = if menu {
            (
                (bounds.width - width - 23.).max(0.),
                (bounds.height - height - 8.).clamp(8., 196.),
            )
        } else {
            ((bounds.width - width) / 2., (bounds.height - height) / 2.)
        };
        Some(Dialog {
            bounds: Rect {
                x,
                y,
                width,
                height,
            },
            body: appearance::controls().modal_panel(body, None),
            dismiss: action(if matches!(popup, Popup::Edit(_)) {
                Command::Back
            } else {
                Command::Close
            }),
        })
    }
}

pub(super) fn editor(form: &Form) -> View<Action> {
    let item = &form.value;
    let life = item.lifecycle;
    let controls = appearance::controls();
    let surface = controls.modal_surface();
    let field = Rgb::from_hex(controls.prose.palette.surface[2]);
    let mut fields = vec![
        label(
            "script-heading",
            if form.existing {
                "Edit project script"
            } else {
                "Add project script"
            },
        )
        .height(24),
        label("script-name-label", "Name").height(18),
        input("script-name", "Name", &item.name, |v| {
            action(Command::Text(Field::Name, v))
        })
        .height(30),
        label("script-command-label", "Shell command").height(18),
        input("script-command", "Shell command", &item.command, |v| {
            action(Command::Text(Field::Command, v))
        })
        .height(30),
        label("script-shortcut-label", "Shortcut (optional)").height(18),
        input(
            "script-shortcut",
            "Shortcut",
            item.shortcut.as_deref().unwrap_or_default(),
            |v| action(Command::Text(Field::Shortcut, v)),
        )
        .height(30),
        label("script-preview-label", "Preview URL (optional)").height(18),
        input(
            "script-preview",
            "Preview URL",
            item.preview_url.as_deref().unwrap_or_default(),
            |v| action(Command::Text(Field::Preview, v)),
        )
        .height(30),
    ];
    for (key, description, title, checked, enabled, cmd) in [
        (
            "script-auto-preview",
            "script-auto-preview-label",
            "Open preview when run",
            item.auto_open_preview,
            item.preview_url
                .as_deref()
                .is_some_and(|v| !v.trim().is_empty()),
            Command::AutoPreview,
        ),
        (
            "script-create",
            "script-create-label",
            "Run on worktree creation",
            life.run_on_worktree_create,
            true,
            Command::Create,
        ),
        (
            "script-setup",
            "script-setup-label",
            "Wait before starting the agent",
            life.wait_for_setup,
            life.run_on_worktree_create,
            Command::Setup,
        ),
        (
            "script-settle",
            "script-settle-label",
            "Run when thread settles",
            life.run_on_settle,
            true,
            Command::Settle,
        ),
        (
            "script-stop",
            "script-stop-label",
            "Stop when thread settles",
            life.stop_on_settle,
            true,
            Command::Stop,
        ),
    ] {
        fields.push(
            row([
                label(description, title).control_style(ControlStyle {
                    text: peel::TextStyle {
                        foreground: Some(Rgb::from_hex(
                            controls.prose.palette.text[if enabled { 0 } else { 3 }],
                        )),
                        ..appearance::small_label()
                    },
                    wrap_label: true,
                    ..Default::default()
                }),
                controls.switch(key, title, (checked, enabled), action(cmd), surface, field),
            ])
            .gap(8)
            .center_items()
            .height(36),
        );
    }
    if let Some(error) = form.error {
        fields.push(label("script-error", error).height(40));
    }
    let mut buttons = Vec::new();
    if form.existing {
        buttons.push(if form.deleting {
            appearance::destructive("script-delete", "Confirm delete", action(Command::Delete))
        } else {
            controls.button(
                "script-delete",
                "Delete",
                action(Command::Delete),
                ButtonStyle::Ghost,
                surface,
            )
        });
    }
    buttons.push(controls.button(
        "script-cancel",
        "Cancel",
        action(Command::Back),
        ButtonStyle::Outline,
        surface,
    ));
    buttons.push(controls.button(
        "script-save",
        "Save",
        action(Command::Save),
        ButtonStyle::Primary,
        surface,
    ));
    column([
        column(fields).gap(6).scroll_y_fit("script-scroll"),
        row(buttons).gap(8).height(32),
    ])
    .gap(10)
    .padding(16)
}
