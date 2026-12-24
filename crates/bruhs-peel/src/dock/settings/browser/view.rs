use super::*;
#[cfg(target_os = "macos")]
use crate::dock::settings::parts::button_row;
use crate::dock::settings::parts::{
    card, choices, content, described, dropdown, field, inset, marked_dropdown, note, page,
    page_style, section, small, switch_with, tinted, unnamed, Setting, Style, CONTROL_WIDTH,
    FIELD_HEIGHT, SELECT_HEIGHT,
};
use bruhs_ui::controls::{overlay, ButtonStyle, SWITCH_WIDTH};

const GAP: u16 = 8;
const ADD_WIDTH: u16 = 115;
const URL_WIDTH: u16 = CONTROL_WIDTH;
type Row = (View<Action>, u16);

fn switch(
    (key, title, detail): (Key, Key, Key),
    (name, description): (&str, &str),
    on: bool,
    change: Change,
    s: &Style,
) -> Row {
    let control = switch_with(key, name, (on, true), act(change), s);
    Setting::new((title, detail), name, description).view(
        Some(control),
        (SWITCH_WIDTH, SWITCH_WIDTH),
        s,
    )
}

fn add_profile_button(enabled: bool, s: &Style) -> View<Action> {
    let prose = appearance::prose();
    let ink = Rgb::from_hex(prose.palette.text[0]);
    let ring = overlay(s.fill, ink, 15);
    let (ink, ring) = if enabled {
        (ink, ring)
    } else {
        (overlay(s.fill, ink, 90), overlay(s.fill, ring, 60))
    };
    button("browser-add-profile", "Add profile", act(Change::Add))
        .control_style(ControlStyle {
            text: TextStyle {
                font: prose.strong,
                foreground: Some(ink),
                ..prose.body
            },
            radius: 8,
            border: Some(ring),
            ..Default::default()
        })
        .enabled(enabled)
}

fn pick(field: Field) -> fn(u64) -> Action {
    match field {
        Field::Links => |id| act(Change::Pick(Field::Links, id)),
        Field::Engine => |id| act(Change::Pick(Field::Engine, id)),
        Field::Appearance => |id| act(Change::Pick(Field::Appearance, id)),
        Field::Zoom => |id| act(Change::Pick(Field::Zoom, id)),
        Field::Viewport => |id| act(Change::Pick(Field::Viewport, id)),
        Field::Profile => |id| act(Change::Pick(Field::Profile, id)),
        Field::FrameRate => |id| act(Change::Pick(Field::FrameRate, id)),
    }
}

impl Page {
    pub(in crate::dock::settings) fn choosing(&self) -> bool {
        #[cfg(target_os = "macos")]
        if self.confirming.is_some() {
            return true;
        }
        self.field.is_some()
    }

    fn choice(&self, rows: &mut Vec<Row>, field: Field, prefs: &Prefs, s: &Style) {
        let (key, title, detail) = field.keys();
        let (name, description) = field.text();
        let (names, selected) = field.choices(prefs);
        let value = selected
            .and_then(|at| names.get(at))
            .cloned()
            .unwrap_or_else(|| match field {
                Field::Zoom => format!("{}%", prefs.zoom_percent),
                _ => "Choose…".into(),
            });
        let choose = act(Change::Choose(field));
        let control = match field {
            Field::Engine => {
                let mark = field
                    .mark(prefs)
                    .unwrap_or_else(|| tinted(icons::GLOBE, s.icon));
                marked_dropdown(key, (name, &value), mark, choose, s)
            }
            _ => dropdown(key, name, &value, choose, s),
        };
        rows.push(Setting::new((title, detail), name, description).view(
            Some(control),
            (CONTROL_WIDTH, SELECT_HEIGHT),
            s,
        ));
        if self.field == Some(field) {
            rows.push(choices((LIST, name), names, selected, pick(field), s));
        }
    }

    fn engine_url(&self, prefs: &Prefs, s: &Style) -> Row {
        let (save, save_width) = small(
            "browser-save-template",
            "Save",
            (act(Change::SaveTemplate), true),
            ButtonStyle::Outline,
            s,
        );
        let width = URL_WIDTH.min(content(s));
        let control = row([
            field(
                CUSTOM,
                ("https://example.org/search?q=%s", "Custom search URL"),
                self.custom.as_deref().unwrap_or(&prefs.custom_url),
                |value| act(Change::Template(value)),
                s,
            )
            .on_submit(act(Change::SaveTemplate))
            .width(width - GAP - save_width),
            save,
        ])
        .center_items()
        .gap(GAP);
        Setting::new(
            ("browser-template-label", "browser-template-detail"),
            "Custom search URL",
            "Bruhs replaces %s with your encoded search terms.",
        )
        .view(Some(control), (width, FIELD_HEIGHT), s)
    }

    fn dimensions(&self, prefs: &Prefs, s: &Style) -> Row {
        let size = |key, name: &str, value: String, change: fn(String) -> Action| {
            field(key, (name, name), &value, change, s).on_submit(act(Change::ApplySize))
        };
        let (apply, apply_width) = small(
            "browser-resize",
            "Apply",
            (act(Change::ApplySize), true),
            ButtonStyle::Outline,
            s,
        );
        let width = CONTROL_WIDTH.min(content(s));
        let each = (width - apply_width - 2 * GAP) / 2;
        let control = row([
            size(
                "browser-width",
                "Width",
                self.width
                    .clone()
                    .unwrap_or_else(|| prefs.viewport.width.to_string()),
                |value| act(Change::Size(true, value)),
            )
            .width(each),
            size(
                "browser-height",
                "Height",
                self.height
                    .clone()
                    .unwrap_or_else(|| prefs.viewport.height.to_string()),
                |value| act(Change::Size(false, value)),
            )
            .width(each),
            apply,
        ])
        .center_items()
        .gap(GAP);
        Setting::new(
            ("browser-size-label", "browser-size-detail"),
            "Width and height",
            "",
        )
        .view(Some(control), (width, FIELD_HEIGHT), s)
    }

