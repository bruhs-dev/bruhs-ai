use super::editor::ThemeAction;
use super::library::{InstalledTheme, ThemeFile};
use super::*;

#[derive(Clone)]
pub(super) enum ThemeChoice {
    BuiltIn(ThemeFamily),
    Custom(Arc<InstalledTheme>),
}
fn distinguish_preset(name: &str, kind: &str) -> String {
    if ThemeFamily::ALL
        .iter()
        .any(|f| f.label().eq_ignore_ascii_case(name.trim()))
    {
        format!("{kind} {name}")
    } else {
        name.to_owned()
    }
}

impl ThemeChoice {
    pub(super) fn label(&self) -> String {
        match self {
            Self::BuiltIn(f) => f.label().to_owned(),
            Self::Custom(t) => distinguish_preset(&t.file.name, "Custom"),
        }
    }
    pub(super) fn key(&self) -> String {
        match self {
            Self::BuiltIn(f) => f.picker_key().into(),
            Self::Custom(t) => format!("custom-{}", t.file.id),
        }
    }
    fn palette(&self, mode: ThemeMode) -> Option<&Palette> {
        match self {
            Self::BuiltIn(f) => Some(f.palette(mode)),
            Self::Custom(t) => t.palette(mode),
        }
    }
    pub(super) fn duplicate(&self) -> ThemeFile {
        match self {
            Self::BuiltIn(f) => ThemeFile::seed(
                &format!("{} copy", f.label()),
                f.palette(ThemeMode::Light),
                f.palette(ThemeMode::Dark),
            ),
            Self::Custom(t) => t.file.duplicate(),
        }
    }
}

use bruhs_ui::press::{focusable_control, on_press_view, Interactivity};
use bruhs_ui::theme::{Palette, ThemeMode};

pub(super) fn picker_button(id: String, label: String, selected: bool) -> bruhs_ui::press::Control {
    focusable_control(
        div().id(SharedString::from(id.clone())),
        Role::Button,
        label,
        Interactivity::Enabled,
    )
    .debug_selector(move || id)
    .aria_toggled(if selected {
        Toggled::True
    } else {
        Toggled::False
    })
    // Chosen is the theme's selection fill; the border stays neutral.
    .border_color(theme::rambutan_600().opacity(0.5))
    .when(selected, |el| el.bg(theme::selection()))
    .hover(|el| el.bg(theme::fill_hover()))
}

pub(super) fn selection_check() -> Div {
    div()
        .absolute()
        .top_0()
        .right_0()
        .size(px(16.))
        .rounded_full()
        .bg(theme::persimmon_400())
        .border_1()
        .border_color(theme::longan_950())
        .flex()
        .items_center()
        .justify_center()
        .child(
            svg()
                .path(assets::CHECK_ICON_PATH)
                .size(px(12.))
                .text_color(theme::longan_950()),
        )
}

impl Workspace {
    pub(super) fn apply_picker_change(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.apply_device_appearance(window, cx);
        self.persist_and_notify(cx);
    }

