use super::{appearance, icons, Action, Sidebar};
use peel::{
    button, column, label, list_box, row, spacer, Context, ControlStyle, Dialog, Item, Rect, Rows,
    View,
};

mod checkout;
pub(crate) use checkout::Preferences;

#[derive(Clone)]
pub(super) enum Event {
    Checkout(checkout::Command),
    Open,
    Close,
    Activity,
    Measure(u64),
    Measured(String),
    New(u64),
    Visit(u64),
}

#[derive(Default)]
pub(super) struct Activity {
    expanded: bool,
    busy: bool,
    sample: Option<(u64, Option<usize>, String)>,
}

pub(super) struct Card {
    owner: u64,
    parent: Option<u64>,
    children: Rows,
    picker: Option<checkout::Picker>,
}

const CARD_WIDTH: u16 = 280;
const RIGHT: u16 = 16;
const GAP: u16 = 16;
pub(super) const PADDING: u16 = 12;
const TOOLBAR: u16 = 44;
const TOP: u16 = 52;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum ChatWidth {
    #[default]
    Comfortable,
    Wide,
    Full,
}

impl ChatWidth {
    pub(super) fn limit(&self) -> Option<u16> {
        match self {
            Self::Comfortable => Some(super::tokens::TRANSCRIPT_MAX_WIDTH),
            Self::Wide => Some(1152),
            Self::Full => None,
        }
    }
}

#[derive(Default)]
pub(super) struct Layout {
    pub(super) width: ChatWidth,
    pub(super) zoom: Option<f32>,
    pub(super) themes: crate::appearance::choices::Choices,
    pub(super) wrapping: Option<crate::appearance::Wrapping>,
    pub(super) hidden: std::collections::BTreeSet<String>,
    pub(super) inline: bool,
    children: std::collections::HashMap<String, Vec<u64>>,
    pub(super) pictures: crate::snapshot::Pictures,
    pub(super) widgets: crate::snapshot::Widgets,
}

impl Layout {
    pub(super) fn unlink(&mut self, id: &str, thread: &super::Thread) {
        self.hidden.remove(id);
        self.children.remove(id);
        if let Some(siblings) = thread
            .parent
            .as_ref()
            .and_then(|p| self.children.get_mut(p))
        {
            siblings.retain(|&k| k != thread.key);
        }
    }

    pub(super) fn link(&mut self, child: &mut super::Thread, parent: Option<String>) {
        if let Some(parent) = parent {
            self.children
                .entry(parent.clone())
                .or_default()
                .push(child.key);
            child.parent = Some(parent);
        }
    }
}

/// Space under the last message. On the Mac it scrolls with the transcript, so
/// messages pass right above the composer as they pass under the header.
pub(super) const BELOW: u16 = if cfg!(target_os = "macos") { 8 } else { 0 };

/// The transcript and what follows it, 8 points apart. The transcript already
/// ends in [`BELOW`] on the Mac, so the next view touches it there.
pub(super) fn stack_under_transcript(views: Vec<View<Action>>) -> View<Action> {
    if BELOW == 0 {
        return column(views).center_items();
    }
    let mut stack = Vec::with_capacity(views.len() * 2);
    for (at, view) in views.into_iter().enumerate() {
        if at > 1 {
            stack.push(spacer().height(BELOW));
        }
        stack.push(view);
    }
    column(stack).center_items().gap(0)
}

impl Sidebar {
    fn sidebar_docked(&self, bounds: Rect) -> bool {
        self.visible && bounds.width >= bruhs_models::logic::layout::SM_BREAKPOINT
    }

    pub(super) fn transcript_shift(&self, bounds: Rect, margin: u16) -> u16 {
        u16::from(cfg!(target_os = "macos") && margin == 0 && self.sidebar_docked(bounds))
    }

    pub(super) fn pane_width(&self, bounds: Rect) -> f64 {
        let sidebar = if self.sidebar_docked(bounds) {
            super::tokens::SIDEBAR_WIDTH
        } else {
            0
        };
        (bounds.width - f64::from(sidebar + self.panel.docked())).max(0.)
    }

