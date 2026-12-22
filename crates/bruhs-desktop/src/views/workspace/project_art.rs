//! Small, portable project artwork shared by Settings, project selection and sidebar folders.
use super::*;
use bruhs_models::base64::STANDARD;
use std::{
    io,
    path::Path,
    sync::{Arc, OnceLock},
};
#[path = "../../project_icon.rs"]
mod project_icon;

#[derive(Clone)]
pub(super) enum ProjectMark {
    Folder,
    Monogram(SharedString),
    Emoji(SharedString),
    Raster(Arc<gpui::Image>),
}

impl ProjectMark {
    pub(super) fn render(&self, size: f32) -> AnyElement {
        match self {
            Self::Folder => svg()
                .path(assets::FOLDER_ICON_PATH)
                .size(px(size))
                .text_color(theme::rambutan_500())
                .flex_none()
                .into_any_element(),
            Self::Monogram(text) | Self::Emoji(text) => div()
                .size(px(size))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .line_height(px(size))
                .when(matches!(self, Self::Monogram(_)), |el| {
                    el.rounded(px(size * 0.22))
                        .bg(theme::longan_700())
                        .text_color(theme::rambutan_100())
                        .text_size(px(size * 0.56))
                })
                .when(matches!(self, Self::Emoji(_)), |el| {
                    el.text_size(px(size * 0.88))
                })
                .child(text.clone())
                .into_any_element(),
            Self::Raster(image) => gpui::img(image.clone())
                .size(px(size))
                .flex_none()
                .object_fit(gpui::ObjectFit::Contain)
                .into_any_element(),
        }
    }
}

fn discover_project_mark(root: &Path) -> Option<ProjectMark> {
    bruhs_core::files::project_icon_png(root).map(|bytes| {
        ProjectMark::Raster(Arc::new(gpui::Image::from_bytes(
            gpui::ImageFormat::Png,
            bytes,
        )))
    })
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Artwork {
    Emoji(String),
    Png {
        data: String,
        #[serde(skip)]
        image: OnceLock<Option<Arc<gpui::Image>>>,
    },
}
impl PartialEq for Artwork {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Emoji(a), Self::Emoji(b)) => a == b,
            (Self::Png { data: a, .. }, Self::Png { data: b, .. }) => a == b,
            _ => false,
        }
    }
}
impl Eq for Artwork {}
impl Artwork {
    fn from_file(path: &Path) -> io::Result<Self> {
        Ok(Self::Png {
            data: STANDARD.encode(project_icon::thumbnail(path)?),
            image: Default::default(),
        })
    }
    fn mark(&self) -> Option<ProjectMark> {
        match self {
            Self::Emoji(text) => Some(ProjectMark::Emoji(text.clone().into())),
            Self::Png { data, image } => {
                let picture = image.get_or_init(|| {
                    if data.len() > 100_000 {
                        return None;
                    }
                    Some(Arc::new(gpui::Image::from_bytes(
                        gpui::ImageFormat::Png,
                        STANDARD.decode(data).ok()?,
                    )))
                });
                picture.clone().map(ProjectMark::Raster)
            }
        }
    }
}
impl Workspace {
    pub(super) fn project_mark(
        &self,
        scope: &str,
        name: &str,
        cx: &Context<'_, Self>,
    ) -> ProjectMark {
        if let Some(mark) = self
            .project_defaults
            .get(scope)
            .and_then(|p| p.artwork.as_ref())
            .and_then(Artwork::mark)
        {
            return mark;
        }
        if Path::new(scope).is_absolute() {
            let mut marks = self.discovered_project_marks.borrow_mut();
            match marks.get(scope) {
                Some(Some(mark)) => return mark.clone(),
                Some(None) => {}
                None => {
                    let scope = scope.to_owned();
                    marks.insert(scope.clone(), None);
                    cx.spawn(async move |this, cx| {
                        let root = PathBuf::from(&scope);
                        let mark = cx
                            .background_spawn(async move { discover_project_mark(&root) })
                            .await;
                        if let Some(mark) = mark {
                            let _ = this.update(cx, |this, cx| {
                                this.discovered_project_marks
                                    .get_mut()
                                    .insert(scope, Some(mark));
                                cx.notify();
                            });
                        }
                    })
                    .detach();
                }
            }
        }
        if scope.is_empty() && name.is_empty() {
            return ProjectMark::Folder;
        }
        let path = scope
            .strip_prefix("linked:")
            .and_then(|rest| rest.split_once(':'))
            .map_or(scope, |(_, path)| path);
        ProjectMark::Monogram(bruhs_models::logic::text::project_initials(path, name).into())
    }

