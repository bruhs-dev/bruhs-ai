use crate::{appearance, Action};
use bruhs_models::agent::{AgentProvider, PermissionMode};
use peel::{button, ControlStyle, TextStyle, View};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Access {
    mode: PermissionMode,
    #[serde(default)]
    plan_return: PermissionMode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Choice {
    Plan(bool),
    Mode(PermissionMode),
}

pub(crate) const MODES: [PermissionMode; 3] = [
    PermissionMode::Default,
    PermissionMode::AcceptEdits,
    PermissionMode::BypassPermissions,
];

impl Access {
    pub fn from_mode(mode: PermissionMode) -> Self {
        Self {
            mode,
            plan_return: PermissionMode::Default,
        }
        .sanitized()
    }

    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn mode(self) -> PermissionMode {
        self.mode
    }

    pub fn plan(self) -> bool {
        self.mode == PermissionMode::Plan
    }

    pub fn chosen(self) -> PermissionMode {
        if self.plan() {
            self.plan_return
        } else {
            self.mode
        }
    }

    pub fn apply(&mut self, choice: Choice) -> bool {
        let before = *self;
        match choice {
            Choice::Plan(true) if !self.plan() => {
                self.plan_return = self.mode;
                self.mode = PermissionMode::Plan;
            }
            Choice::Plan(false) if self.plan() => self.mode = self.plan_return,
            Choice::Mode(mode) if MODES.contains(&mode) => {
                self.plan_return = mode;
                if !self.plan() {
                    self.mode = mode;
                }
            }
            Choice::Plan(_) | Choice::Mode(_) => {}
        }
        *self != before
    }

    pub fn sanitized(self) -> Self {
        let safe = |mode| {
            if MODES.contains(&mode) {
                mode
            } else {
                PermissionMode::Default
            }
        };
        Self {
            mode: if self.plan() {
                self.mode
            } else {
                safe(self.mode)
            },
            plan_return: safe(self.plan_return),
        }
    }

    pub fn selected(self, choice: Choice) -> bool {
        match choice {
            Choice::Plan(plan) => plan == self.plan(),
            Choice::Mode(mode) => mode == self.chosen(),
        }
    }

    pub fn notice(self, provider: AgentProvider) -> &'static str {
        match (self.mode, provider) {
            (mode, AgentProvider::Antigravity) if mode != PermissionMode::BypassPermissions => {
                "Needs Full access"
            }
            (PermissionMode::Plan, _) => "Plan mode",
            (PermissionMode::AcceptEdits, _) => "Accept edits",
            (PermissionMode::BypassPermissions, _) => "Full access",
            (PermissionMode::Default, AgentProvider::Claude) => "Default permissions",
            (PermissionMode::Default, _) => "Read only",
        }
    }

    pub fn chip(self, height: u16) -> Option<(View<Action>, u16)> {
        let (title, icon, tip, (ink, fill)) = match (self.plan(), self.mode) {
            (true, _) => (
                "Plan",
                bruhs_ui::icons::CLIPBOARD_LIST,
                "Plan mode is active. Change mode or access",
                tones(0xa1cbff, 0x214d7c, 0x3a7fcb, 15),
            ),
            (false, PermissionMode::BypassPermissions) => (
                "Full access",
                bruhs_ui::icons::ALERT_TRIANGLE,
                "Full access is active. Change mode or access",
                tones(bruhs_ui::tokens::LYCHEE_300_DARK, 0x8f2930, 0xdf3f37, 15),
            ),
            (false, PermissionMode::AcceptEdits) => (
                "Accept edits",
                bruhs_ui::icons::CHECK,
                "Accept edits is active. Change mode or access",
                {
                    let text = appearance::prose().palette.text;
                    (
                        peel::Rgb::from_hex(text[1]),
                        appearance::overlay(
                            appearance::composer().fill,
                            peel::Rgb::from_hex(text[0]),
                            8,
                        ),
                    )
                },
            ),
            _ => return None,
        };
        let chip_height = height.min(24);
        let width = 8 * u16::try_from(title.chars().count()).expect("short title") + 12 + 4 + 16;
        Some((
            button("access-mode", title, super::open(false))
                .width(width)
                .height(chip_height)
                .background(fill)
                .corner_radius(4)
                .control_style(ControlStyle {
                    text: TextStyle {
                        foreground: Some(ink),
                        ..appearance::small_action()
                    },
                    svg: Some(appearance::icon(icon, "").bytes),
                    svg_size: Some(12),
                    accessibility_label: Some(tip.into()),
                    ..Default::default()
                }),
            width,
        ))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Applied {
    ReturnMode,
    EveryThread,
}

impl crate::chat::Live {
    pub(crate) fn access_for(&self, thread: &crate::Thread) -> Access {
        thread.access_override.unwrap_or(self.access)
    }

    fn choose_access(&mut self, own: &mut Option<Access>, choice: Choice) -> Option<Applied> {
        let mut access = own.unwrap_or(self.access);
        let mode = access.mode();
        let adopt = !access.plan() && matches!(choice, Choice::Mode(m) if MODES.contains(&m));
        if !access.apply(choice) && !adopt {
            return None;
        }
        if access.mode() == mode && !adopt {
            match own {
                Some(saved) => *saved = access,
                None => self.access = access,
            }
            return Some(Applied::ReturnMode);
        }
        self.access = access;
        *own = None;
        Some(Applied::EveryThread)
    }
}

impl crate::Sidebar {
    pub(crate) fn choose_access(&mut self, choice: Choice) -> Option<Applied> {
        let live = self.live.as_mut()?;
        let thread = self.threads.get_mut(&self.current)?;
        let applied = live.choose_access(&mut thread.access_override, choice)?;
        if applied == Applied::EveryThread {
            for thread in self.threads.values_mut() {
                thread.access_override = None;
            }
        }
        Some(applied)
    }
}

fn tones(dark: u32, light: u32, surface: u32, percent: u8) -> (peel::Rgb, peel::Rgb) {
    let ink = peel::Rgb::from_hex(if appearance::theme().dark {
        dark
    } else {
        light
    });
    (
        ink,
        appearance::overlay(
            appearance::composer().fill,
            peel::Rgb::from_hex(surface),
            percent,
        ),
    )
}

impl Choice {
    pub fn label(self) -> &'static str {
        match self {
            Self::Plan(true) => "Plan",
            Self::Plan(false) => "Build",
            Self::Mode(mode) => mode.label(),
        }
    }

    pub fn group(self) -> &'static str {
        match self {
            Self::Plan(_) => "Mode",
            Self::Mode(_) => "Access",
        }
    }

    pub fn all() -> impl Iterator<Item = Self> {
        [Self::Plan(false), Self::Plan(true)]
            .into_iter()
            .chain(MODES.into_iter().map(Self::Mode))
    }
}
