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
    FrameRate,
}

impl Field {
    fn label(self) -> (Key, &'static str) {
        match self {
            Self::Links => ("browser-links", "Open web links"),
            Self::Engine => ("browser-engine", "Search engine"),
            Self::Appearance => ("browser-appearance", "Appearance"),
            Self::Zoom => ("browser-zoom", "Page zoom"),
            Self::Viewport => ("browser-viewport", "Viewport"),
            Self::FrameRate => ("browser-frame-rate", "Frame rate"),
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
            Self::FrameRate => options(
                Prefs::FRAME_RATES,
                &prefs.effective_recording_frame_rate().to_string(),
            ),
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
            Self::FrameRate => {
                prefs.recording_frame_rate = Prefs::FRAME_RATES.get(at)?.0.parse().ok()?
            }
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
    #[cfg(target_os = "macos")]
    Removed(bruhs_models::Uuid, Result<(), &'static str>),
    #[cfg(target_os = "macos")]
    Delete(bruhs_models::Uuid),
    #[cfg(target_os = "macos")]
    Confirm(bruhs_models::Uuid),
    Choose(Field),
    Pick(Field, u64),
    Close,
    Name(String),
    Add,
    Template(String),
    SaveTemplate,
    TogglePreview,
    ToggleKeys,
    ToggleClicks,
    Size(bool, String),
    ApplySize,
}

#[derive(Default)]
pub(super) struct Page {
    #[cfg(target_os = "macos")]
    confirming: Option<bruhs_models::Uuid>,
    #[cfg(target_os = "macos")]
    can_delete: bool,
    #[cfg(target_os = "macos")]
    removing: bool,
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
            browser: Some(Page {
                #[cfg(target_os = "macos")]
                can_delete: self
                    .live
                    .as_ref()
                    .and_then(|l| l.writable_store_generation())
                    .is_some(),
                #[cfg(target_os = "macos")]
                removing: self.panel.removing_profile.is_some(),
                ..Default::default()
            }),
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
        #[cfg(target_os = "macos")]
        if self.panel.removing_profile.is_some()
            || (page.confirming.is_some() && !matches!(change, Change::Close | Change::Confirm(_)))
        {
            return;
        }
        let Ok(current) = self.panel.browser_settings() else {
            return;
        };
        let mut next = current.clone();
        page.problem = None;
        match change {
            #[cfg(target_os = "macos")]
            Change::Loaded(_) | Change::Removed(..) => return,
            #[cfg(target_os = "macos")]
            Change::Delete(id) => {
                if page.can_delete && current.default_profile == Some(id) {
                    page.field = None;
                    page.confirming = Some(id);
                    cx.focus("browser-keep");
                }
                return;
            }
            #[cfg(target_os = "macos")]
            Change::Confirm(id) => {
                let Some(generation) = self
                    .live
                    .as_ref()
                    .and_then(|l| l.writable_store_generation())
                else {
                    return;
                };
                if current.default_profile != Some(id) || page.confirming.take() != Some(id) {
                    return;
                }
                next.default_profile = None;
                if let Err(msg) = self.panel.update_browser(next) {
                    page.problem = Some(msg);
                    return;
                }
                self.panel.removing_profile = Some((id, Some(generation)));
                page.removing = true;
                cx.focus(LINK);
                return self.save_browser_settings(cx);
            }
            Change::Choose(field) => {
                page.field = Some(field);
                if let Some(at) = field.choices(current).1 {
                    cx.select(LIST, at as u64);
                }
                cx.focus(LIST);
                return;
            }
            Change::Close => {
                #[cfg(target_os = "macos")]
                if page.confirming.take().is_some() {
                    cx.focus("browser-delete");
                }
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
            Change::ToggleKeys => {
                next.recording_show_key_presses = !current.recording_show_key_presses
            }
            Change::ToggleClicks => {
                next.recording_show_mouse_presses = !current.recording_show_mouse_presses
            }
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
        self.save_browser_settings(cx);
    }

    fn save_browser_settings(&mut self, cx: &mut Context<Action>) {
        if let (Some(copy), Some(edits)) = (&mut self.workspace_copy, self.panel.browser_edits()) {
            copy.save_browser(edits.clone(), cx);
        }
        self.schedule_checkpoint(cx, false);
    }
}

fn switch(key: Key, title: Key, name: &'static str, on: bool, change: Change) -> View<Action> {
    let theme = appearance::theme();
    let control = appearance::controls().switch(
        key,
        name,
        (on, true),
        act(change),
        theme.window,
        theme.surface,
    );
    row([label(title, name), control.height(36)])
        .gap(10)
        .center_items()
        .height(40)
}

impl Page {
    pub(super) fn choosing(&self) -> bool {
        #[cfg(target_os = "macos")]
        if self.confirming.is_some() {
            return true;
        }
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
        #[cfg(target_os = "macos")]
        if self.removing {
            return label("browser-removing", "Deleting profile…").height(40);
        }
        #[cfg(target_os = "macos")]
        if let Some(id) = self.confirming {
            if let Some(profile) = prefs.profiles.iter().find(|p| p.id == id) {
                return column([
                    label("browser-profile-heading",format!("Delete “{}”?",profile.name)).height(50),
                    label("browser-warning","This permanently removes cookies, sign-ins and site storage for this profile.").height(if width<485.{64}else{36}),
                    button("browser-keep","Cancel",act(Change::Close)).height(36),
                    button("browser-confirm","Delete profile",act(Change::Confirm(id))).height(36)
                ]).gap(10);
            }
        }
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
            Field::FrameRate,
        ] {
            if field == Field::FrameRate {
                #[cfg(target_os = "macos")]
                if let Some(id) = prefs.default_profile.filter(|_| self.can_delete) {
                    body.push(
                        button(
                            "browser-delete",
                            "Delete selected profile…",
                            act(Change::Delete(id)),
                        )
                        .height(34),
                    );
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
                body.push(switch(
                    "browser-auto-preview",
                    "browser-auto-label",
                    "Show floating preview automatically",
                    prefs.auto_show_floating_preview,
                    Change::TogglePreview,
                ));
                body.push(heading("browser-recording", "Recording").height(30));
            }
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
                    Field::FrameRate => "browser-frame-rate-label",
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
                    Field::FrameRate => |id| act(Change::Pick(Field::FrameRate, id)),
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
        for (key, title, name, on, change) in [
            (
                "browser-show-keys",
                "browser-keys-label",
                "Show key presses",
                prefs.recording_show_key_presses,
                Change::ToggleKeys,
            ),
            (
                "browser-show-clicks",
                "browser-clicks-label",
                "Highlight clicks and holds",
                prefs.recording_show_mouse_presses,
                Change::ToggleClicks,
            ),
        ] {
            body.push(switch(key, title, name, on, change));
        }
        if let Some(problem) = self.problem {
            body.push(label("browser-problem", problem).height(44));
        }
        column(body).gap(10)
    }
}

#[cfg(target_os = "macos")]
impl Sidebar {
    pub(super) fn restore_browser_defaults(&mut self, cx: &mut Context<Action>) {
        let Ok(current) = self.panel.browser_settings() else {
            return;
        };
        if !current.has_changed_settings() || self.panel.removing_profile.is_some() {
            return;
        }
        let mut prefs = current.clone();
        prefs.restore_defaults();
        if self.panel.update_browser(prefs).is_ok() {
            self.save_browser_settings(cx);
        }
    }

    pub(crate) fn browser_checkpoint(
        &mut self,
        generation: u64,
        written: bool,
        cx: &mut Context<Action>,
    ) {
        let Some((id, Some(after))) = self.panel.removing_profile else {
            return;
        };
        if generation <= after {
            return;
        }
        self.panel.removing_profile = Some((id, None));
        if !written {
            self.browser_removed(
                id,
                Err("Could not save the profile change. No browser data was deleted."),
                cx,
            );
            return;
        }
        cx.local("browser-remove", async move {
            act(Change::Removed(
                id,
                peel::WebSession::remove_profile(id.into_bytes()).await,
            ))
        });
    }

    pub(super) fn browser_removed(
        &mut self,
        id: bruhs_models::Uuid,
        result: Result<(), &'static str>,
        cx: &mut Context<Action>,
    ) {
        if self.panel.removing_profile != Some((id, None)) {
            return;
        }
        self.panel.removing_profile = None;
        let result = result.and_then(|()| {
            let mut prefs = self.panel.browser_settings()?.clone();
            prefs.profiles.retain(|profile| profile.id != id);
            self.panel.update_browser(prefs)?;
            self.save_browser_settings(cx);
            Ok(())
        });
        let message = result.err().unwrap_or("Browser profile deleted.");
        cx.announce(message);
        if let Some(page) = &mut self.dock.settings.browser {
            page.removing = false;
            page.problem = Some(message);
            if matches!(self.dock.overlay, Overlay::Settings(_)) {
                cx.focus("browser-profile");
            }
        }
    }
}