    pub(super) fn details_modal(&self) -> bool {
        self.panel.scripts.open()
            || self.panel.folder_picker_open()
            || self
                .details
                .as_ref()
                .is_some_and(|card| !self.layout.inline || card.picker.is_some())
    }

    pub(super) fn prepare_details(&mut self, bounds: Rect) {
        let inline = self.layout.width.limit().is_some_and(|width| {
            self.pane_width(bounds) >= f64::from(width + 2 * (CARD_WIDTH + RIGHT + GAP))
                && bounds.height >= f64::from(TOOLBAR + 228)
        });
        if self.layout.inline != inline {
            self.layout.inline = inline;
            self.details = None;
        }
        if inline && self.details.is_none() && !self.layout.hidden.contains(&self.current) {
            self.details = Some(self.active_card());
        }
    }

    fn active_card(&self) -> Card {
        let active = &self.threads[&self.current];
        let parent = active
            .parent
            .as_ref()
            .and_then(|id| self.threads.get(id))
            .map(|t| t.key);
        let children = Rows::new(
            self.layout
                .children
                .get(&self.current)
                .into_iter()
                .flatten()
                .filter_map(|&key| {
                    self.threads
                        .get(self.id(key))
                        .map(|t| Item::new(key, t.title.as_str()))
                }),
        )
        .expect("distinct thread keys");
        Card {
            owner: active.key,
            parent,
            children,
            picker: None,
        }
    }

    fn toggle_inline(&mut self, cx: &mut Context<Action>) {
        if self.details.take().is_some() {
            self.layout.hidden.insert(self.current.clone());
            cx.focus("details-toggle");
        } else {
            self.layout.hidden.remove(&self.current);
            self.show_details(cx);
        }
        if let Some(writer) = &mut self.workspace_copy {
            writer.save_details(
                self.threads[&self.current].key,
                &self.current,
                self.details.is_none(),
                cx,
            );
        }
        self.schedule_checkpoint(cx, false);
    }

    fn show_details(&mut self, cx: &mut Context<Action>) {
        let card = self.active_card();
        cx.focus(if card.parent.is_some() {
            "detail-parent"
        } else {
            "detail-new-side-chat"
        });
        self.details = Some(card);
    }

    pub(super) fn details_event(&mut self, event: Event, cx: &mut Context<Action>) {
        match event {
            Event::Checkout(command) => self.checkout_event(command, cx),
            Event::Open if self.layout.inline => self.toggle_inline(cx),
            Event::Close if self.layout.inline => {
                if self.details.is_some() {
                    self.toggle_inline(cx);
                }
            }
            Event::Open => self.show_details(cx),
            Event::Close => {
                self.details = None;
                cx.focus("details-toggle");
            }
            Event::Activity => {
                self.resources.expanded = !self.resources.expanded;
                cx.focus("detail-activity");
            }
            Event::Measure(owner) => {
                let Some(live) = self.live.as_ref() else {
                    return;
                };
                let Some(sample) = live.sampler.clone() else {
                    return;
                };
                let current = &self.threads[&self.current];
                if self.resources.busy
                    || !self.resources.expanded
                    || live.missing_project(current)
                    || self.details.as_ref().is_none_or(|card| card.owner != owner)
                    || current.key != owner
                {
                    return;
                }
                let id = self.current.clone();
                let project = current.project.map(|i| self.projects[i].path.clone());
                if cx.submit("measure-thread-usage", move || {
                    Action::Details(Event::Measured(sample(&id, project.as_deref())))
                }) {
                    self.resources.busy = true;
                    self.resources.sample = Some((owner, current.project, "Measuring…".into()));
                }
            }
            Event::Measured(text) => {
                self.resources.busy = false;
                if let Some((_, _, message)) = &mut self.resources.sample {
                    *message = format!("Last measurement\n{text}");
                }
            }
            Event::New(owner) => {
                if !self
                    .details
                    .as_ref()
                    .is_some_and(|card| card.owner == owner)
                {
                    return;
                }
                let parent = self.current.clone();
                self.start_thread(
                    self.threads[&parent].project,
                    super::ThreadStart::SideChat(parent),
                    cx,
                );
            }
            Event::Visit(key) => {
                if self.details.as_ref().is_some_and(|card| {
                    card.parent == Some(key) || card.children.position(key).is_some()
                }) {
                    self.activate_thread(key, cx);
                }
            }
        }
    }

