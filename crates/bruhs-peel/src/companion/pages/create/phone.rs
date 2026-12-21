use super::*;
use crate::{
    appearance::{overlay, prose_for, small_action_width, theme_for},
    companion::{
        creation,
        phone::{display, inline_composer, scaled},
        rows, Inbox,
    },
};
use bruhs_models::num::ToIntSaturating;

impl Inbox {
    pub(in crate::companion) fn new_thread(&self, bounds: Rect) -> View<Action> {
        let draft = &self.pages.draft;
        let picking = self.pages.models.is_some() || draft.choosing;
        let tab_bar = picking || !peel::ios_keyboard_visible();
        let content = if picking {
            self.pages.view(false, self.capture.active()).padding(16)
        } else {
            let mut form = bounds;
            if tab_bar {
                form.height = (form.height - 66.).max(0.);
            }
            self.creation_form(form)
        };
        if tab_bar {
            self.with_navigation(vec![content])
        } else {
            row([spacer(), content.width(760), spacer()]).gap(0)
        }
    }

    fn creation_form(&self, bounds: Rect) -> View<Action> {
        let p = prose_for(self.mode);
        let theme = theme_for(self.mode);
        let draft = &self.pages.draft;
        let host = self
            .pages
            .connection
            .as_ref()
            .map_or("Computer", |c| c.host.as_str());
        let ink = Rgb::from_hex(p.palette.text[2]);
        let small = TextStyle {
            size: scaled(14).min(if inline_composer(bounds) { 18 } else { 25 }),
            foreground: Some(ink),
            ..p.body
        };
        let spacious = bounds.height >= 480.;
        let selector = if spacious {
            TextStyle {
                size: display(14),
                ..small
            }
        } else {
            small
        };
        let selector_height = if spacious {
            (selector.size * 2 + 4).max(44)
        } else {
            44
        };
        let idle = !self.capture.active() && !self.pages.loading;
        let choose = Action::Page(Event::Create(Edit::Choose));
        let selected = draft.selected();
        let project = draft
            .pull
            .as_deref()
            .or(draft.source.as_deref())
            .or_else(|| selected.map(|p| p.name.as_str()))
            .unwrap_or(if !draft.ready {
                "Loading projects…"
            } else if draft.access == ProjectAccess::ExistingOnly {
                "Choose a project"
            } else {
                "No project"
            });
        let branch = selected
            .and_then(|p| p.branch.as_deref())
            .filter(|v| !v.trim().is_empty());
        let name = branch.map_or_else(
            || project.to_owned(),
            |branch| format!("{project} \u{fffc} {branch}"),
        );
        let spoken = branch.map_or_else(
            || project.to_owned(),
            |branch| format!("{project} · {branch}"),
        );
        let navigation = |icon| ControlStyle {
            image: Some(icon),
            icon_only: true,
            text: small,
            fill: Some(theme.surface),
            radius: 22,
            border: Some(Rgb::from_hex(p.palette.surface[2])),
            ..Default::default()
        };
        let max_width = (bounds.width * 0.58).to_u16_saturating();
        let host_width = small_action_width(host, selector.size)
            .saturating_add(58)
            .clamp(44, max_width.max(44));
        let mut views = vec![
            spacer().height(4),
            row([
                spacer().width(8),
                button("back", "Back", Action::Page(Event::Switch(Tab::Threads)))
                    .width(44)
                    .height(44)
                    .control_style(navigation(asset!("chevron-left"))),
                spacer(),
                button(
                    "creation-host",
                    format!("\u{fffc} {host}"),
                    Action::Page(Event::Picker(Some(Picker::Computer))),
                )
                .enabled(idle)
                .width(host_width)
                .height(selector_height)
                .control_style(ControlStyle {
                    image: Some(asset!("chevron-down")),
                    accessory: Some((asset!("monitor").png, 18)),
                    fill: Some(theme.surface),
                    border: Some(Rgb::from_hex(p.palette.surface[2])),
                    radius: selector_height / 2,
                    trailing: true,
                    text: TextStyle {
                        size: if spacious {
                            display(13)
                        } else {
                            scaled(13).min(small.size)
                        },
                        ..small
                    },
                    centered: true,
                    accessibility_label: Some(format!("Choose computer, {host}")),
                    ..Default::default()
                }),
                button("choose-project", "Choose a project", choose.clone())
                    .width(44)
                    .height(44)
                    .control_style(navigation(asset!("folder")))
                    .enabled(draft.ready && idle),
                spacer().width(8),
            ])
            .height(selector_height)
            .center_items()
            .gap(8),
            spacer(),
        ];
        if bounds.height >= 480. {
            views.push(
                row([
                    spacer(),
                    label("creation-mark", "")
                        .width(52)
                        .height(52)
                        .control_style(ControlStyle {
                            image: Some(asset!("brand")),
                            ..Default::default()
                        }),
                    spacer(),
                ])
                .gap(0)
                .height(52),
            );
            views.push(spacer().height(16));
        }
        if bounds.height >= 400. {
            views.push(
                heading("hero-heading", "Where do we start?")
                    .height(scaled(32).min(45))
                    .control_style(ControlStyle {
                        text: TextStyle {
                            font: p.heading,
                            size: scaled(23).min(32),
                            ..p.body
                        },
                        centered: true,
                        ..Default::default()
                    }),
            );
        }
        views.push(
            button("change-project", &name, choose)
                .height(selector_height)
                .enabled(draft.ready && idle)
                .control_style(ControlStyle {
                    image: Some(asset!("chevron-down")),
                    trailing: true,
                    text: selector,
                    accessibility_label: Some(format!("Change project, {spoken}")),
                    accessory: branch.map(|_| (asset!("git-branch").png, 16)),
                    ..Default::default()
                }),
        );
        views.push(spacer());
        let writable = self.pages.can_send_first();
        let notice = if self.pages.failed {
            Some("Couldn’t complete the request. Try again.")
        } else if let Some(error) = draft.error {
            Some(error)
        } else if draft.hidden_removed {
            Some("Hidden characters were removed.")
        } else if !writable {
            Some("Read-only preview. Drafts stay on this screen.")
        } else {
            None
        };
        if let Some(notice) = notice {
            views.push(
                label("draft-info", notice)
                    .control_style(ControlStyle {
                        text: theme.secondary,
                        centered: true,
                        ..Default::default()
                    })
                    .height(36),
            );
        }
        let compact = writable
            && draft.pull.is_none()
            && draft.text.is_empty()
            && !peel::ios_keyboard_visible()
            && bounds.width / peel::ios_text_scale() >= 330.;
        let field = || {
            let mut style = self.composer_style(bounds);
            if compact {
                style.text_padding = Some((6, 10));
            }
            editor("draft", "Ask anything", 1, &draft.text, |text| {
                Action::Page(Event::Create(Edit::Text(text)))
            })
            .control_style(style)
        };
        let mut actions = Vec::new();
        let mut width = 0;
        let device = writable
            && self
                .pages
                .connection
                .as_ref()
                .is_some_and(|c| c.device_inputs.is_some());
        if writable && draft.pull.is_none() {
            actions.push(
                button(
                    "creation-tools",
                    "+",
                    Action::Page(Event::Picker(Some(Picker::Tools))),
                )
                .width(44)
                .height(44)
                .enabled(idle)
                .control_style(ControlStyle {
                    text: TextStyle { size: 24, ..small },
                    accessibility_label: Some("Add to thread".to_owned()),
                    radius: 22,
                    fill: Some(overlay(
                        theme.surface,
                        Rgb::from_hex(p.palette.text[0]),
                        if theme.dark { 5 } else { 4 },
                    )),
                    ..Default::default()
                }),
            );
            if compact {
                actions.push(field().height(44));
            }
            width += 48;
        }
        if draft.pull.is_none() {
            let model = draft.model.as_ref();
            let name = model.map_or("Default", |m| m.label.as_str());
            let label = model.map_or("Computer default", |m| m.label.as_str());
            let reserved =
                width + 48 * u16::from(device) + if inline_composer(bounds) { 234 } else { 90 };
            let max = bounds.width.to_u16_saturating().saturating_sub(reserved);
            let item_width = small_action_width(name, small.size)
                .saturating_add(54)
                .min(max.max(44));
            actions.push(
                button("model", name, Action::Page(Event::LoadModels))
                    .enabled(draft.destination_ready() && idle)
                    .height(44)
                    .width(if compact { 44 } else { item_width })
                    .control_style(ControlStyle {
                        text: small,
                        icon_only: compact || item_width < 90,
                        image: model.and_then(|m| rows::logo(m.provider)).or(Some(Raster {
                            scale: std::num::NonZeroU8::new(5).expect("20 point model icon"),
                            ..asset!("bot")
                        })),
                        accessibility_label: Some(format!("Choose model, {label}")),
                        radius: 22,
                        fill: (!compact).then(|| {
                            overlay(
                                theme.surface,
                                Rgb::from_hex(p.palette.text[0]),
                                if theme.dark { 5 } else { 4 },
                            )
                        }),
                        ..Default::default()
                    }),
            );
            width += item_width;
        }
        if !compact {
            actions.push(spacer());
        }
        if device && draft.pull.is_none() {
            let (title, icon) = self.capture.control();
            actions.push(
                self.icon_action(
                    "creation-dictate",
                    title,
                    icon,
                    Action::Media(media::Edit::Dictate),
                )
                .enabled(
                    self.pages.form_ready()
                        && !matches!(
                            self.capture,
                            media::Capture::Picking | media::Capture::Finishing
                        ),
                ),
            );
            width += 48;
        }
        if compact {
            let ring = if theme.dark {
                Rgb(255, 255, 255)
            } else {
                Rgb(0, 0, 0)
            };
            let content = row(actions)
                .gap(0)
                .padding(5)
                .background(theme.surface)
                .corner_radius(27);
            let capsule = column([content])
                .padding(1)
                .background(overlay(theme.surface, ring, 15))
                .corner_radius(28);
            views.push(
                row([spacer().width(16), capsule, spacer().width(16)])
                    .gap(0)
                    .height(56),
            );
            return column(views).gap(0);
        }
        if writable {
            let active = idle
                && !self.pages.failed
                && draft.destination_ready()
                && (draft.pull.is_some() || !draft.text.trim().is_empty());
            let pull = draft.pull.is_some();
            let (key, title) = if pull {
                ("prepare-pull", "Prepare on computer")
            } else {
                ("create-send", "Send")
            };
            let button_width = if pull {
                small_action_width(title, small.size).saturating_add(24)
            } else {
                44
            };
            let accent = Rgb::from_hex(p.palette.accent[4]);
            actions.push(
                button(key, title, Action::Creation(creation::Event::Start))
                    .width(button_width)
                    .height(44)
                    .enabled(active)
                    .control_style(ControlStyle {
                        text: TextStyle {
                            foreground: Some(theme.surface),
                            ..small
                        },
                        image: (!pull).then_some(asset!("arrow-up")),
                        icon_only: !pull,
                        fill: Some(if active {
                            accent
                        } else {
                            overlay(theme.surface, accent, 60)
                        }),
                        radius: 22,
                        ..Default::default()
                    }),
            );
            width += button_width + 8;
        }
        views.push(self.composer_surface(bounds, &draft.text, field(), actions, width));
        if peel::ios_keyboard_visible() {
            views.push(spacer().height(8));
        }
        column(views).gap(0)
    }
}
