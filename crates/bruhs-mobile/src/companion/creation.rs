//! The desktop New thread picker, limited to sources available to a paired phone.
use super::navigation::icon_button;
use super::render::{activate_control, button, label, section};
use super::tools::glyph;
use super::*;
use bruhs_models::logic::app_link::PromptRepository;
use bruhs_ui::{icons, touch, zoom::px as scaled};

const MARK_PT: f32 = 52.;

pub(super) fn brand_mark(window: &Window, cx: &App) -> Option<Arc<RenderImage>> {
    let renderer = cx.svg_renderer();
    let svg = renderer
        .parse_svg(include_bytes!("../../../bruhs-desktop/assets/bruhs.svg"))
        .ok()?;
    let size = size(px(MARK_PT), px(MARK_PT)).to_device_pixels(window.scale_factor());
    renderer.render_parsed(&svg, SvgSize::ExactSize(size)).ok()
}

#[derive(Default, Clone, PartialEq, Eq)]
pub(super) enum SourceChoice {
    #[default]
    Automatic,
    General,
    Clone(PromptRepository),
    Project(MobileProject),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Picker {
    Project,
    Repository,
    Model { resume_draft: bool },
    Tools,
    Computer,
}

fn field(input: &TextField, name: &'static str, icon: &'static str) -> Div {
    div()
        .flex()
        .items_center()
        .pl(scaled(theme::FIELD_PADDING_X_PX))
        .rounded(scaled(bruhs_ui::button::WEB_BUTTON_RADIUS_PX))
        .bg(theme::fill())
        .border_1()
        .border_color(theme::ring_card())
        .child(glyph(icon, theme::ICON_PX, theme::rambutan_400()))
        .child(
            div().flex_1().min_w_0().child(
                input
                    .element(name, false)
                    .bg(transparent_black())
                    .border_0()
                    .min_h(px(theme::TOUCH_TARGET_PT)),
            ),
        )
}

impl Companion {
    pub(super) fn begin_creation(&mut self, w: &mut Window, cx: &mut Context<'_, Self>) {
        w.blur(cx);
        self.inbox.choosing_project = false;
        self.removal = None;
        self.access = false;
        self.creating = true;
        self.speech.cancel();
        self.draft.set_value("", w, cx);
        self.draft.set_placeholder("Ask anything", w, cx);
        self.source = SourceChoice::Automatic;
        self.new_model = self.workspace.default_model.clone();
        self.status = None;
        self.repository.set_value("", w, cx);
        self.project_search.set_value("", w, cx);
        self.pages = Default::default();
        self.load_page(cx);
        cx.notify();
    }

    fn source_row(
        &self,
        source: Option<SourceChoice>,
        name: String,
        icon: &'static str,
        cx: &Context<'_, Self>,
    ) -> bruhs_ui::button::Control {
        let selected = match &source {
            Some(source) => &self.source == source,
            None => matches!(self.source, SourceChoice::Clone(_)),
        };
        let id = match &source {
            Some(SourceChoice::Project(p)) => p.id.to_string(),
            None => "clone".into(),
            _ => "no-project".into(),
        };
        let control =
            bruhs_ui::touch::choice_row(SharedString::from(id), &name, "", Some(icon), selected);
        activate_control(control, true, cx, move |s, w, cx| {
            s.project_search.set_value("", w, cx);
            s.status = None;
            if let Some(source) = &source {
                s.source = source.clone();
                s.pages.picker = None;
                w.blur(cx);
            } else {
                s.picker(Picker::Repository, w, cx);
            }
            cx.notify();
        })
    }

