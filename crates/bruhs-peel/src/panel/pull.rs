use super::{appearance, Action, Backend, Context, Event, Panel, Sidebar, Tool};
use crate::chat::PullRequest;
use bruhs_models::logic::branch_pull::{pull_number_copy, pull_state_label};
use peel::{button, column, label, row, spacer, ControlStyle, Rgb, TextStyle, View};
use std::sync::Arc;

const FETCH: &str = "reply-pull";

/// A validated GitHub review address for the desktop reader.
pub struct PullTarget {
    address: Arc<str>,
    number: u64,
}

impl PullTarget {
    pub(super) fn parse(raw: &str) -> Option<Self> {
        let url = url::Url::parse(raw).ok()?;
        if !matches!(url.scheme(), "http" | "https")
            || url.host_str() != Some("github.com")
            || url.port().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return None;
        }
        let mut path = url
            .path()
            .trim_end_matches('/')
            .strip_prefix('/')?
            .split('/');
        if path.next()?.is_empty() || path.next()?.is_empty() || path.next()? != "pull" {
            return None;
        }
        let number = path.next()?.parse::<u64>().ok()?;
        (number > 0 && path.next().is_none()).then(|| Self {
            address: Arc::from(url.as_str().trim_end_matches('/')),
            number,
        })
    }

    /// The validated URL to pass to the desktop pull request reader.
    pub fn address(&self) -> &str {
        &self.address
    }
}

#[derive(Clone)]
pub(crate) enum Change {
    Loaded(Arc<PullTarget>, Arc<Result<PullRequest, String>>),
    External(Arc<PullTarget>),
    Show(Arc<PullTarget>),
}

#[derive(Clone)]
pub(super) struct Review {
    pub(super) linked: bool,
    owner: u64,
    target: Arc<PullTarget>,
    pub(super) tab: String,
    state: &'static str,
    heading: String,
}

impl Review {
    pub(super) fn discovered(owner: u64, pull: &PullRequest) -> Option<Self> {
        let target = PullTarget::parse(&pull.url)?;
        if target.number != pull.number {
            return None;
        }
        let tab = pull_number_copy(pull.number);
        Some(Self {
            owner,
            target: Arc::new(target),
            state: pull_state_label(&pull.state),
            heading: format!("{tab} {}", pull.title),
            tab,
            linked: false,
        })
    }

    pub(super) fn number(&self) -> u64 {
        self.target.number
    }

    pub(super) fn view(&self, width: u16) -> View<Action> {
        let palette = appearance::prose().palette;
        let small = appearance::small_label();
        let lines = self
            .heading
            .split('\n')
            .map(|line| appearance::wrapped_lines(line, f64::from(width.saturating_sub(34)), 9.))
            .fold(0u16, u16::saturating_add);
        let open = button(
            "pull-external",
            "Open on GitHub",
            Action::Panel(Event::Pull(Change::External(self.target.clone()))),
        )
        .control_style(ControlStyle {
            text: small,
            ..Default::default()
        })
        .background(Rgb::from_hex(palette.surface[2]))
        .corner_radius(6)
        .width(132);
        column([
            label("pull-state", self.state)
                .height(18)
                .control_style(ControlStyle {
                    text: TextStyle {
                        size: 12,
                        foreground: Some(Rgb::from_hex(palette.text[5])),
                        ..small
                    },
                    ..Default::default()
                }),
            label("pull-heading", self.heading.as_str())
                .height(lines.clamp(1, 3000) * 20)
                .control_style(ControlStyle {
                    text: TextStyle {
                        size: 14,
                        foreground: Some(Rgb::from_hex(palette.text[1])),
                        ..appearance::theme().body
                    },
                    wrap_label: true,
                    line_height: Some(20.),
                    ..Default::default()
                }),
            row([open, spacer()]).height(32),
        ])
        .gap(12)
        .padding(16)
        .scroll_y_fit("pull-scroll")
        .scroll_label("Pull request")
    }
}

impl Panel {
    fn displayed_review(&self) -> Option<&Review> {
        self.pull.as_ref().or(self.branch.cached.as_ref())
    }

    pub(crate) fn detail_pull(&self) -> Option<(&str, Action)> {
        let review = self.displayed_review()?;
        Some((
            &review.heading,
            Action::Panel(Event::Pull(Change::Show(review.target.clone()))),
        ))
    }

