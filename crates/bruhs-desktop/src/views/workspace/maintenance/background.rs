//! Scheduling policy for recurring host work. Manual user actions always run immediately.
use super::*;
use std::time::Duration;
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(in crate::views::workspace) enum Profile {
    Performance,
    Balanced,
    BatterySaver,
    #[default]
    Custom,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Policy {
    pub profile: Profile,
    pub locked: bool,
    pub low: bool,
    pub battery: bool,
    pub active_seconds: u32,
    pub idle_seconds: u32,
}
impl Default for Policy {
    fn default() -> Self {
        Self {
            profile: Profile::Custom,
            locked: false,
            low: false,
            battery: false,
            active_seconds: 30,
            idle_seconds: 300,
        }
    }
}
impl Profile {
    fn key(self) -> &'static str {
        match self {
            Self::Balanced => "balanced",
            Self::Performance => "performance",
            Self::BatterySaver => "battery-saver",
            Self::Custom => "custom",
        }
    }
    fn preset(self) -> (u32, u32, Policy) {
        let (git, health, active, idle) = match self {
            Self::Balanced => (30, 300, 30, 300),
            Self::Performance => (15, 60, 30, 120),
            Self::BatterySaver => (0, 900, 60, 600),
            Self::Custom => (0, 0, 30, 300),
        };
        (
            git,
            health,
            Policy {
                profile: self,
                locked: true,
                low: self != Self::Performance,
                battery: self == Self::BatterySaver,
                active_seconds: active,
                idle_seconds: idle,
            },
        )
    }
}
pub(super) use bruhs_desktop::power::Power;
impl Policy {
    fn rules(self) -> bruhs_desktop::power::Rules {
        bruhs_desktop::power::Rules {
            locked: self.locked,
            low: self.low,
            battery: self.battery,
        }
    }
    fn monitors(self) -> bool {
        self.rules().monitors()
    }
    fn pauses(self, power: Option<Power>) -> bool {
        self.rules().pauses(power)
    }
}
impl MaintenancePreferences {
    pub(in crate::views::workspace) fn for_new_install() -> Self {
        let (fetch_seconds, _, activity) = Profile::Balanced.preset();
        Self {
            fetch_seconds,
            activity,
            ..Self::default()
        }
    }
}
impl Workspace {
    pub(in crate::views::workspace) fn background_paused(&self) -> bool {
        self.maintenance
            .prefs
            .activity
            .pauses(self.maintenance.power)
    }
    pub(in crate::views::workspace) fn custom_background(&mut self) {
        self.maintenance.prefs.activity.profile = Profile::Custom;
    }
    pub(in crate::views::workspace) fn monitor_power(&mut self, cx: &mut Context<'_, Self>) {
        self.maintenance.power_timer = None;
        self.maintenance.power = None;
        if !self.maintenance.prefs.activity.monitors() {
            return;
        }
        self.maintenance.power_timer = Some(cx.spawn(async move |this, cx| loop {
            let sample = cx
                .background_executor()
                .spawn(async { bruhs_desktop::power::sample() })
                .await;
            let Ok(interval) = this.update(cx, |this, cx| {
                let was_paused = this.background_paused();
                this.maintenance.power = Some(sample);
                if was_paused && !this.background_paused() && this.health_interval > 0 {
                    this.check_provider_health(cx);
                }
                let policy = this.maintenance.prefs.activity;
                let active = cx.active_window().is_some()
                    || this.threads.iter().any(|t| t.chat.read(cx).is_streaming);
                cx.notify();
                if active {
                    policy.active_seconds
                } else {
                    policy.idle_seconds
                }
            }) else {
                return;
            };
            cx.background_executor()
                .timer(Duration::from_secs(u64::from(interval.clamp(5, 3600))))
                .await;
        }));
    }
    pub(in crate::views::workspace) fn set_background_option(
        &mut self,
        id: &str,
        value: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if id == "background-profile" {
            let profile = match value {
                "balanced" => Profile::Balanced,
                "performance" => Profile::Performance,
                "battery-saver" => Profile::BatterySaver,
                "custom" => Profile::Custom,
                _ => return,
            };
            if profile == Profile::Custom {
                self.custom_background();
            } else {
                let (git, health, policy) = profile.preset();
                self.maintenance.prefs.activity = policy;
                self.maintenance.prefs.fetch_seconds = git;
                self.health_interval = health;
                self.health_interval_input
                    .update(cx, |f, cx| f.set_value(health.to_string(), window, cx));
            }
        } else {
            let Ok(seconds) = value.parse::<u32>() else {
                return;
            };
            self.custom_background();
            match id {
                "background-active" => self.maintenance.prefs.activity.active_seconds = seconds,
                "background-idle" => self.maintenance.prefs.activity.idle_seconds = seconds,
                _ => return,
            }
        }
        self.monitor_power(cx);
        self.schedule_project_refresh(cx);
        self.schedule_health_checks(cx);
        self.persist_and_notify(cx);
    }
    pub(super) fn background_rows(&self, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        let policy = self.maintenance.prefs.activity;
        let status = if self.maintenance.power.is_some() && self.background_paused() {
            "Paused by power policy."
        } else {
            "Sets Git fetch and provider check intervals."
        };
        let mut rows = vec![self.environment_maintenance_row(
            "settings-row-background-profile",
            "Profile",
            status,
            match policy.profile {
                Profile::Balanced => "Balanced",
                Profile::Performance => "Performance",
                Profile::BatterySaver => "Battery saver",
                Profile::Custom => "Custom",
            },
            settings_ui::control_column(self.choice_control(
                "background-profile",
                "Background activity profile",
                policy.profile.key(),
                &[
                    ("balanced", "Balanced"),
                    ("performance", "Performance"),
                    ("battery-saver", "Battery saver"),
                    ("custom", "Custom"),
                ],
                cx,
            )),
        )];
        rows.push(self.fetch_interval_row(cx));
        if policy.profile != Profile::Custom {
            return rows;
        }
        rows.push(self.pause_conditions_row(policy, cx));
        if !policy.monitors() {
            return rows;
        }
        rows.push(self.settings_advanced_button(
            "background-advanced",
            "Advanced background settings",
            cx,
        ));
        if !self.show_settings_advanced("background-advanced") {
            return rows;
        }
        const CADENCE: &[(&str, &str)] = &[
            ("15", "15 seconds"),
            ("30", "30 seconds"),
            ("60", "1 minute"),
            ("120", "2 minutes"),
            ("300", "5 minutes"),
            ("600", "10 minutes"),
        ];
        for (id, label, seconds) in [
            (
                "background-active",
                "Active power check interval",
                policy.active_seconds,
            ),
            (
                "background-idle",
                "Idle power check interval",
                policy.idle_seconds,
            ),
        ] {
            rows.push(self.environment_maintenance_row(
                id,
                label,
                "",
                format!("{seconds} seconds"),
                settings_ui::control_column(self.choice_control(
                    id,
                    label,
                    &seconds.to_string(),
                    CADENCE,
                    cx,
                )),
            ));
        }
        rows
    }

