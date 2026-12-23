use super::*;
use crate::dock::settings::providers;
use crate::dock::settings::roles::{self as role, change, Change, Pick, Text};
use bruhs_models::num::ToIntSaturating;

const FIELD_PADDING: u16 = 8;
const FIELD_ROW: u16 = SELECT_HEIGHT + 2 * FIELD_PADDING;
const LABEL_GAP: u16 = 8;
const TEXT_AREA: u16 = 96;
const AREA_ROW: u16 = 2 * FIELD_PADDING + LINE + LABEL_GAP + TEXT_AREA;
const OVERRIDE_INDENT: u16 = 16;
const EDITOR_BOTTOM: u16 = 16;
const BUTTON_GAP: u16 = 8;
const BUTTON_PADDING: u16 = 6;
const VISIBLE_OPTIONS: u16 = 8;
const PROVIDERS_GAP: u16 = 16;
const INSTRUCTIONS_DOCUMENT: u64 = 3;
const PROJECT_DOCUMENT: u64 = 4;
const NEW_ROLE: &str = "New role";
const DELETE_ROLE: &str = "Delete role";

fn dropdown(pick: Pick, caption: &str, s: &Style) -> View<Action> {
    let prose = appearance::prose();
    let name = pick.name();
    let control =
        button(pick.key(), caption, change(Change::Choose(pick))).control_style(ControlStyle {
            text: TextStyle {
                font: prose.code,
                size: SELECT_TEXT,
                foreground: s.text.foreground,
                ..prose.body
            },
            leading: true,
            text_padding: Some((SELECT_INSET, 0)),
            accessory: Some((tinted(icons::CHEVRON_DOWN, s.icon), ICON)),
            accessibility_label: Some(format!("{name}, {caption}")),
            ..Default::default()
        });
    column([row([spacer().width(SELECT_INSET), control])
        .gap(0)
        .background(s.field)
        .corner_radius(7)])
    .gap(0)
    .padding(1)
    .background(s.field_ring)
    .corner_radius(8)
    .height(SELECT_HEIGHT)
}

fn outline(key: Key, title: &str, (action, enabled): (Action, bool), s: &Style) -> View<Action> {
    let controls = appearance::controls();
    let button = if enabled {
        controls.small_button(key, title, None, action, ButtonStyle::Outline, s.fill)
    } else {
        controls.small_button_disabled(key, title, action, ButtonStyle::Outline, s.fill)
    };
    button
        .width(Controls::small_width(title, false) + BUTTON_PADDING)
        .height(SELECT_HEIGHT)
}

fn field_label(key: Key, title: &str, s: &Style) -> View<Action> {
    text(key, title, s.title, 1)
}

fn field_row(label: (Key, &str), control: View<Action>, s: &Style) -> (View<Action>, u16) {
    (
        row([
            vcenter(field_label(label.0, label.1, s), LINE, FIELD_ROW)
                .width(text_width_of(label.1)),
            spacer(),
            vcenter(control.width(CONTROL_WIDTH), SELECT_HEIGHT, FIELD_ROW).width(CONTROL_WIDTH),
        ])
        .gap(0)
        .height(FIELD_ROW),
        FIELD_ROW,
    )
}

fn area_row(
    label: (Key, &str),
    (key, name): (Key, &str),
    (document, value, placeholder): (u64, &str, &str),
    edit: fn(String) -> Action,
    s: &Style,
) -> (View<Action>, u16) {
    let area = editor(key, placeholder, document, value, edit)
        .control_style(ControlStyle {
            fill: Some(s.field),
            border: Some(s.field_ring),
            radius: 8,
            text: s.text,
            text_padding: Some((12, 8)),
            accessibility_label: Some(name.to_owned()),
            ..Default::default()
        })
        .height(TEXT_AREA);
    (
        column([
            spacer().height(FIELD_PADDING),
            field_label(label.0, label.1, s),
            spacer().height(LABEL_GAP),
            area,
            spacer().height(FIELD_PADDING),
        ])
        .gap(0)
        .height(AREA_ROW),
        AREA_ROW,
    )
}