    pub(super) fn details_dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        if let Some(dialog) = self.script_dialog(bounds) {
            return Some(dialog);
        }
        if let Some(dialog) = self.panel.folder_dialog(bounds) {
            return Some(dialog);
        }
        let card = self.details.as_ref()?;
        if let Some(picker) = &card.picker {
            return Some(picker.dialog(bounds));
        }
        if self.layout.inline {
            return None;
        }
        let (body, height) = self.card_body(card);
        let width = (bounds.width - 2. * f64::from(RIGHT)).clamp(0., f64::from(CARD_WIDTH));
        let y = (bounds.height - f64::from(height) - 8.).clamp(8., f64::from(TOOLBAR + TOP));
        Some(Dialog {
            bounds: Rect {
                x: (bounds.width - width - f64::from(RIGHT)).max(0.),
                y,
                width,
                height: f64::from(height).min((bounds.height - y - 8.).max(0.)),
            },
            body: if f64::from(height) > bounds.height - y - 8. {
                body.scroll_y("detail-scroll", height)
                    .scroll_label("Thread details")
            } else {
                body
            },
            dismiss: Action::Details(Event::Close),
        })
    }

    pub(super) fn conversation_width(&self, pane: f64, gutter: u16) -> u16 {
        use bruhs_models::num::ToIntSaturating;
        let available = pane
            .to_u16_saturating()
            .saturating_sub(2 * (PADDING + gutter));
        self.layout
            .width
            .limit()
            .map_or(available, |limit| available.min(limit))
    }

    fn inline_card(&self) -> Option<&Card> {
        self.details.as_ref().filter(|_| self.layout.inline)
    }

    pub(super) fn transcript_margin(&self, pane: f64) -> u16 {
        use bruhs_models::num::ToIntSaturating;
        if !cfg!(target_os = "macos") {
            return 0;
        }
        let Some(limit) = self.layout.width.limit() else {
            return 0;
        };
        let margin = ((pane - f64::from(limit)).max(0.) / 2.)
            .round()
            .to_u16_saturating();
        if self.inline_card().is_some() {
            margin.saturating_sub(CARD_WIDTH + RIGHT)
        } else {
            margin
        }
    }

    pub(super) fn conversation_layers(
        &self,
        body: View<Action>,
        find: Option<View<Action>>,
        pane_width: f64,
        reading_width: u16,
        pane_review: bool,
        scrolls: bool,
    ) -> (View<Action>, Option<View<Action>>) {
        let (find, pane_find) = if cfg!(target_os = "macos") {
            (None, find)
        } else {
            (find, None)
        };
        let alert = self.alerts.view();
        let top_space_scrolls = cfg!(target_os = "macos") && scrolls && alert.is_none();
        let body = [(find, 0), (self.fork_source(pane_width), 0), (alert, 8)]
            .into_iter()
            .fold(body, |body, (bar, gap)| match bar {
                Some(bar) => column([bar.width(reading_width), body])
                    .center_items()
                    .gap(gap),
                None => body,
            });
        let content = if pane_review {
            body
        } else {
            self.conversation(body, top_space_scrolls)
        };
        (content, pane_find)
    }

    fn conversation(&self, body: View<Action>, top_space_scrolls: bool) -> View<Action> {
        let body = if top_space_scrolls {
            column([body, spacer().height(PADDING)])
                .center_items()
                .gap(0)
        } else {
            column([body]).center_items().padding_xy(0, PADDING)
        };
        let Some(card) = self.inline_card() else {
            return body;
        };
        let (panel, height) = self.card_body(card);
        row([
            spacer().width(CARD_WIDTH + RIGHT),
            body,
            column([spacer().height(TOP), panel.height(height), spacer()])
                .width(CARD_WIDTH)
                .gap(0),
            spacer().width(RIGHT),
        ])
        .gap(0)
    }

    fn card_body(&self, card: &Card) -> (View<Action>, u16) {
        let current = &self.threads[&self.current];
        let prefs = self.appearance.detail_rows;
        let palette = appearance::prose().palette;
        let secondary = peel::TextStyle {
            foreground: Some(peel::Rgb::from_hex(palette.text[3])),
            ..appearance::small_label()
        };
        let mut location = Vec::new();
        if prefs.environment {
            location.push(self.environment(secondary));
        }
        if !cfg!(target_os = "macos") && !self.layout.inline {
            location.push(
                button("details-close", "Close", Action::Details(Event::Close))
                    .width(60)
                    .height(28)
                    .icon(appearance::icon(icons::CLOSE, "").bytes),
            );
        }
        let mut items = Vec::new();
        let mut height = 12;
        if !location.is_empty() {
            items.push(row(location).gap(6).center_items().height(28));
            height += 30;
        }
        if let Some(open) = self.folder_editor_row() {
            items.push(open);
            height += 32;
        }
        if let Some(scripts) = self.script_row() {
            items.push(scripts);
            height += 32;
        }
        self.checkout_rows(card, &mut items, &mut height);
        let base = peel::Rgb::from_hex(palette.surface[2]);
        let surface = appearance::overlay(base, peel::Rgb::from_hex(palette.surface[3]), 10);
        let divider = || {
            column([spacer()
                .height(1)
                .background(appearance::overlay(surface, base, 60))])
            .height(9)
            .padding(4)
        };
        if let Some((title, action)) = self.panel.detail_pull().filter(|_| prefs.branch) {
            items.push(
                button("detail-pull", title, action)
                    .height(30)
                    .control_style(ControlStyle {
                        text: secondary,
                        leading: true,
                        svg: Some(appearance::icon(icons::GIT_PULL_REQUEST, "").bytes),
                        svg_size: Some(14),
                        svg_spacing: 6,
                        accessibility_label: Some(format!("Pull request {title}")),
                        ..Default::default()
                    }),
            );
            height += 30;
        }
        if let Some(key) = card.parent {
            items.push(divider());
            items.push(
                label("detail-lineage", "Lineage")
                    .height(24)
                    .control_style(ControlStyle {
                        text: secondary,
                        ..Default::default()
                    }),
            );
            let title = &self.threads[self.id(key)].title;
            items.push(
                button(
                    "detail-parent",
                    format!("Parent: {title}"),
                    Action::Details(Event::Visit(key)),
                )
                .control_style(ControlStyle {
                    text: appearance::theme().body,
                    leading: true,
                    svg: Some(appearance::icon(icons::MESSAGE_SQUARE, "").bytes),
                    ..Default::default()
                })
                .height(30),
            );
            height += 69;
        }
        items.push(divider());
        let create = button(
            "detail-new-side-chat",
            "New side chat",
            Action::Details(Event::New(card.owner)),
        )
        .height(32);
        if card.children.items().is_empty() {
            items.push(
                row([
                    spacer().width(9),
                    create.control_style(ControlStyle {
                        text: appearance::theme().body,
                        leading: true,
                        svg: Some(appearance::icon(icons::PLUS, "").bytes),
                        svg_size: Some(14),
                        svg_spacing: 6,
                        ..Default::default()
                    }),
                ])
                .gap(0)
                .height(32),
            );
        } else {
            items.push(
                row([
                    label("detail-side-chats", "Side chats").control_style(ControlStyle {
                        text: secondary,
                        ..Default::default()
                    }),
                    create
                        .width(136)
                        .icon(appearance::icon(icons::PLUS, "").bytes),
                ])
                .height(32)
                .center_items(),
            );
            items.push(
                list_box(
                    "detail-children",
                    "Side chats",
                    card.children.clone(),
                    |key| Action::Details(Event::Visit(key)),
                )
                .wrap_navigation(),
            );
            let count = u16::try_from(card.children.items().len().min(8)).expect("bounded");
            height += 32 * count + 2;
        }
        let limit = self.live.as_ref().and_then(|l| l.limit_notice(current));
        if let Some(live) = self
            .live
            .as_ref()
            .filter(|l| l.sampler.is_some() || limit.is_some())
        {
            let expanded = self.resources.expanded;
            items.push(divider());
            items.push(
                button(
                    "detail-activity",
                    "Activity",
                    Action::Details(Event::Activity),
                )
                .control_style(ControlStyle {
                    text: secondary,
                    leading: true,
                    svg_spacing: 7,
                    svg: Some(
                        appearance::icon(
                            if expanded {
                                icons::CHEVRON_DOWN
                            } else {
                                icons::CHEVRON_RIGHT
                            },
                            "",
                        )
                        .bytes,
                    ),
                    ..Default::default()
                })
                .height(28),
            );
            height += 41;
            if expanded {
                if let Some((_, _, message)) =
                    self.resources.sample.as_ref().filter(|(key, project, _)| {
                        *key == current.key && *project == current.project
                    })
                {
                    let lines =
                        u16::try_from(message.lines().count().clamp(1, 4)).expect("bounded");
                    let h = lines * 18 + 6;
                    items.push(
                        label("detail-resource-sample", message.as_str())
                            .control_style(ControlStyle {
                                text: secondary,
                                wrap_label: true,
                                ..Default::default()
                            })
                            .height(h),
                    );
                    height += h + 2;
                }
                if live.sampler.is_some() {
                    items.push(
                        button(
                            "measure-thread-usage",
                            "Measure resource usage",
                            Action::Details(Event::Measure(card.owner)),
                        )
                        .enabled(!self.resources.busy && !live.missing_project(current))
                        .control_style(ControlStyle {
                            text: appearance::theme().body,
                            leading: true,
                            svg: Some(appearance::icon(icons::ACTIVITY, "").bytes),
                            ..Default::default()
                        })
                        .height(30),
                    );
                    height += 32;
                }
                if let Some(text) = limit {
                    let icon = peel::TextStyle {
                        foreground: Some(peel::Rgb::from_hex(palette.text[4])),
                        ..secondary
                    };
                    items.push(limit_row(text, secondary, icon));
                    height += 30;
                }
            }
        }
        let ring = if self.layout.inline {
            appearance::overlay(surface, base, 90)
        } else {
            appearance::overlay(surface, peel::Rgb(255, 255, 255), 15)
        };
        (
            column([column(items)
                .gap(2)
                .padding(6)
                .background(surface)
                .corner_radius(13)])
            .padding(1)
            .background(ring)
            .corner_radius(14),
            height + 45,
        )
    }
}