    fn project_picker(&self, mut pane: Div, cx: &Context<'_, Self>) -> Div {
        let search = self.project_search.value(cx).trim().to_lowercase();
        let clone = self.pages.picker == Some(Picker::Repository);
        let mut input = if clone {
            field(&self.repository, "GitHub repository", icons::GITHUB)
        } else {
            field(&self.project_search, "Search projects", icons::SEARCH)
        };
        if clone || !search.is_empty() {
            input = input.child(activate_control(
                icon_button(
                    "clear-project",
                    if clone {
                        "Cancel clone"
                    } else {
                        "Clear project search"
                    },
                    icons::CLOSE,
                    WebButtonVariant::Ghost,
                    true,
                ),
                true,
                cx,
                move |s, w, cx| {
                    if clone {
                        s.pages.picker = Some(Picker::Project);
                    }
                    s.project_search.set_value("", w, cx);
                    w.blur(cx);
                    cx.notify();
                },
            ));
        }
        pane = pane.child(input);
        if clone {
            let raw = self.repository.value(cx);
            pane = pane.child(button(
                "Use repository",
                true,
                PromptRepository::parse(&raw).is_some(),
                cx,
                |s, w, cx| {
                    let Some(repository) = PromptRepository::parse(&s.repository.value(cx)) else {
                        return;
                    };
                    s.source = SourceChoice::Clone(repository);
                    w.blur(cx);
                    s.pages.picker = None;
                    cx.notify();
                },
            ));
            if !raw.trim().is_empty() && PromptRepository::parse(&raw).is_none() {
                pane = pane.child(
                    div()
                        .text_size(scaled(theme::APP_UI_TEXT_SIZE_PX))
                        .text_color(theme::lychee_300())
                        .child(label(
                            "repo-error",
                            "Enter a GitHub URL or owner/repository.",
                        )),
                );
            }
        }
        if search.is_empty() {
            pane = pane.child(section("sources", "Sources")).child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(self.source_row(
                        Some(SourceChoice::General),
                        "No project".into(),
                        icons::MESSAGE_SQUARE,
                        cx,
                    ))
                    .child(self.source_row(
                        None,
                        "Clone repository…".into(),
                        icons::GIT_BRANCH,
                        cx,
                    )),
            );
        }
        pane = pane.child(section("desktop-projects", "Projects"));
        let hint = |message| {
            div()
                .text_color(theme::rambutan_400())
                .text_size(scaled(theme::APP_UI_TEXT_SIZE_PX))
                .line_height(relative(1.5))
                .child(label("project-hint", message))
        };
        if !self.has_scope(MobileScope::LinkedDrafts) {
            return pane.child(hint(
                "Pair again with Create threads and open linked drafts enabled.",
            ));
        }
        match &self.pages.projects {
            None => pane.child(hint("Loading projects…")),
            Some(Err(_)) => pane
                .child(hint(
                    "Projects unavailable. Check your connection and desktop version.",
                ))
                .child(button("Retry", false, true, cx, |s, _, cx| {
                    s.pages.projects = None;
                    s.load_page(cx);
                    cx.notify();
                })),
            Some(Ok(rows)) if rows.is_empty() => {
                pane.child(hint("Open a project on your computer to see it here."))
            }
            Some(Ok(rows)) => {
                let mut list = div().flex().flex_col().gap_1();
                let mut found = false;
                for project in rows.iter().filter(|p| {
                    search
                        .split_whitespace()
                        .all(|word| p.name.to_lowercase().contains(word))
                }) {
                    let name = if rows
                        .iter()
                        .any(|p| p.id != project.id && p.name == project.name)
                    {
                        format!("{} · {}", project.name, &project.id.to_string()[..6])
                    } else {
                        project.name.clone()
                    };
                    list = list.child(self.source_row(
                        Some(SourceChoice::Project(project.clone())),
                        name,
                        icons::FOLDER,
                        cx,
                    ));
                    found = true;
                }
                if found {
                    pane.child(list)
                } else {
                    pane.child(hint("No matching projects."))
                }
            }
        }
    }

    fn picker(&mut self, picker: Picker, w: &mut Window, cx: &mut Context<'_, Self>) {
        w.blur(cx);
        self.speech.cancel();
        self.pages.picker = Some(picker);
        if matches!(picker, Picker::Model { .. }) {
            self.load_models(cx);
        }
        if picker == Picker::Repository {
            self.repository.focus(w, cx);
        }
        self.project_search.set_value("", w, cx);
        self.status = None;
        cx.notify();
    }

