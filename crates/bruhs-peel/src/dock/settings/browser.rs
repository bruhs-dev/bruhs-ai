use super::*;
use bruhs_ui::browser::{BrowserAppearance, BrowserPreferences as Prefs, BrowserViewport};

pub(super) const LINK: Key = "settings-browser";
const LIST: Key = "browser-choices";
const PROFILE: Key = "browser-profile-name";
const CUSTOM: Key = "browser-template";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Field {
    Links,
    Engine,
    Appearance,
    Zoom,
    Viewport,
    Profile,
}

impl Field {
    fn label(self) -> (Key, &'static str) {
        match self {
            Self::Links => ("browser-links", "Open web links"),
            Self::Engine => ("browser-engine", "Search engine"),
            Self::Appearance => ("browser-appearance", "Appearance"),
            Self::Zoom => ("browser-zoom", "Page zoom"),
            Self::Viewport => ("browser-viewport", "Viewport"),
            Self::Profile => ("browser-profile", "Default profile"),
        }
    }

    fn choices(self, prefs: &Prefs) -> (Vec<String>, Option<usize>) {
        let options = |items: &[(&str, &str)], value: &str| {
            (
                items.iter().map(|(_, name)| (*name).to_owned()).collect(),
                items.iter().position(|(key, _)| *key == value),
            )
        };
        match self {
            Self::Links => (
                vec!["System browser".into(), "In app".into()],
                Some(usize::from(prefs.open_links_in_app)),
            ),
            Self::Engine => options(Prefs::ENGINES, &prefs.engine),
            Self::Appearance => options(
                &[("system", "System"), ("light", "Light"), ("dark", "Dark")],
                prefs.appearance.key(),
            ),
            Self::Zoom => options(Prefs::ZOOM, &prefs.zoom_percent.to_string()),
            Self::Viewport => {
                let mut items = vec!["Fill".into(), "Responsive".into()];
                items.extend(
                    BrowserViewport::PRESETS
                        .iter()
                        .map(|(_, name, w, h)| format!("{name}  ·  {w} × {h}")),
                );
                let at = match prefs.viewport.mode.as_str() {
                    "fill" => Some(0),
                    "responsive" => Some(1),
                    mode => BrowserViewport::PRESETS
                        .iter()
                        .position(|p| p.0 == mode)
                        .map(|i| i + 2),
                };
                (items, at)
            }
            Self::Profile => {
                let mut items = vec!["Built-in profile".into()];
                items.extend(prefs.profiles.iter().map(|p| p.name.clone()));
                let at = prefs.default_profile.map_or(Some(0), |id| {
                    prefs
                        .profiles
                        .iter()
                        .position(|p| p.id == id)
                        .map(|i| i + 1)
                });
                (items, at)
            }
        }
    }

    fn select(self, prefs: &mut Prefs, at: usize) -> Option<()> {
        match self {
            Self::Links => {
                prefs.open_links_in_app = match at {
                    0 => false,
                    1 => true,
                    _ => return None,
                }
            }
            Self::Engine => prefs.engine = Prefs::ENGINES.get(at)?.0.into(),
            Self::Appearance => {
                prefs.appearance = *[
                    BrowserAppearance::System,
                    BrowserAppearance::Light,
                    BrowserAppearance::Dark,
                ]
                .get(at)?
            }
            Self::Zoom => prefs.zoom_percent = Prefs::ZOOM.get(at)?.0.parse().ok()?,
            Self::Viewport => prefs.viewport.select(match at {
                0 => "fill",
                1 => "responsive",
                _ => BrowserViewport::PRESETS.get(at - 2)?.0,
            }),
            Self::Profile => {
                prefs.default_profile = if at == 0 {
                    None
                } else {
                    Some(prefs.profiles.get(at - 1)?.id)
                }
            }
        }
        Some(())
    }
}

#[derive(Clone)]
pub(crate) enum Change {
    #[cfg(target_os = "macos")]
    Loaded(crate::panel::preferences::Page),
    Choose(Field),
    Pick(Field, u64),
    Close,
    Name(String),
    Add,
    Template(String),
    SaveTemplate,
    TogglePreview,
    Size(bool, String),
    ApplySize,
}

#[derive(Default)]
pub(super) struct Page {
    field: Option<Field>,
    name: String,
    custom: Option<String>,
    width: Option<String>,
    height: Option<String>,
    problem: Option<&'static str>,
}

fn act(change: Change) -> Action {
    edit(Edit::Browser(change))
}