fn limit_row(text: String, style: peel::TextStyle, icon: peel::TextStyle) -> View<Action> {
    row([
        spacer().width(8),
        label("detail-turn-limit-icon", "")
            .control_style(ControlStyle {
                text: icon,
                svg: Some(appearance::icon(icons::CIRCLE_ALERT, "").bytes),
                ..Default::default()
            })
            .width(14)
            .height(14),
        label("detail-turn-limit", text)
            .control_style(ControlStyle {
                text: style,
                ..Default::default()
            })
            .height(18),
    ])
    .gap(8)
    .center_items()
    .height(28)
}

#[cfg(test)]
mod tests {
    use crate::{snapshot, EpochMs};
    use peel::{Control, Input, Session};

    #[cfg(target_os = "macos")]
    #[test]
    fn inline_details_toolbar_indicates_the_open_card() {
        let mut ui = Session::new(crate::Sidebar::fixture(), 1720., 900.);
        let toggle = ui.node("details-toggle").unwrap().bounds;
        let highlight = peel::Rect {
            x: 1616.,
            y: 8.,
            width: 28.,
            height: 28.,
        };
        assert_eq!(
            (toggle.x, toggle.y, toggle.width, toggle.height),
            (1614., 6., 32., 32.)
        );
        let highlighted = |ui: &Session<crate::Sidebar>| {
            ui.backgrounds().iter().any(|b| {
                b.bounds == highlight
                    && b.radius == 8
                    && b.color != crate::appearance::theme().window
            })
        };
        assert!(highlighted(&ui));
        assert!(ui.input("details-toggle", Input::Activate));
        assert_eq!(ui.node("details-toggle").unwrap().bounds, toggle);
        assert!(!highlighted(&ui));
        assert!(ui.input("details-toggle", Input::Activate));
        assert!(highlighted(&ui));
    }

