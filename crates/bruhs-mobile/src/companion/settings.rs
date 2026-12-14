//! Pairing-specific preferences and phone-local appearance.
use super::creation::Picker;
use super::navigation::{host_title, list_item};
use super::render::{activate_control, section};
use super::tools::glyph;
use super::*;
use bruhs_mobile_client::vault::Appearance;
use bruhs_ui::{
    card::{card, CardVariant},
    icons,
    tabs::{TabItem, TabStyle, Tabs},
};

impl Companion {
    pub(super) fn settings_page(&self, mut pane: Div, cx: &Context<'_, Self>) -> Div {
        if matches!(self.pages.picker, Some(Picker::Model { .. })) {
            return self.model_picker(pane, cx);
        }
        let current = cx
            .try_global::<crate::AppearanceChoice>()
            .map(|c| c.0)
            .unwrap_or_default();
        let appearances = [
            (Appearance::System, "System", icons::MONITOR),
            (Appearance::Light, "Light", icons::SUN),
            (Appearance::Dark, "Dark", icons::MOON),
        ];
        let selected = appearances
            .iter()
            .position(|(choice, _, _)| *choice == current)
            .unwrap_or_default();
        let view = cx.entity().downgrade();
        let themes = Tabs::new(
            "appearance-choices",
            "Appearance",
            TabStyle::Segmented,
            selected,
        )
        .radio()
        .column_triggers()
        .touch_targets()
        .items(
            appearances
                .iter()
                .enumerate()
                .map(|(i, &(_, label, icon))| {
                    TabItem::new(("theme-option", i), label)
                        .child(glyph(
                            icon,
                            theme::ICON_PX,
                            if i == selected {
                                theme::rambutan_100()
                            } else {
                                theme::rambutan_400()
                            },
                        ))
                        .child(label)
                }),
        )
        .on_select(move |i, w, cx| {
            let _ = view.update(cx, |s, cx| {
                let choice = appearances[i].0;
                match s.vault.save_appearance(choice) {
                    Ok(()) => {
                        cx.set_global(crate::AppearanceChoice(choice));
                        crate::sync_appearance(w, cx);
                    }
                    Err(e) => s.status = Some((BannerTone::Error, e.message)),
                }
                cx.notify();
            });
        });
        let name = self.selected.as_ref().map(host_title).unwrap_or_default();
        let computer = list_item(
            "settings-host".into(),
            name,
            self.connection_status(),
            icons::MONITOR,
            true,
        );
        let access = if self.has_scope(MobileScope::Prompt) {
            "Can send prompts and replies"
        } else {
            "View paired permissions"
        };
        let sharing = list_item(
            "sharing".into(),
            "Sharing & access",
            access,
            icons::SHIELD_CHECK,
            true,
        )
        .aria_label("Sharing & access");
        pane = pane.child(section("paired-computer", "Computer")).child(
            card(CardVariant::Subtle)
                .p_1()
                .flex()
                .flex_col()
                .child(activate_control(computer, true, cx, |s, w, cx| {
                    s.select(None, w, cx)
                }))
                .child(div().h(px(1.)).mx_2().bg(theme::hairline()))
                .child(activate_control(sharing, true, cx, |s, _, cx| {
                    s.pages.sharing = true;
                    s.reset_list();
                    cx.notify();
                })),
        );
        if self.has_scope(MobileScope::LinkedDrafts) {
            let model = self.workspace.default_model.as_ref();
            let icon = model.map_or(icons::BOT, |m| {
                bruhs_ui::composer::provider_logo_path(m.provider)
            });
            let name = model.map_or("Computer default", |m| m.label.as_str());
            let row = list_item("default-model".into(), "Default model", name, icon, true);
            pane = pane
                .child(section("new-thread-settings", "New threads"))
                .child(card(CardVariant::Subtle).p_1().child(activate_control(
                    row,
                    true,
                    cx,
                    |s, _, cx| {
                        s.pages.picker = Some(Picker::Model {
                            resume_draft: false,
                        });
                        s.reset_list();
                        s.load_models(cx);
                        cx.notify();
                    },
                )));
        }
        pane.child(section("appearance", "Appearance"))
            .child(themes)
    }
}