    /// System / Light / Dark: the theme's segmented control, as radios.
    fn scheme_picker(&self, cx: &Context<'_, Self>) -> AnyElement {
        use bruhs_ui::icons;
        const CHOICES: [(&str, ColorScheme, &str); 3] = [
            ("System", ColorScheme::System, icons::MONITOR),
            ("Light", ColorScheme::Light, icons::SUN),
            ("Dark", ColorScheme::Dark, icons::MOON),
        ];
        let current = self.appearance.scheme;
        let view = cx.entity().downgrade();
        bruhs_ui::tabs::Tabs::new(
            "settings-theme-mode",
            "Color scheme",
            bruhs_ui::tabs::TabStyle::Segmented,
            CHOICES
                .iter()
                .position(|(_, scheme, _)| *scheme == current)
                .unwrap_or(0),
        )
        .radio()
        .items(CHOICES.map(|(label, scheme, icon)| {
            let active = current == scheme;
            let group = SharedString::from(format!("settings-scheme-{}", scheme.id()));
            bruhs_ui::tabs::TabItem::new(group.clone(), format!("Use {label} appearance"))
                .debug_selector(group.clone())
                .group(group.clone())
                .child(
                    svg()
                        .path(icon)
                        .size(px(16.))
                        .flex_shrink_0()
                        .text_color(if active {
                            theme::rambutan_100()
                        } else {
                            theme::rambutan_400()
                        })
                        .when(!active, |el| {
                            el.group_hover(group, |el| el.text_color(theme::rambutan_100()))
                        }),
                )
                .child(label)
        }))
        .on_select(move |index, window, cx| {
            if let Some(&(_, scheme, _)) = CHOICES.get(index) {
                view.update(cx, |ws, cx| {
                    ws.appearance.scheme = scheme;
                    ws.apply_picker_change(window, cx);
                })
                .ok();
            }
        })
        .into_any_element()
    }

    pub(in crate::views::workspace) fn theme_library(
        &self,
        width: f32,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let groups = self.custom_themes.card_groups();
        let min_width = if groups.is_empty() { 196. } else { 255. };
        let columns = if width >= min_width * 3. + 40. {
            3
        } else if width >= min_width * 2. + 32. {
            2
        } else {
            1
        };
        let mut cards = div().grid().grid_cols(columns).gap_2().min_w_0().children(
            ThemeFamily::ALL
                .into_iter()
                .map(|family| self.theme_card(ThemeChoice::BuiltIn(family), vec![], cx)),
        );
        for group in groups {
            let first = &group[0];
            let choice = match first.file.collection() {
                Some(id) => self
                    .theme_navigation
                    .current(id, &group, &self.custom_themes),
                None => first.clone(),
            };
            cards = cards.child(self.theme_card(ThemeChoice::Custom(choice), group, cx));
        }
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .overflow_hidden()
            .rounded_lg()
            .border_1()
            .border_color(theme::longan_800())
            .bg(theme::longan_900())
            .child(self.settings_row(
                "desktop-settings-row-themes",
                "Theme",
                "",
                self.scheme_picker(cx),
            ))
            .child(Self::conversation_preview(cx))
            .child(
                cards.p_3().w_full().child(on_press_view(
                    focusable_control(
                        div().id("settings-add-theme"),
                        Role::Button,
                        "Add theme",
                        Interactivity::Enabled,
                    )
                    .debug_selector(|| "settings-add-theme".into())
                    .relative()
                    .rounded_md()
                    .min_h(px(84.))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .justify_center()
                    .items_center()
                    .text_sm()
                    .hover(|el| el.bg(theme::fill_hover()))
                    .child(
                        gpui::canvas(
                            |_, _, _| (),
                            |bounds, _, w, _| {
                                let dot = px(2.);
                                let color = theme::rambutan_600();
                                let paint = |w: &mut Window, x, y| {
                                    w.paint_quad(
                                        gpui::fill(Bounds::new(point(x, y), size(dot, dot)), color)
                                            .corner_radii(dot),
                                    );
                                };
                                let mut x = bounds.left() + px(4.);
                                while x < bounds.right() - px(3.) {
                                    paint(w, x, bounds.top());
                                    paint(w, x, bounds.bottom() - dot);
                                    x += px(5.);
                                }
                                let mut y = bounds.top() + px(4.);
                                while y < bounds.bottom() - px(3.) {
                                    paint(w, bounds.left(), y);
                                    paint(w, bounds.right() - dot, y);
                                    y += px(5.);
                                }
                            },
                        )
                        .absolute()
                        .size_full(),
                    )
                    .child(
                        svg()
                            .path(assets::PLUS_ICON_PATH)
                            .size(px(18.))
                            .text_color(theme::rambutan_300()),
                    )
                    .child("Add theme"),
                    cx,
                    |ws, w, cx| ws.open_add_theme(w, cx),
                )),
            )
            .into_any_element()
    }