    #[test]
    fn inline_details_keep_the_composer_and_each_threads_visibility_on_resize() {
        let mut ui = Session::new(crate::Sidebar::fixture(), 1720., 920.);
        let draft = ui.node("draft").unwrap().bounds;
        let reply = ui.node("reply").unwrap().bounds;
        assert!(
            ui.node("detail-new-side-chat").is_some(),
            "wide window should show details by default"
        );
        assert!(ui.dialog_bounds().is_none());
        assert!(ui.node("detail-environment").unwrap().bounds.x > draft.x + draft.width);
        assert!(ui.input("draft", Input::Edit("my draft 🍊".into())));
        assert!(ui.input("details-toggle", Input::Activate));
        assert!(ui.node("detail-new-side-chat").is_none());
        assert_eq!(ui.node("draft").unwrap().bounds, draft);
        let expanded = ui.node("reply").unwrap().bounds;
        assert_eq!(expanded.x + expanded.width / 2., reply.x + reply.width / 2.);
        if cfg!(target_os = "macos") {
            assert_eq!(reply.x + reply.width, 1720. - 296.);
            assert_eq!(expanded.x + expanded.width, 1720.);
        } else {
            assert_eq!(expanded, reply);
        }
        assert!(ui.input("threads", Input::Open(4)));
        assert!(ui.node("detail-new-side-chat").is_some());
        ui.resize(820., 640.);
        assert!(ui.node("detail-new-side-chat").is_none());
        assert!(ui.input("details-toggle", Input::Activate));
        assert!(ui.dialog_bounds().is_some());
        assert!(ui.node("draft").is_none());
        ui.resize(1720., 920.);
        assert!(ui.dialog_bounds().is_none());
        assert!(ui.node("detail-new-side-chat").is_some());
        ui.resize(820., 640.);
        assert!(ui.dialog_bounds().is_none());
        assert!(ui.node("detail-new-side-chat").is_none());
        assert!(ui.input("threads", Input::Open(0)));
        ui.resize(1720., 920.);
        assert!(ui.node("detail-new-side-chat").is_none());
        assert!(
            matches!(&ui.node("draft").unwrap().control, Control::Editor { value,.. } if value=="my draft 🍊")
        );
        assert!(ui.input("details-toggle", Input::Activate));
        assert!(ui.node("detail-new-side-chat").is_some());
        assert!(ui.input("detail-new-side-chat", Input::Activate));
        assert!(ui.node("detail-parent").is_some());
        assert!(ui.input("detail-parent", Input::Activate));
        assert!(ui.node("detail-children").is_some());
    }