fn divided(rows: Vec<(View<Action>, u16)>, s: &Style) -> (View<Action>, u16) {
    let mut parts = Vec::new();
    let mut height = 0;
    for (index, (view, h)) in rows.into_iter().enumerate() {
        if index > 0 {
            parts.push(spacer().height(1).background(s.divider));
            height += 1;
        }
        parts.push(view.height(h));
        height += h;
    }
    (column(parts).gap(0).height(height), height)
}

impl Sidebar {
    pub(in crate::dock::settings) fn providers_page(
        &self,
        width: f64,
    ) -> (View<Action>, Option<(&'static str, &'static str)>) {
        if let Some(editor) = &self.dock.settings.custom_provider {
            return (
                editor.view(width),
                Some(("custom-provider-scroll", "Provider settings")),
            );
        }
        let runtimes = self.dock.runtimes.view(
            width,
            self.terminal.available(),
            self.may_edit_custom_providers(),
        );
        let Some((card, height)) = self.roles_card() else {
            return (runtimes, None);
        };
        let natural = runtimes.natural_height().ceil().to_u16_saturating();
        let page = column([
            runtimes.height(natural),
            spacer().height(PROVIDERS_GAP),
            card.height(height),
        ])
        .gap(0);
        (page, Some(("settings-providers-scroll", providers::TITLE)))
    }

    fn role_options(&self, pick: Pick, trailing: u16) -> (View<Action>, u16) {
        let (options, chosen) = self.role_choices(pick);
        let selected = options
            .iter()
            .position(|(choice, _)| *choice == chosen)
            .and_then(|index| u64::try_from(index).ok())
            .unwrap_or_default();
        let count = u16::try_from(options.len()).unwrap_or(u16::MAX);
        let rows = Rows::new(
            (0u64..)
                .zip(options)
                .map(|(id, (_, label))| Item::new(id, label)),
        )
        .expect("distinct role choices");
        let height = OPTION_HEIGHT * count.min(VISIBLE_OPTIONS) + 2;
        let list = list_box(role::OPTIONS, pick.name(), rows, |id| {
            change(Change::Pick(id))
        })
        .wrap_navigation()
        .width(CONTROL_WIDTH)
        .height(height)
        .initial_selection(selected)
        .active_row(selected);
        (
            row([spacer(), list, spacer().width(trailing)])
                .gap(0)
                .height(height + FIELD_PADDING),
            height + FIELD_PADDING,
        )
    }

    fn push_role_field(&self, rows: &mut Vec<(View<Action>, u16)>, pick: Pick, label: (Key, &str)) {
        let s = style();
        rows.push(field_row(
            label,
            dropdown(pick, &self.role_caption(pick), &s),
            &s,
        ));
        if self.dock.roles.choosing == Some(pick) {
            rows.push(self.role_options(pick, 0));
        }
    }