    /// One row for the three power conditions: they share a purpose, so they
    /// share a description instead of repeating it three times.
    fn pause_conditions_row(&self, policy: Policy, cx: &Context<'_, Self>) -> AnyElement {
        const CONDITIONS: [(&str, &str); 3] = [
            ("background-pause-lock", "Locked"),
            ("background-pause-low", "Low power mode"),
            ("background-pause-battery", "On battery"),
        ];
        let enabled = [policy.locked, policy.low, policy.battery];
        let chosen: Vec<&str> = CONDITIONS
            .iter()
            .zip(enabled)
            .filter_map(|(&(_, label), on)| on.then_some(label))
            .collect();
        let workspace = cx.weak_entity();
        let mut boxes = div().flex().flex_col().gap_2();
        for (&(id, label), checked) in CONDITIONS.iter().zip(enabled) {
            let workspace = workspace.clone();
            boxes = boxes.child(
                div()
                    .min_h(px(theme::CONTROL_XS_PX))
                    .flex()
                    .items_center()
                    .child(
                        bruhs_ui::checkbox::Checkbox::new(id)
                            .debug_selector(id)
                            .label(self.ui_language().text(label))
                            .checked(checked)
                            .on_click(move |_, _, cx| {
                                let _ = workspace.update(cx, |this, cx| {
                                    let policy = &mut this.maintenance.prefs.activity;
                                    match id {
                                        "background-pause-lock" => policy.locked = !policy.locked,
                                        "background-pause-low" => policy.low = !policy.low,
                                        _ => policy.battery = !policy.battery,
                                    }
                                    this.monitor_power(cx);
                                    this.persist_and_notify(cx);
                                });
                            }),
                    ),
            );
        }
        self.environment_maintenance_row(
            "settings-row-background-pause",
            "Pause when",
            "",
            if chosen.is_empty() {
                "Never".to_owned()
            } else {
                chosen.join(", ")
            },
            settings_ui::control_column(boxes.into_any_element()),
        )
    }

    fn fetch_interval_row(&self, cx: &Context<'_, Self>) -> AnyElement {
        const PRESETS: &[(&str, &str)] = &[
            ("0", "Off"),
            ("15", "15 seconds"),
            ("30", "30 seconds"),
            ("60", "1 minute"),
            ("300", "5 minutes"),
            ("900", "15 minutes"),
        ];
        let seconds = self.maintenance.prefs.fetch_seconds;
        let current = seconds.to_string();
        let mut options: Vec<DropdownOption> = PRESETS
            .iter()
            .map(|&(value, label)| DropdownOption {
                value: value.into(),
                label: self.ui_language().text(label).into(),
                description: None,
            })
            .collect();
        if !PRESETS.iter().any(|&(value, _)| value == current) {
            options.push(DropdownOption {
                value: current.clone().into(),
                label: fetch_label(seconds),
                description: None,
            });
        }
        self.environment_maintenance_row(
            "desktop-settings-row-fetch-interval",
            "Git fetch interval",
            self.maintenance
                .git_status
                .clone()
                .unwrap_or_else(|| "Applies to open projects.".into()),
            fetch_label(seconds),
            settings_ui::control_column(
                self.settings_options_dropdown(
                    "settings-fetch-interval",
                    "Git fetch interval",
                    &current,
                    options,
                    cx,
                )
                .into_any_element(),
            ),
        )
    }
}

fn fetch_label(seconds: u32) -> String {
    match seconds {
        0 => "Off".into(),
        1 => "1 second".into(),
        s if s % 60 == 0 && s / 60 == 1 => "1 minute".into(),
        s if s % 60 == 0 => format!("{} minutes", s / 60),
        s => format!("{s} seconds"),
    }
}
#[cfg(test)]
mod tests;