    #[test]
    fn inline_details_use_the_saved_chat_width_and_available_gutter() {
        for (preset, limit) in [
            ("comfortable", Some(736.)),
            ("wide", Some(1152.)),
            ("full", None),
        ] {
            let saved = serde_json::json!({
                "threads":[{"id":"a","title":"A","project_name":"","messages":[]}],
                "chat_width":preset
            });
            let model =
                snapshot::decode(&serde_json::to_vec(&saved).unwrap(), EpochMs::now()).unwrap();
            let mut ui = Session::new(model, 2200., 900.);
            assert_eq!(ui.node("detail-environment").is_some(), limit.is_some());
            let draft = ui.node("draft").unwrap().bounds;
            assert_eq!(draft.x + draft.width / 2., (2200. + 248.) / 2.);
            if let Some(limit) = limit {
                let boundary = 248. + limit + 2. * (280. + 16. + 16.);
                ui.resize(boundary - 1., 900.);
                assert!(ui.node("detail-environment").is_none());
                ui.resize(boundary, 271.);
                assert!(ui.node("detail-environment").is_none());
                ui.resize(boundary, 272.);
                let card = ui
                    .backgrounds()
                    .iter()
                    .find(|b| b.bounds.width == 280.)
                    .unwrap();
                assert_eq!(card.bounds.x, boundary - 296.);
                assert_eq!(card.bounds.y, 96.);
                ui.resize(boundary - 248., 900.);
                assert!(ui.node("detail-environment").is_none());
                assert!(ui.input("toggle", Input::Activate));
                assert!(ui.node("detail-environment").is_some());
                assert!(ui.input("toggle", Input::Activate));
                assert!(ui.node("detail-environment").is_none());
            } else {
                assert!(draft.width > 1800.);
                assert!(ui.input("details-toggle", Input::Activate));
                assert!(ui.dialog_bounds().is_some());
            }
        }
    }