    fn choice_active(&self, choice: &ThemeChoice, mode: ThemeMode) -> bool {
        let selected = self.custom_themes.selection(mode);
        match choice {
            ThemeChoice::Custom(theme) => selected == Some(&theme.file.id),
            ThemeChoice::BuiltIn(family) => {
                selected.is_none()
                    && *family
                        == match mode {
                            ThemeMode::Light => self.appearance.light_theme,
                            ThemeMode::Dark => self.appearance.dark_theme,
                        }
            }
        }
    }

    pub(super) fn select_palette_choice(
        &mut self,
        choice: &ThemeChoice,
        half: Option<ThemeMode>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            if half.is_some_and(|half| half != mode) || choice.palette(mode).is_none() {
                continue;
            }
            let custom = match choice {
                ThemeChoice::Custom(theme) => Some(theme.file.id.clone()),
                ThemeChoice::BuiltIn(family) => {
                    match mode {
                        ThemeMode::Light => self.appearance.light_theme = *family,
                        ThemeMode::Dark => self.appearance.dark_theme = *family,
                    };
                    None
                }
            };
            Arc::make_mut(&mut self.custom_themes).select(mode, custom);
        }
        self.apply_picker_change(window, cx);
    }

    fn theme_card(
        &self,
        choice: ThemeChoice,
        group: Vec<Arc<InstalledTheme>>,
        cx: &Context<'_, Self>,
    ) -> Stateful<Div> {
        let collection = group.first().filter(|_| group.len() > 1).map(|t| &t.file);
        let collection_label = collection
            .and_then(ThemeFile::collection_label)
            .map(|name| distinguish_preset(name, "Collection"));
        let label = collection_label.clone().unwrap_or_else(|| choice.label());
        let key = collection
            .and_then(ThemeFile::collection)
            .map_or_else(|| choice.key(), |id| format!("collection-{id}"));
        let swatches = if collection.is_some() {
            self.collection_preview(&group, cx)
        } else {
            div().flex().items_center().gap_1().children(
                [(ThemeMode::Light, "Light"), (ThemeMode::Dark, "Dark")]
                    .into_iter()
                    .filter_map(|(mode, name)| {
                        let p = choice.palette(mode)?;
                        let active = self.choice_active(&choice, mode);
                        let id = format!("settings-theme-{key}-{name}");
                        let tooltip = format!("Use {label} for {name} mode");
                        let button = picker_button(id, tooltip.clone(), active)
                            .block_mouse_except_scroll()
                            .flex_1()
                            .justify_center()
                            .rounded_md()
                            .px_2()
                            .min_h(px(theme::CONTROL_SM_PX))
                            .flex()
                            .items_center()
                            .gap_1()
                            .text_xs()
                            .tooltip(move |window, cx| {
                                Tooltip::new(tooltip.clone()).build(window, cx)
                            })
                            .child(div().size(px(16.)).child(super::collection::color_disc(p)))
                            .child(name)
                            .child(div().size(px(theme::ICON_XS_PX)).when(active, |el| {
                                el.child(
                                    svg()
                                        .path(assets::CHECK_ICON_PATH)
                                        .size_full()
                                        .text_color(theme::rambutan_100()),
                                )
                            }));
                        let selected = choice.clone();
                        let button = on_press_view(button, cx, move |ws, window, cx| {
                            ws.select_palette_choice(&selected, Some(mode), window, cx)
                        });
                        Some(button)
                    }),
            )
        };
        let (selected, tooltip) = if collection.is_some() {
            let selected = super::collection::collection_defaults(&group).all(|(mode, theme)| {
                self.custom_themes.selection(mode) == Some(theme.file.id.as_str())
            });
            (
                selected,
                format!("Use the first available variants of {label}"),
            )
        } else {
            let scope = match (
                choice.palette(ThemeMode::Light),
                choice.palette(ThemeMode::Dark),
            ) {
                (Some(_), Some(_)) => "light and dark modes",
                (Some(_), None) => "light mode",
                _ => "dark mode",
            };
            let selected = [ThemeMode::Light, ThemeMode::Dark]
                .into_iter()
                .all(|mode| choice.palette(mode).is_none() || self.choice_active(&choice, mode));
            (selected, format!("Use {label} for {scope}"))
        };
        // Keep the full-card target behind its independent controls, so each has
        // its own hover, focus ring and accessible name.
        let card = picker_button(format!("settings-theme-{key}"), tooltip.clone(), selected)
            .absolute()
            .inset_0()
            .rounded_md()
            .border_color(gpui::transparent_black())
            .bg(gpui::transparent_black())
            .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx));
        let actions = [
            ThemeAction::Duplicate,
            ThemeAction::Edit,
            ThemeAction::Export,
            ThemeAction::Remove,
        ]
        .into_iter()
        .filter(|action| {
            *action == ThemeAction::Duplicate || matches!(choice, ThemeChoice::Custom(_))
        })
        .map(|action| {
            self.theme_action_button(
                action,
                choice.clone(),
                &key,
                collection_label.as_deref(),
                cx,
            )
        })
        .collect::<Vec<_>>();
        div()
            .id(SharedString::from(format!("theme-card-{key}")))
            .min_w_0()
            .border_1()
            .border_color(theme::longan_800())
            .rounded_md()
            .bg(theme::longan_950())
            .when(selected, |el| el.bg(theme::selection()))
            .relative()
            .p_2()
            .min_h(px(84.))
            .flex()
            .flex_col()
            .justify_between()
            .gap_2()
            .child(on_press_view(card, cx, move |ws, w, cx| {
                ws.select_theme_card(&choice, &group, w, cx)
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .text_size(px(14.))
                            .child(label),
                    )
                    .children(actions),
            )
            .child(swatches)
    }
}

