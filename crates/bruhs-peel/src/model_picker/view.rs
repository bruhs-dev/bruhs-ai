use super::*;
use bruhs_models::num::ToIntSaturating;

impl Sidebar {
    pub(crate) fn model_controls(
        &self,
        controls: &mut Vec<View<Action>>,
        height: u16,
        pane_width: f64,
        reserved: u16,
    ) -> u16 {
        let selection = &self.threads[&self.current].model;
        let desktop = cfg!(target_os = "macos") && height == 32;
        let budget = pane_width - f64::from(reserved + Self::FOOTER_INSETS);
        let compact_chips = desktop && (f64::from(Self::MODEL_AND_EFFORT)..270.).contains(&budget);
        let effort = self
            .live
            .as_ref()
            .and_then(|live| live.kiro.shown_effort(selection))
            .or_else(|| selection.effort());
        let bars =
            effort.and_then(|level| self.appearance.effort_bars?.bars(level.count, level.filled));
        let effort = effort.map(|level| level.label).filter(|label| {
            budget >= Self::FULL_CHIPS
                || (compact_chips && (bars.is_some() || label.chars().count() <= 5))
        });
        let width = if compact_chips && effort.is_some() {
            budget.to_u16_saturating()
        } else if budget >= 270. {
            164
        } else if budget >= Self::FULL_CHIPS {
            112
        } else if budget >= 146. {
            138
        } else {
            78
        };
        let title = selection.label();
        let mut text = appearance::small_label();
        text.foreground = Some(appearance::composer().action);
        let provider = AgentProvider::for_model(&selection.id);
        let accent = marks::acp_instance(&selection.id)
            .and_then(|instance| self.models.accents.get(instance).copied());
        let original =
            (cfg!(target_os = "macos") && provider == AgentProvider::Claude) || accent.is_some();
        let mark = match (accent, provider) {
            (Some(color), _) => marks::provider(provider, Some(color), 16).bytes(),
            (None, AgentProvider::Claude) => appearance::claude_mark_in_link_color(),
            _ => provider_mark(provider).bytes,
        };
        let caption = if width == 78 && !compact_chips {
            "Model"
        } else {
            title.strip_prefix("Claude ").unwrap_or(&title)
        };
        let fitted = cfg!(target_os = "macos") && (budget >= 270. || compact_chips);
        let label_width = |label: &str| appearance::small_action_width(label, text.size);
        let effort_width = effort.map_or(0, |value| {
            if let Some(bars) = bars {
                u16::try_from(bars.natural_width() + 20)
                    .unwrap_or(92)
                    .max(height)
            } else if fitted {
                label_width(value).saturating_add(20).clamp(44, 92)
            } else {
                92
            }
        });
        let width = if fitted {
            let limit = if compact_chips && effort.is_some() {
                width.saturating_sub(effort_width).max(44)
            } else {
                width.min(220 - effort_width)
            };
            bruhs_ui::controls::Controls::small_width(caption, true)
                .saturating_add(3)
                .clamp(44, limit)
        } else {
            width
        };
        let chip =
            |button| appearance::composer().composer_action(button, 8, appearance::drop_fill());
        let icon_only = cfg!(target_os = "macos") && budget < 78.;
        let leading = cfg!(target_os = "macos") && !icon_only;
        let model = button("model", caption, open(false))
            .expanded(self.models.is_open())
            .width(if icon_only { height } else { width })
            .height(height)
            .control_style(ControlStyle {
                text,
                svg: Some(mark),
                svg_size: Some(12),
                svg_spacing: bruhs_ui::controls::SMALL_SVG_SPACING,
                leading,
                text_padding: leading.then_some((10, 0)),
                preserve_svg_color: original,
                icon_only,
                accessibility_label: Some(format!(
                    "Change model: {title}{}",
                    self.keybindings.hints.model_suffix
                )),
                ..Default::default()
            });
        let model = if cfg!(target_os = "macos") {
            model.button_binding(&self.models.opener)
        } else {
            model
        };
        controls.push(chip(model));
        if let Some(effort) = effort {
            controls.push(chip(
                button(
                    "effort",
                    if bars.is_some() { "" } else { effort },
                    open(true),
                )
                .expanded(self.models.is_open())
                .width(effort_width)
                .height(height)
                .control_style(ControlStyle {
                    text,
                    level_bars: bars,
                    accessibility_label: Some(format!("Change reasoning effort, {effort}")),
                    ..Default::default()
                }),
            ));
        }
        if fitted {
            budget
                .to_u16_saturating()
                .saturating_sub(width + effort_width)
        } else {
            0
        }
    }
}

const RAIL_WIDTH: u16 = if cfg!(any(target_os = "macos", target_os = "ios")) {
    45
} else {
    132
};
const SETTINGS_WIDTH: u16 = if cfg!(target_os = "macos") { 192 } else { 210 };
const PANEL_GAP: u16 = 8;
const DIALOG_PADDING: u16 = 12;