    #[test]
    fn side_chat_reads_desktop_links_without_trusting_sessions_or_inventing_missing_parents() {
        let data = serde_json::json!({
            "threads": [
                {"id":"p","title":"Original","project_name":"","messages":[]},
                {"id":"c","title":"A linked chat","project_name":"","messages":[],"session_id":"never-use"},
                {"id":"another","title":"Another","project_name":"","messages":[]},
                {"id":"orphan","title":"Orphan","project_name":"","messages":[]},
                {"id":"else","title":"Unrelated","project_name":"","messages":[]}
            ],
            "thread_origins":{"c":{"side_chat":"p"},"another":{"side_chat":"p"},
                "orphan":{"side_chat":"local-5"},"else":{"handoff":"p"}}
        });
        let model = snapshot::decode(&serde_json::to_vec(&data).unwrap(), EpochMs::now()).unwrap();
        let mut ui = Session::new(model, 1280., 900.);
        assert!(ui.input("details-toggle", Input::Activate));
        assert_eq!(ui.dialog_bounds().unwrap().x, 984.);
        assert_eq!(ui.dialog_bounds().unwrap().y, 96.);
        assert!(!ui.input("draft", Input::Edit("covered".into())));
        let Control::List { rows, .. } = &ui.node("detail-children").unwrap().control else {
            panic!()
        };
        assert_eq!(rows.items().len(), 2);
        assert!(!ui.input("detail-children", Input::Open(4)));
        assert!(ui.input("detail-children", Input::Open(1)));
        assert_eq!(ui.model().current, "c");
        assert!(!ui.input("send", Input::Activate));
        assert!(ui.input("details-toggle", Input::Activate));
        assert_eq!(
            ui.node("detail-parent").unwrap().control.name(),
            "Parent: Original"
        );
        assert!(ui.dismiss_dialog());
        assert_eq!(ui.take_focus(), Some("details-toggle"));
        assert!(ui.input("details-toggle", Input::Activate));
        assert!(ui.input("detail-new-side-chat", Input::Activate));
        assert_eq!(ui.model().current, "local-5");
        assert!(ui.input("details-toggle", Input::Activate));
        assert!(ui.node("detail-children").is_none());
        assert!(ui.node("detail-parent").is_some());
        assert!(ui.input("detail-parent", Input::Activate));
        assert!(ui.input("details-toggle", Input::Activate));
        for (width, height) in [(1280., 900.), (680., 520.), (320., 480.), (340., 250.)] {
            ui.resize(width, height);
            let card = ui.dialog_bounds().unwrap();
            assert!(
                card.x >= 0.
                    && card.y >= 0.
                    && card.x + card.width <= width
                    && card.y + card.height <= height
            );
            for key in ["detail-parent", "detail-new-side-chat", "detail-children"] {
                let control = ui.node(key).unwrap().bounds;
                assert!(
                    control.height >= 24. && control.y + control.height <= height,
                    "{key} at {width}x{height}: {control:?}"
                );
            }
        }
    }
}