    pub(super) fn forget_pull(&mut self, cx: &mut Context<Action>) {
        cx.cancel(FETCH);
        self.pull = None;
        self.tabs.retain(|tool| *tool != Tool::Pull);
    }
}

impl Sidebar {
    pub(crate) fn visible_pull_target(&self) -> Option<&Arc<PullTarget>> {
        if !self.panel.open || self.panel.active != Tool::Pull {
            return None;
        }
        self.panel
            .pull
            .as_ref()
            .filter(|p| p.owner == self.threads[&self.current].key)
            .map(|p| &p.target)
    }

    pub(super) fn copy_pull(&mut self, link: bool, cx: &mut Context<Action>) {
        let target = self.visible_pull_target();
        match bruhs_models::logic::branch_pull::pull_copy_text(
            self.panel.open && self.panel.active == Tool::Pull,
            target.map(|p| p.number),
            target.map(|p| p.address()),
            link,
        ) {
            Ok(text) if cx.copy_text(&text) => {}
            Ok(_) => self.chat_feedback("Couldn’t copy the pull request.", cx),
            Err(message) => self.chat_feedback(message, cx),
        }
    }

    pub(super) fn discard_stale_pull(&mut self, cx: &mut Context<Action>) {
        if self
            .panel
            .pull
            .as_ref()
            .is_some_and(|p| p.owner != self.threads[&self.current].key)
        {
            self.remove_review(cx);
        }
    }

    pub(super) fn remove_review(&mut self, cx: &mut Context<Action>) {
        self.panel.forget_pull(cx);
        if self.panel.active == Tool::Pull {
            self.panel.active = self.panel.tabs.last().copied().unwrap_or_default();
            if self.panel.open {
                self.hide_panel(cx);
            }
        }
    }

    pub(super) fn open_pull(
        &mut self,
        owner: u64,
        target: PullTarget,
        service: Arc<dyn Backend>,
        cx: &mut Context<Action>,
    ) {
        if let Some(review) = self
            .panel
            .branch
            .cached
            .as_ref()
            .filter(|p| p.owner == owner && p.target.address == target.address)
        {
            let mut review = review.clone();
            review.linked = true;
            cx.cancel(FETCH);
            self.panel.pull = Some(review);
            self.show_tool(Tool::Pull, cx);
            return;
        }
        let target = Arc::new(target);
        let tab = pull_number_copy(target.number);
        self.panel.pull = Some(Review {
            linked: true,
            owner,
            target: target.clone(),
            heading: format!("{tab} Loading pull request…"),
            state: pull_state_label(""),
            tab,
        });
        self.show_tool(Tool::Pull, cx);
        cx.latest(FETCH, move || {
            let result = service.view_pull(&target);
            Action::Panel(Event::Pull(Change::Loaded(target, Arc::new(result))))
        });
    }

    pub(super) fn pull_changed(
        &mut self,
        change: Change,
        service: Arc<dyn Backend>,
        cx: &mut Context<Action>,
    ) {
        if let Change::Show(target) = &change {
            let Some(review) = self.panel.displayed_review().filter(|p| {
                p.owner == self.threads[&self.current].key && Arc::ptr_eq(&p.target, target)
            }) else {
                return;
            };
            self.panel.pull = Some(review.clone());
            if self.details_modal() {
                self.details = None;
            }
            self.show_tool(Tool::Pull, cx);
            return;
        }
        let Some(review) = self.panel.pull.as_mut() else {
            return;
        };
        let owner = review.owner;
        if owner != self.threads[&self.current].key {
            return;
        }
        match change {
            Change::Loaded(target, result) if Arc::ptr_eq(&target, &review.target) => {
                let title = match result.as_ref() {
                    Ok(found) if found.number == target.number => {
                        review.state = pull_state_label(&found.state);
                        &found.title
                    }
                    Ok(_) => "Pull request number changed.",
                    Err(reason) => reason,
                };
                review.heading = format!("{} {title}", review.tab);
            }
            Change::External(target)
                if Arc::ptr_eq(&target, &review.target)
                    && self.panel.open
                    && self.panel.active == Tool::Pull =>
            {
                self.open_external_link(owner, target.address.clone(), service, cx);
            }
            _ => {}
        }
    }
}