    pub(super) fn creation_header(&self, cx: &Context<'_, Self>) -> Div {
        let bar = div()
            .w_full()
            .max_w(px(760.))
            .mx_auto()
            .px(px(16.))
            .py_1()
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .child(activate_control(
                touch::round_button(
                    "back",
                    "Back",
                    icons::CHEVRON_LEFT,
                    WebButtonVariant::Ghost,
                    true,
                )
                .bg(theme::longan_900())
                .border_color(theme::ring_card()),
                true,
                cx,
                Self::back,
            ));
        if let Some(picker) = self.pages.picker {
            let title = match picker {
                Picker::Model { .. } => "Choose model",
                Picker::Project => "Choose a project",
                Picker::Repository => "Clone repository",
                Picker::Tools => "Add to thread",
                Picker::Computer => "Computer",
            };
            return bar.child(super::navigation::mobile_title(title).flex_1().min_w_0());
        }
        let name = self
            .selected
            .as_ref()
            .map(super::navigation::host_title)
            .unwrap_or_default();
        let computer = web_button(
            "computer",
            WebButtonVariant::Ghost,
            WebButtonSize::Default,
            ButtonState::Enabled,
        )
        .aria_label(format!("Computer, {name}"))
        .min_h(px(theme::TOUCH_TARGET_PT))
        .min_w_0()
        .max_w(relative(0.58))
        .rounded_full()
        .bg(theme::longan_900())
        .border_color(theme::ring_card())
        .child(glyph(icons::MONITOR, 18., theme::rambutan_300()))
        .child(div().min_w_0().truncate().child(name.to_owned()))
        .child(glyph(icons::CHEVRON_DOWN, 14., theme::rambutan_400()));
        let project = touch::round_button(
            "pick-project",
            "Choose a project",
            icons::FOLDER,
            WebButtonVariant::Ghost,
            true,
        )
        .bg(theme::longan_900())
        .border_color(theme::ring_card());
        bar.child(div().flex_1().min_w_0())
            .child(activate_control(computer, true, cx, |s, w, cx| {
                s.picker(Picker::Computer, w, cx)
            }))
            .child(activate_control(project, true, cx, |s, w, cx| {
                s.picker(Picker::Project, w, cx)
            }))
    }