impl Sidebar {
    pub(super) fn open_browser_settings(&mut self, origin: Key, cx: &mut Context<Action>) {
        self.dock.settings = Settings {
            browser: Some(Page::default()),
            ..Default::default()
        };
        self.dock.overlay = Overlay::Settings(origin);
        #[cfg(target_os = "macos")]
        if let Some(path) = self.panel.pending_browser().map(ToOwned::to_owned) {
            cx.latest("browser-settings-load", move || {
                act(Change::Loaded(crate::panel::preferences::read(&path)))
            });
        }
        cx.focus(LINK);
    }

    pub(super) fn edit_browser(&mut self, change: Change, cx: &mut Context<Action>) {
        let Some(page) = &mut self.dock.settings.browser else {
            return;
        };
        #[cfg(target_os = "macos")]
        if let Change::Loaded(value) = change {
            self.panel.finish_browser_read(value);
            return;
        }
        let Ok(current) = self.panel.browser_settings() else {
            return;
        };
        let mut next = current.clone();
        page.problem = None;
        match change {
            #[cfg(target_os = "macos")]
            Change::Loaded(_) => return,
            Change::Choose(field) => {
                page.field = Some(field);
                if let Some(at) = field.choices(current).1 {
                    cx.select(LIST, at as u64);
                }
                cx.focus(LIST);
                return;
            }
            Change::Close => {
                if let Some(field) = page.field.take() {
                    cx.focus(field.label().0);
                }
                return;
            }
            Change::Pick(field, id) => {
                if page.field != Some(field)
                    || usize::try_from(id)
                        .ok()
                        .and_then(|at| field.select(&mut next, at))
                        .is_none()
                {
                    return;
                }
                if field == Field::Viewport {
                    page.width = None;
                    page.height = None;
                }
                page.field = None;
                cx.focus(field.label().0);
            }
            Change::Name(name) => {
                page.name = name;
                return;
            }
            Change::Template(text) => {
                page.custom = Some(text);
                return;
            }
            Change::SaveTemplate => {
                if current.engine != "custom" {
                    return;
                }
                next.custom_url = page
                    .custom
                    .as_deref()
                    .unwrap_or(&current.custom_url)
                    .trim()
                    .to_owned();
                if !next.custom_url_valid() {
                    page.problem = Some("Use a web address with %s in the path or query.");
                    return;
                }
            }
            Change::Size(width, value) => {
                if width {
                    page.width = Some(value);
                } else {
                    page.height = Some(value);
                }
                return;
            }
            Change::ApplySize => {
                if current.viewport.mode != "responsive" {
                    return;
                }
                let dimension = |value: &Option<String>, default| {
                    value.as_deref().map_or(Some(default), |v| {
                        v.trim()
                            .parse::<u16>()
                            .ok()
                            .filter(|n| (240..=7680).contains(n))
                    })
                };
                let (Some(w), Some(h)) = (
                    dimension(&page.width, current.viewport.width),
                    dimension(&page.height, current.viewport.height),
                ) else {
                    page.problem = Some("Enter dimensions between 240 and 7680.");
                    return;
                };
                next.viewport.width = w;
                next.viewport.height = h;
            }
            Change::Add => match next.add_profile(&page.name) {
                Ok(_) => {
                    cx.focus(PROFILE);
                }
                Err(e) => {
                    page.problem = Some(e);
                    return;
                }
            },
            Change::TogglePreview => {
                next.auto_show_floating_preview = !current.auto_show_floating_preview
            }
        }
        if next == *current {
            return;
        }
        let added = next.profiles.len() > current.profiles.len();
        if let Err(message) = self.panel.update_browser(next) {
            page.problem = Some(message);
            return;
        }
        if added {
            page.name.clear();
        }
        if let (Some(copy), Some(edits)) = (&mut self.workspace_copy, self.panel.browser_edits()) {
            copy.save_browser(edits.clone(), cx);
        }
        self.schedule_checkpoint(cx, false);
    }
}

impl Page {
    pub(super) fn choosing(&self) -> bool {
        self.field.is_some()
    }