impl Models {
    pub(crate) fn opener(&self) -> Option<peel::ButtonBinding> {
        (cfg!(target_os = "macos") && self.is_open()).then(|| self.opener.clone())
    }

    pub(crate) fn reanchor(&mut self, opener: Option<(peel::Key, Rect)>) {
        if let Some(picker) = &mut self.picker {
            picker.anchor = opener.map(|(_, bounds)| bounds);
        }
    }

    fn placement(bounds: Rect, anchor: Option<Rect>, preferred: f64) -> Rect {
        let width = (bounds.width - 24.).clamp(0., preferred);
        let height = (bounds.height - 36.).clamp(0., 440.);
        let centered = Rect {
            x: (bounds.width - width) / 2.,
            y: (bounds.height - height) / 2.,
            width,
            height,
        };
        let Some(button) = anchor else {
            return centered;
        };
        let top = 54.;
        let bottom = (button.y - 9.).min(bounds.height - 12.);
        let room = bottom - top;
        let minimum = if width < preferred { 356. } else { 264. };
        if room < minimum || width < 320. {
            return centered;
        }
        let height = room.min(390.);
        Rect {
            x: (button.x + button.width - width).clamp(12., (bounds.width - width - 12.).max(12.)),
            y: bottom - height,
            width,
            height,
        }
    }

    pub(crate) fn dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        let picker = self.picker.as_ref()?;
        let rail = if picker.tabs.items().is_empty() {
            0.
        } else {
            f64::from(RAIL_WIDTH + PANEL_GAP)
        };
        let settings = if picker.options.items().is_empty() {
            0.
        } else {
            f64::from(SETTINGS_WIDTH + PANEL_GAP)
        };
        let needed = picker.inline.as_ref().map_or(0., |inline| {
            inline.min_width + rail + f64::from(2 * DIALOG_PADDING)
        });
        let minimum = if cfg!(target_os = "macos") {
            552.
        } else {
            610.
        };
        let placement = Self::placement(bounds, picker.anchor, (needed + settings).max(minimum));
        let width = placement.width;
        let stacked = width < 510. || width < needed + settings;
        let close = Action::Model(Event::Close);
        let query = input(
            "model-query",
            "Search or enter model ID…",
            &picker.query,
            |q| Action::Model(Event::Query(q)),
        )
        .navigates("models")
        .on_cancel(close.clone())
        .height(32);
        let list = if picker.catalog.is_none() {
            match &picker.error {
                Some(error) => label("model-error", error),
                None => label("model-loading", "Loading models…"),
            }
        } else if picker.models.items().is_empty() {
            if picker.active.as_deref() == Some(browse::FAVORITES) {
                label("model-empty", "No favorites yet")
            } else {
                label("model-empty", "No models match. Enter a provider/model ID.")
            }
        } else {
            let rows = picker
                .inline
                .as_ref()
                .filter(|_| width >= needed)
                .map_or(&picker.models, |inline| &inline.rows);
            list_box("models", "Models", rows.clone(), |id| {
                Action::Model(Event::Pick(id))
            })
            .on_context_menu(|id, key| Action::Model(Event::Variant(id, key)))
            .wrap_navigation()
        };
        let notices: Vec<_> = picker
            .catalog
            .as_ref()
            .and(picker.error.clone())
            .into_iter()
            .chain(picker.runtimes.notices())
            .collect();
        let list = if notices.is_empty() {
            list
        } else {
            let lines = u16::try_from(notices.len()).unwrap_or(u16::MAX);
            column([
                label("model-error", notices.join("\n")).height(lines.saturating_mul(24)),
                list,
            ])
        };
        let list = if picker.tabs.items().is_empty() {
            list
        } else {
            let rail = list_box(browse::RAIL, "Providers", picker.tabs.clone(), |id| {
                Action::Model(Event::Tab(id))
            })
            .wrap_navigation()
            .width(RAIL_WIDTH);
            row([rail, list]).gap(PANEL_GAP)
        };
        let content = if picker.options.items().is_empty() {
            list
        } else {
            let settings = list_box(
                "model-options",
                format!("{} options", picker.current),
                picker.options.clone(),
                |id| Action::Model(Event::Set(id)),
            )
            .wrap_navigation();
            if stacked {
                column([list, settings])
            } else {
                row([list, settings.width(SETTINGS_WIDTH)]).gap(PANEL_GAP)
            }
        };
        let favorite = button(
            "favorite-model",
            if picker.favorite {
                "Unfavorite"
            } else {
                "Favorite"
            },
            Action::Model(Event::Favorite),
        )
        .enabled(picker.catalog.is_some())
        .width(110);
        Some(Dialog {
            bounds: placement,
            dismiss: close.clone(),
            body: column([
                row([
                    label("model-title", "Model"),
                    favorite,
                    button("close-model", "Done", close).width(72),
                ])
                .center_items()
                .height(32),
                query,
                content,
            ])
            .padding(DIALOG_PADDING)
            .background(appearance::theme().surface)
            .corner_radius(8),
        })
    }
}