    pub(super) fn creation_page(&self, mut pane: Div, cx: &Context<'_, Self>) -> Div {
        match self.pages.picker {
            Some(Picker::Project | Picker::Repository) => return self.project_picker(pane, cx),
            Some(Picker::Model { .. }) => return self.model_picker(pane, cx),
            Some(Picker::Computer) => {
                let name = self
                    .selected
                    .as_ref()
                    .map(super::navigation::host_title)
                    .unwrap_or_default();
                pane = pane
                    .child(section("host-heading", "Current computer"))
                    .child(label("name", name.to_owned()));
                if !self.draft.value(cx).is_empty() {
                    pane = pane.child(super::pages::muted(
                        "Switching computers discards this unsent message.",
                    ));
                }
                return pane.child(button("Switch computer", false, true, cx, |s, w, cx| {
                    s.select(None, w, cx)
                }));
            }
            Some(Picker::Tools) => {
                return pane
                    .child(button("Add text file", false, true, cx, |s, w, cx| {
                        s.back(w, cx);
                        s.attach_text(cx);
                    }))
                    .child(button(
                        "Create empty thread",
                        false,
                        self.allowed(MobileScope::LinkedDrafts)
                            && self.source != SourceChoice::Automatic
                            && self.draft.value(cx).trim().is_empty(),
                        cx,
                        |s, w, cx| s.start_thread(None, w, cx),
                    ));
            }
            None => {}
        }
        let (project, branch) = match &self.source {
            SourceChoice::Project(p) => (
                p.name.clone(),
                p.branch.as_deref().filter(|b| !b.is_empty()),
            ),
            SourceChoice::Clone(repo) => (repo.slug(), None),
            SourceChoice::Automatic => ("Loading projects…".to_owned(), None),
            SourceChoice::General => ("No project".to_owned(), None),
        };
        let tint = theme::rambutan_400();
        let source = web_button(
            "hero-project",
            WebButtonVariant::Ghost,
            WebButtonSize::Default,
            ButtonState::Enabled,
        )
        .aria_label(format!("Change project, {project}"))
        .min_h(px(theme::TOUCH_TARGET_PT))
        .max_w_full()
        .min_w_0()
        .text_size(scaled(14.))
        .text_color(tint)
        .gap_2()
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_color(theme::rambutan_300())
                .child(project),
        )
        .when_some(branch, |el, branch| {
            el.child(glyph(icons::GIT_BRANCH, theme::ICON_PX, tint))
                .child(div().min_w_0().truncate().child(branch.to_owned()))
        })
        .child(glyph(icons::CHEVRON_DOWN, 14., tint));
        pane.child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .items_center()
                .when_some(self.brand_mark.clone(), |hero, image| {
                    hero.child(img(image).size(px(MARK_PT)).mb(px(16.)))
                })
                .child(
                    div()
                        .font_family(theme::FontFace::Heading)
                        .text_size(scaled(23.).min(px(32.)))
                        .font_weight(FontWeight::MEDIUM)
                        .text_center()
                        .line_height(relative(1.3))
                        .child(label("hero-heading", "What should we build?")),
                )
                .child(activate_control(source, true, cx, |s, w, cx| {
                    s.picker(Picker::Project, w, cx)
                })),
        )
    }

    pub(super) fn creation_composer(&self, window: &Window, cx: &Context<'_, Self>) -> Div {
        let focused = self.draft.focus_handle(cx).is_focused(window);
        let empty = self.draft.value(cx).is_empty();
        let compact =
            !focused && empty && bruhs_ui::zoom::css_px(window.viewport_size().width) >= 330.;
        let name = self
            .new_model
            .as_ref()
            .map_or("Computer default", |m| m.label.as_str());
        let provider = self.new_model.as_ref().map_or(icons::BOT, |m| {
            bruhs_ui::composer::provider_logo_path(m.provider)
        });
        let add = activate_control(
            touch::round_button(
                "attach",
                "Add to thread",
                icons::PLUS,
                WebButtonVariant::Ghost,
                true,
            )
            .bg(theme::fill()),
            true,
            cx,
            |s, w, cx| s.picker(Picker::Tools, w, cx),
        );
        let footer = div()
            .flex()
            .flex_col()
            .px(px(if compact { 16. } else { 10. }))
            .when(!self.has_scope(MobileScope::Prompt), |el| {
                el.child(super::pages::muted(
                    "Enable Send prompts and replies when pairing to send messages.",
                ))
            });
        let label = format!("Choose model, {name}");
        let model = if compact {
            touch::round_button("new-model", label, provider, WebButtonVariant::Ghost, true)
        } else {
            touch::model_button(
                "new-model",
                label,
                if self.new_model.is_none() {
                    "Default"
                } else {
                    name
                },
                provider,
                false,
            )
        };
        let model = activate_control(model, true, cx, move |s, w, cx| {
            s.picker(
                Picker::Model {
                    resume_draft: focused,
                },
                w,
                cx,
            )
        });
        let field = self.composer_field("Ask anything", compact);
        if compact {
            return footer.child(touch::compact_composer(
                field,
                add,
                model,
                self.dictate_button(cx),
            ));
        }
        let enabled = self.can_send_now()
            && self.allowed(MobileScope::LinkedDrafts)
            && self.source != SourceChoice::Automatic
            && !self.draft.value(cx).trim().is_empty();
        let send = touch::round_button(
            "initial-send",
            "Send",
            icons::ARROW_UP,
            WebButtonVariant::Primary,
            enabled,
        );
        let send = activate_control(send, enabled, cx, |s, w, cx| {
            let text = s.draft.value(cx).trim().to_owned();
            if text.is_empty() || text.len() > RESPONSE_BYTES || text.starts_with('/') {
                s.status = Some((
                    BannerTone::Error,
                    "Send plain text up to 32 KiB. Use the computer for slash commands.".into(),
                ));
                cx.notify();
                return;
            }
            s.start_thread(Some(text), w, cx);
        });
        let trailing = if focused && empty {
            activate_control(
                touch::round_button(
                    "hide-keyboard",
                    "Dismiss keyboard",
                    icons::CHEVRON_DOWN,
                    WebButtonVariant::Ghost,
                    true,
                )
                .bg(theme::fill()),
                true,
                cx,
                |_, w, cx| w.blur(cx),
            )
        } else {
            send
        };
        footer.child(touch::composer_surface(
            focused,
            field,
            add,
            model,
            None,
            self.dictate_button(cx),
            trailing,
        ))
    }

    fn start_thread(&mut self, first: Option<String>, w: &mut Window, cx: &mut Context<'_, Self>) {
        if !self.allowed(MobileScope::LinkedDrafts) || (first.is_some() && !self.can_send_now()) {
            return;
        }
        let repository = match &self.source {
            SourceChoice::Automatic => return,
            SourceChoice::Clone(repository) => Some(repository.clone()),
            _ => None,
        };
        w.blur(cx);
        self.speech.cancel();
        let mut link = links::Linked::new_thread(
            repository,
            self.new_model.as_ref().map(|m| m.provider),
            self.new_model
                .as_ref()
                .map(|m| m.id.clone())
                .filter(|id| !id.is_empty()),
        );
        link.first_message = first;
        if let SourceChoice::Project(project) = &self.source {
            link.project = Some(project.clone());
        }
        let target = link.target();
        self.pages.picker = None;
        self.linked = Some(link);
        self.creating = false;
        self.catalog_at = None;
        self.status = None;
        self.send(MobileAction::OpenLinkedDraft { target }, cx);
    }
}