    fn profiles(&self, prefs: &Prefs, s: &Style) -> (View<Action>, f64) {
        let mut rows = Vec::new();
        if !prefs.profiles.is_empty() {
            self.choice(&mut rows, Field::Profile, prefs, s);
        }
        #[cfg(target_os = "macos")]
        if let Some(id) = prefs.default_profile.filter(|_| self.can_delete) {
            rows.push(button_row(vec![small(
                "browser-delete",
                "Delete selected profile…",
                (act(Change::Delete(id)), true),
                ButtonStyle::Outline,
                s,
            )]));
        }
        let add = add_profile_button(!self.name.trim().is_empty(), s);
        rows.push(inset(
            row([
                field(
                    PROFILE,
                    ("Profile name", "Profile name"),
                    &self.name,
                    |value| act(Change::Name(value)),
                    s,
                )
                .on_submit(act(Change::Add)),
                add.width(ADD_WIDTH).height(SELECT_HEIGHT),
            ])
            .gap(GAP)
            .height(FIELD_HEIGHT),
            FIELD_HEIGHT,
        ));
        described(
            ("browser-profiles", "browser-profiles-detail"),
            ("Profiles", "Profiles keep sign-ins and site data separate."),
            card(rows, s),
            s,
        )
    }

    fn recording(&self, prefs: &Prefs, s: &Style) -> (View<Action>, f64) {
        let mut rows = Vec::new();
        self.choice(&mut rows, Field::FrameRate, prefs, s);
        rows.push(switch(
            (
                "browser-show-keys",
                "browser-keys-label",
                "browser-keys-detail",
            ),
            ("Show key presses", "Excludes password fields."),
            prefs.recording_show_key_presses,
            Change::ToggleKeys,
            s,
        ));
        rows.push(switch(
            (
                "browser-show-clicks",
                "browser-clicks-label",
                "browser-clicks-detail",
            ),
            ("Highlight clicks and holds", ""),
            prefs.recording_show_mouse_presses,
            Change::ToggleClicks,
            s,
        ));
        section("browser-recording", "Recording", card(rows, s), s)
    }

    #[cfg(target_os = "macos")]
    fn confirmation(name: &str, id: bruhs_models::Uuid, s: &Style) -> View<Action> {
        page(vec![unnamed(card(
            vec![
                note(
                    "browser-profile-heading",
                    &format!("Delete “{name}”?"),
                    &Style {
                        muted: s.title,
                        ..*s
                    },
                ),
                note(
                    "browser-warning",
                    "This permanently removes cookies, sign-ins and site storage for this profile.",
                    s,
                ),
                button_row(vec![
                    small(
                        "browser-keep",
                        "Cancel",
                        (act(Change::Close), true),
                        ButtonStyle::Outline,
                        s,
                    ),
                    small(
                        "browser-confirm",
                        "Delete profile",
                        (act(Change::Confirm(id)), true),
                        ButtonStyle::Outline,
                        s,
                    ),
                ]),
            ],
            s,
        ))])
    }

    pub(in crate::dock::settings) fn view(&self, sidebar: &Sidebar, width: f64) -> View<Action> {
        let s = &page_style(width);
        let message = |key, value: &str| page(vec![unnamed(card(vec![note(key, value, s)], s))]);
        let prefs = match sidebar.panel.browser_settings() {
            Ok(prefs) => prefs,
            Err("Pending") => return message("browser-read-error", "Loading browser settings…"),
            Err(problem) => return message("browser-read-error", problem),
        };
        #[cfg(target_os = "macos")]
        if self.removing {
            return message("browser-removing", "Deleting profile…");
        }
        #[cfg(target_os = "macos")]
        if let Some(profile) = self
            .confirming
            .and_then(|id| prefs.profiles.iter().find(|profile| profile.id == id))
        {
            return Self::confirmation(&profile.name, profile.id, s);
        }
        let mut parts = Vec::new();
        if let Some(problem) = self.problem {
            parts.push(unnamed(card(vec![note("browser-problem", problem, s)], s)));
        }
        let mut general = Vec::new();
        self.choice(&mut general, Field::Engine, prefs, s);
        if prefs.engine == "custom" {
            general.push(self.engine_url(prefs, s));
        }
        self.choice(&mut general, Field::Links, prefs, s);
        if let Some(access) = &self.access {
            general.extend(access.rows(sidebar, s));
        }
        parts.push(unnamed(card(general, s)));
        parts.push(self.profiles(prefs, s));
        let mut preview = Vec::new();
        self.choice(&mut preview, Field::Viewport, prefs, s);
        if prefs.viewport.mode == "responsive" {
            preview.push(self.dimensions(prefs, s));
        }
        self.choice(&mut preview, Field::Appearance, prefs, s);
        self.choice(&mut preview, Field::Zoom, prefs, s);
        preview.push(switch(
            (
                "browser-auto-preview",
                "browser-auto-label",
                "browser-auto-detail",
            ),
            (
                "Show floating preview",
                "Opens with agent browsers and devices unless the agent requests a hidden preview.",
            ),
            prefs.auto_show_floating_preview,
            Change::TogglePreview,
            s,
        ));
        parts.push(section("browser-preview", "Preview", card(preview, s), s));
        parts.push(self.recording(prefs, s));
        page(parts)
    }
}
