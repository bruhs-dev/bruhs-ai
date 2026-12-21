use super::*;
use crate::{
    appearance::{overlay, prose_for, small_action_width, theme_for},
    companion::{
        creation,
        phone::{inline_composer, scaled},
        rows, Inbox,
    },
};
use bruhs_models::num::ToIntSaturating;

impl Inbox {
    pub(in crate::companion) fn new_thread(&self, bounds: Rect) -> View<Action> {
        let draft = &self.pages.draft;
        let content = if self.pages.models.is_some() || draft.choosing {
            self.pages.view(false, self.capture.active()).padding(16)
        } else {
            self.creation_form(bounds)
        };
        row([spacer(), content.width(760), spacer()]).gap(0)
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
            size: scaled(14).min(18),
            foreground: Some(ink),
            ..p.body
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
        let name = selected
            .and_then(|p| p.branch.as_deref())
            .filter(|v| !v.trim().is_empty())
            .map_or_else(
                || project.to_owned(),
                |branch| format!("{project} · {branch}"),
            );
        let mut views = vec![
            spacer().height(4),
            row([
                spacer().width(12),
                self.icon_action(
                    "back",
                    "Back",
                    asset!("chevron-left"),
                    Action::Page(Event::Switch(Tab::Threads)),
                ),
                button(
                    "creation-host",
                    host,
                    Action::Page(Event::Picker(Some(Picker::Computer))),
                )
                .enabled(idle)
                .control_style(ControlStyle {
                    image: Some(asset!("chevron-down")),
                    trailing: true,
                    text: small,
                    centered: true,
                    accessibility_label: Some(format!("Choose computer, {host}")),
                    ..Default::default()
                }),
                self.icon_action(
                    "choose-project",
                    "Choose a project",
                    asset!("folder"),
                    choose.clone(),
                )
                .enabled(draft.ready && idle),
                spacer().width(12),
            ])
            .height(44)
            .gap(4),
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
                .height(44)
                .enabled(draft.ready && idle)
                .control_style(ControlStyle {
                    image: Some(asset!("chevron-down")),
                    trailing: true,
                    text: small,
                    accessibility_label: Some(format!("Change project, {name}")),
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
        let editor = editor("draft", "Ask anything", 1, &draft.text, |text| {
            Action::Page(Event::Create(Edit::Text(text)))
        })
        .control_style(self.composer_style(bounds));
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
                self.icon_action(
                    "creation-tools",
                    "Add to thread",
                    asset!("paperclip"),
                    Action::Page(Event::Picker(Some(Picker::Tools))),
                )
                .enabled(idle),
            );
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
                    .width(item_width)
                    .control_style(ControlStyle {
                        text: small,
                        icon_only: item_width < 90,
                        image: model
                            .and_then(|m| rows::logo(m.provider))
                            .or(Some(asset!("bot"))),
                        accessibility_label: Some(format!("Choose model, {label}")),
                        radius: 22,
                        fill: Some(overlay(
                            theme.surface,
                            Rgb::from_hex(p.palette.text[0]),
                            if theme.dark { 5 } else { 4 },
                        )),
                        ..Default::default()
                    }),
            );
            width += item_width;
        }
        actions.push(spacer());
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
                small_action_width(title, small.size) + 24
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
        views.push(self.composer_surface(bounds, editor, actions, width));
        views.push(spacer().height(8));
        column(views).gap(0)
    }
}
