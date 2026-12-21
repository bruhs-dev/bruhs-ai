use super::{workspace_components, workspace_parts::Components, Sidebar};
use std::sync::LazyLock;

static DEFAULTS: LazyLock<[Components; 4]> = LazyLock::new(workspace_components::variants);

impl Sidebar {
    pub(crate) fn components(&self, compact: bool, active: bool) -> &Components {
        let index = usize::from(compact) * 2 + usize::from(active);
        #[cfg(feature = "live-components")]
        if let Some(views) = self.preview_components.as_deref() {
            return &views[index];
        }
        &DEFAULTS[index]
    }
}

#[cfg(any(
    feature = "test-support",
    all(feature = "live-components", debug_assertions)
))]
pub(crate) mod codec;

#[cfg(any(
    feature = "test-support",
    all(feature = "live-components", debug_assertions)
))]
impl Sidebar {
    pub(super) fn install_components(&mut self, line: &str) -> bool {
        let Some(table) = codec::parse(line) else {
            return false;
        };
        self.preview_components = Some(table);
        true
    }
}

#[cfg(all(feature = "live-components", debug_assertions))]
impl Sidebar {
    pub(super) fn start_component_updates(&self, cx: &mut crate::Context<crate::Action>) {
        if self.live.is_some() && std::env::var("BRUHS_PEEL_LIVE_COMPONENTS").as_deref() == Ok("1")
        {
            Self::read_component(cx);
        }
    }

    fn read_component(cx: &mut crate::Context<crate::Action>) {
        use std::io::{BufRead, Read};
        cx.latest("workspace-components", || {
            let mut line = String::new();
            let result = std::io::stdin().lock().take(8193).read_line(&mut line);
            crate::Action::ComponentUpdate(match result {
                Ok(1..=8192) if line.ends_with('\n') => Some(line),
                _ => None,
            })
        });
    }

    pub(super) fn component_update(&mut self, line: &str, cx: &mut crate::Context<crate::Action>) {
        if self.install_components(line.trim_end_matches(['\r', '\n'])) {
            eprintln!("Applied Peel workspace components.");
        } else {
            eprintln!("Invalid Peel workspace components. Keeping the previous view.");
        }
        self.start_component_updates(cx);
    }
}