#[cfg(test)]
mod tests {
    use super::super::library::ThemeLibrary;
    use super::{distinguish_preset, ThemeChoice, ThemeFamily, ThemeMode};

    #[test]
    fn theme_preset_names_keep_picker_keys_and_custom_choices_separate() {
        for (family, key, label) in [
            (ThemeFamily::Bruhs, "Bruhs", "Bruhs"),
            (ThemeFamily::Grove, "Grove", "Pandan"),
            (ThemeFamily::Ocean, "Ocean", "Blueberry"),
            (ThemeFamily::Ember, "Ember", "Persimmon"),
            (ThemeFamily::Iris, "Iris", "Mangosteen"),
        ] {
            let preset = ThemeChoice::BuiltIn(family);
            assert_eq!(preset.key(), key);
            assert_eq!(preset.label(), label);
            assert_eq!(preset.duplicate().name, format!("{label} copy"));
            let id = label.to_ascii_lowercase();
            let custom_id = if family == ThemeFamily::Bruhs {
                "handmade"
            } else {
                id.as_str()
            };
            let saved = serde_json::json!({
                "themes": [{"version":1, "id":custom_id, "name":label, "appearance":"dark",
                    "colors":{"canvas":"#151921"}}],
                "dark":custom_id
            });
            let library: ThemeLibrary = serde_json::from_value(saved).unwrap();
            assert_eq!(library.selection(ThemeMode::Dark), Some(custom_id));
            let installed = library.find(custom_id).unwrap().clone();
            let custom = ThemeChoice::Custom(installed.clone());
            assert_eq!(custom.label(), format!("Custom {label}"));
            assert_eq!(custom.key(), format!("custom-{custom_id}"));
            assert_eq!(custom.duplicate().name, format!("{label} copy"));
            assert_eq!(installed.file.name, label);
            assert_eq!(
                distinguish_preset(&id, "Collection"),
                format!("Collection {id}")
            );
        }
        assert_eq!(distinguish_preset("Nightfall", "Custom"), "Nightfall");
    }
}