    pub(super) fn view(&self, prefs: Result<&Prefs, &'static str>, width: f64) -> View<Action> {
        let Ok(prefs) = prefs else {
            let msg = match prefs.err() {
                Some("Pending") => "Loading browser settings…",
                Some(e) => e,
                None => "",
            };
            return label("browser-read-error", msg).height(48);
        };
        let theme = appearance::theme();
        let mut body = Vec::new();
        let compact = width < 485.;
        for field in [
            Field::Links,
            Field::Engine,
            Field::Appearance,
            Field::Zoom,
            Field::Viewport,
            Field::Profile,
        ] {
            let (key, name) = field.label();
            let (names, selected) = field.choices(prefs);
            let value =
                selected
                    .and_then(|i| names.get(i))
                    .cloned()
                    .unwrap_or_else(|| match field {
                        Field::Zoom => format!("{}%", prefs.zoom_percent),
                        _ => "Choose…".into(),
                    });
            let choice = button(key, format!("{value}  ⌄"), act(Change::Choose(field)))
                .height(34)
                .background(theme.surface)
                .corner_radius(8)
                .control_style(ControlStyle {
                    text: theme.body,
                    accessibility_label: Some(format!("{name}, {value}")),
                    ..Default::default()
                });
            let title = label(
                match field {
                    Field::Links => "browser-links-label",
                    Field::Engine => "browser-engine-label",
                    Field::Zoom => "browser-zoom-label",
                    Field::Appearance => "browser-appearance-label",
                    Field::Viewport => "browser-viewport-label",
                    Field::Profile => "browser-profile-label",
                },
                name,
            )
            .height(24);
            body.push(if compact {
                column([title, choice]).gap(4).height(62)
            } else {
                row([title, choice.width(300)]).center_items().height(38)
            });
            if self.field == Some(field) {
                let rows = Rows::new((0u64..).zip(names).map(|(i, name)| Item::new(i, name)))
                    .expect("unique browser choices");
                let height = 32 * u16::try_from(rows.items().len().min(6)).unwrap_or(6) + 2;
                let pick: fn(u64) -> Action = match field {
                    Field::Links => |id| act(Change::Pick(Field::Links, id)),
                    Field::Engine => |id| act(Change::Pick(Field::Engine, id)),
                    Field::Appearance => |id| act(Change::Pick(Field::Appearance, id)),
                    Field::Zoom => |id| act(Change::Pick(Field::Zoom, id)),
                    Field::Viewport => |id| act(Change::Pick(Field::Viewport, id)),
                    Field::Profile => |id| act(Change::Pick(Field::Profile, id)),
                };
                let mut list = list_box(LIST, name, rows, pick)
                    .wrap_navigation()
                    .height(height);
                if let Some(at) = selected {
                    list = list.initial_selection(at as u64);
                }
                body.push(list);
            }
            if field == Field::Engine && prefs.engine == "custom" {
                body.push(
                    input(
                        CUSTOM,
                        "https://example.org/search?q=%s",
                        self.custom.as_deref().unwrap_or(&prefs.custom_url),
                        |v| act(Change::Template(v)),
                    )
                    .on_submit(act(Change::SaveTemplate))
                    .height(34),
                );
                body.push(
                    button(
                        "browser-save-template",
                        "Save search URL",
                        act(Change::SaveTemplate),
                    )
                    .height(32),
                );
            }
            if field == Field::Viewport && prefs.viewport.mode == "responsive" {
                let size = |key, name, v: String, callback| {
                    input(key, name, v, callback)
                        .on_submit(act(Change::ApplySize))
                        .height(32)
                };
                body.push(
                    row([
                        size(
                            "browser-width",
                            "Width",
                            self.width
                                .clone()
                                .unwrap_or_else(|| prefs.viewport.width.to_string()),
                            |value| act(Change::Size(true, value)),
                        ),
                        size(
                            "browser-height",
                            "Height",
                            self.height
                                .clone()
                                .unwrap_or_else(|| prefs.viewport.height.to_string()),
                            |value| act(Change::Size(false, value)),
                        ),
                        button("browser-resize", "Apply", act(Change::ApplySize))
                            .width(88)
                            .height(32),
                    ])
                    .gap(6)
                    .height(34),
                );
            }
        }
        body.push(
            row([
                input(PROFILE, "New browser profile", &self.name, |s| {
                    act(Change::Name(s))
                })
                .on_submit(act(Change::Add))
                .height(34),
                button("browser-add-profile", "Add profile", act(Change::Add))
                    .width(118)
                    .height(34),
            ])
            .gap(8)
            .height(36),
        );
        body.push(
            button(
                "browser-auto-preview",
                if prefs.auto_show_floating_preview {
                    "✓  Show floating preview automatically"
                } else {
                    "Show floating preview automatically"
                },
                act(Change::TogglePreview),
            )
            .height(36),
        );
        if let Some(problem) = self.problem {
            body.push(label("browser-problem", problem).height(44));
        }
        column(body).gap(10)
    }
}