    fn roles_card(&self) -> Option<(View<Action>, u16)> {
        let book = self.role_book()?;
        let s = style();
        let editor = &self.dock.roles;
        let new_width = Controls::small_width(NEW_ROLE, false) + BUTTON_PADDING;
        let new = outline(
            role::NEW,
            NEW_ROLE,
            (change(Change::New), !self.roles_full()),
            &s,
        );
        let (controls, width) = if book.roles.is_empty() {
            (new, new_width)
        } else {
            (
                row([
                    dropdown(Pick::Role, &self.role_caption(Pick::Role), &s).width(CONTROL_WIDTH),
                    spacer().width(BUTTON_GAP),
                    new.width(new_width),
                ])
                .gap(0)
                .height(SELECT_HEIGHT),
                CONTROL_WIDTH + BUTTON_GAP + new_width,
            )
        };
        let mut rows = vec![Setting::new(
            ("settings-row-roles", "settings-row-roles-detail"),
            "Roles",
            "",
        )
        .view(Some(controls), (width, SELECT_HEIGHT), &s)];
        if editor.choosing == Some(Pick::Role) {
            rows.push(self.role_options(Pick::Role, BUTTON_GAP + new_width + ROW_INSET));
        }
        let Some(role) = editor.role(book) else {
            return Some(card(rows, &s));
        };
        let mut fields = vec![
            field_row(
                ("settings-role-name-label", "Name"),
                field(
                    role::NAME,
                    ("Role name", "Role name"),
                    editor.draft(Text::Name).unwrap_or(&role.name),
                    |value| change(Change::Edit(Text::Name, value)),
                    &s,
                ),
                &s,
            ),
            field_row(
                ("settings-role-use-for-label", "Purpose shown to agents"),
                field(
                    role::USE_FOR,
                    (
                        "drafting docs and release notes",
                        "What to use this role for",
                    ),
                    editor.draft(Text::UseFor).unwrap_or(&role.use_for),
                    |value| change(Change::Edit(Text::UseFor, value)),
                    &s,
                ),
                &s,
            ),
        ];
        self.push_role_field(
            &mut fields,
            Pick::Model,
            ("settings-role-model-label", "Model"),
        );
        self.push_role_field(
            &mut fields,
            Pick::Effort,
            ("settings-role-effort-label", "Effort (Claude)"),
        );
        self.push_role_field(
            &mut fields,
            Pick::Access,
            (
                "settings-role-access-label",
                "Access (can only narrow yours)",
            ),
        );
        fields.push(area_row(
            (
                "settings-role-instructions-label",
                "Instructions for every turn",
            ),
            (role::INSTRUCTIONS, "Role instructions"),
            (
                INSTRUCTIONS_DOCUMENT,
                editor
                    .draft(Text::Instructions)
                    .unwrap_or(&role.instructions),
                "You write user-facing docs. Keep sentences short.",
            ),
            |value| change(Change::Edit(Text::Instructions, value)),
            &s,
        ));
        self.push_role_field(
            &mut fields,
            Pick::Project,
            ("settings-role-project-label", "Project override"),
        );
        if !editor.project.is_empty() {
            let saved = editor
                .change(book)
                .and_then(|change| change.instructions.as_deref())
                .unwrap_or_default();
            let mut overrides = Vec::new();
            self.push_role_field(
                &mut overrides,
                Pick::ProjectModel,
                ("settings-role-project-model-label", "Model in this project"),
            );
            self.push_role_field(
                &mut overrides,
                Pick::ProjectEffort,
                (
                    "settings-role-project-effort-label",
                    "Effort in this project",
                ),
            );
            self.push_role_field(
                &mut overrides,
                Pick::ProjectAccess,
                (
                    "settings-role-project-access-label",
                    "Access in this project",
                ),
            );
            overrides.push(area_row(
                (
                    "settings-role-project-instructions-label",
                    "Instructions in this project (empty keeps the role's)",
                ),
                (
                    role::PROJECT_INSTRUCTIONS,
                    "Role instructions in this project",
                ),
                (
                    PROJECT_DOCUMENT,
                    editor.draft(Text::ProjectInstructions).unwrap_or(saved),
                    "",
                ),
                |value| change(Change::Edit(Text::ProjectInstructions, value)),
                &s,
            ));
            let (inner, height) = divided(overrides, &s);
            fields.push((
                row([spacer().width(OVERRIDE_INDENT), inner])
                    .gap(0)
                    .height(height),
                height,
            ));
        }
        let delete = outline(
            role::DELETE,
            DELETE_ROLE,
            (change(Change::Delete), true),
            &s,
        );
        let delete_width = Controls::small_width(DELETE_ROLE, false) + BUTTON_PADDING;
        fields.push((
            row([
                spacer(),
                vcenter(delete.width(delete_width), SELECT_HEIGHT, FIELD_ROW),
            ])
            .gap(0)
            .height(FIELD_ROW),
            FIELD_ROW,
        ));
        let (body, height) = divided(fields, &s);
        rows.push((
            column([
                row([spacer().width(ROW_INSET), body, spacer().width(ROW_INSET)])
                    .gap(0)
                    .height(height),
                spacer().height(EDITOR_BOTTOM),
            ])
            .gap(0),
            height + EDITOR_BOTTOM,
        ));
        Some(card(rows, &s))
    }
}