    pub(super) fn project_icon(
        &self,
        scope: &str,
        size: f32,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let name = self.project_list.title(scope).unwrap_or_default();
        self.project_mark(scope, name, cx).render(size)
    }
    fn save_project_icon(
        &mut self,
        scope: String,
        art: Option<Artwork>,
        cx: &mut Context<'_, Self>,
    ) {
        if scope.is_empty() {
            return;
        }
        let prefs = self.project_defaults.entry(scope.clone()).or_default();
        prefs.artwork = art;
        if *prefs == project_defaults::ProjectDefaults::default() {
            self.project_defaults.remove(&scope);
        }
        self.action_editor.art_error = None;
        self.action_editor.art_open = false;
        self.persist_and_notify(cx);
    }
    fn pick_art_image(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let scope = self.settings_project_scope.clone();
        let choice = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose project icon".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let path = match choice.await {
                Ok(Ok(Some(mut paths))) => paths.pop(),
                _ => None,
            };
            let Some(path) = path else {
                return;
            };
            let result = cx
                .background_spawn(async move { Artwork::from_file(&path) })
                .await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(art) => this.save_project_icon(scope, Some(art), cx),
                Err(error) => {
                    this.action_editor.art_error = Some(error.to_string());
                    cx.notify();
                }
            });
        })
        .detach();
    }
    pub(super) fn project_art_row(&self, cx: &Context<'_, Self>) -> AnyElement {
        let button = |id: &'static str, text: &'static str| {
            web_button(
                id,
                WebButtonVariant::Outline,
                WebButtonSize::Small,
                ButtonState::Enabled,
            )
            .aria_label(text)
            .child(text)
        };
        let scope = &self.settings_project_scope;
        let mut controls = div().flex().flex_col().min_w_0().gap_2().child(
            div()
                .flex()
                .items_center()
                .justify_end()
                .flex_wrap()
                .gap_2()
                .child(self.project_icon(scope, 24., cx))
                .child(on_press_view(
                    button("choose-project-emoji", "Choose icon"),
                    cx,
                    |this, window, cx| {
                        this.action_editor.art_open = !this.action_editor.art_open;
                        this.action_editor.art_error = None;
                        if this.action_editor.art_open {
                            this.action_editor.art_input.update(cx, |f, cx| {
                                f.set_value("", window, cx);
                                f.focus(window, cx);
                            });
                        }
                        cx.notify();
                    },
                )),
        );
        if self.action_editor.art_open {
            let image_actions = div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(on_press_view(
                    button("choose-project-image", "Choose image"),
                    cx,
                    |this, window, cx| this.pick_art_image(window, cx),
                ))
                .when(
                    self.project_defaults
                        .get(scope)
                        .is_some_and(|p| p.artwork.is_some()),
                    |el| {
                        el.child(on_press_view(
                            button("reset-project-icon", "Reset icon"),
                            cx,
                            |this, _, cx| {
                                this.save_project_icon(
                                    this.settings_project_scope.clone(),
                                    None,
                                    cx,
                                )
                            },
                        ))
                    },
                );
            controls = controls.child(image_actions);
            let mut samples = div().flex().flex_wrap().gap_1();
            for (i, emoji) in ["🍑", "🥝", "🔧", "🌱", "💻", "🎨", "📚", "🚀"]
                .into_iter()
                .enumerate()
            {
                samples = samples.child(on_press_view(
                    web_button(
                        ("project-emoji", i),
                        WebButtonVariant::Ghost,
                        WebButtonSize::Small,
                        ButtonState::Enabled,
                    )
                    .aria_label(format!("Choose {emoji}"))
                    .child(emoji),
                    cx,
                    move |this, _, cx| {
                        this.save_project_icon(
                            this.settings_project_scope.clone(),
                            Some(Artwork::Emoji(emoji.into())),
                            cx,
                        )
                    },
                ));
            }
            controls = controls
                .child(samples)
                .child(Input::new(&self.action_editor.art_input).aria_label("Custom project emoji"))
                .child(on_press_view(
                    button("apply-project-emoji", "Apply emoji"),
                    cx,
                    |this, _, cx| {
                        let value = this
                            .action_editor
                            .art_input
                            .read(cx)
                            .value()
                            .trim()
                            .to_owned();
                        if !bruhs_models::logic::text::project_symbol(&value) {
                            this.action_editor.art_error =
                                Some("Choose one emoji or symbol.".into());
                            cx.notify();
                            return;
                        }
                        this.save_project_icon(
                            this.settings_project_scope.clone(),
                            Some(Artwork::Emoji(value)),
                            cx,
                        );
                    },
                ));
        }
        let controls = controls
            .when_some(self.action_editor.art_error.clone(), |el, e| el.child(e))
            .into_any_element();
        let controls = if self.action_editor.art_open {
            settings_ui::control_column(controls)
        } else {
            controls
        };
        self.settings_row("settings-project-icon", "Project icon", "", controls)
    }
}

#[cfg(test)]
mod tests;
