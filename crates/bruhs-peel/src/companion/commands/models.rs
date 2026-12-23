use super::*;
use phone::display;
use std::sync::atomic::{AtomicU64, Ordering};

pub(super) struct Picker {
    thread: String,
    model: String,
    state: MobileThreadState,
    choices: Option<Arc<Vec<ModelChoice>>>,
    first: u64,
}

impl Picker {
    fn current(&self, snapshot: &MobileThreadSnapshot) -> bool {
        self.thread == snapshot.thread.id
            && self.model == snapshot.model
            && self.state == snapshot.thread.state
    }

    pub(super) fn choice(&self, key: u64, snapshot: &MobileThreadSnapshot) -> Option<String> {
        if !self.current(snapshot) || snapshot.thread.state != MobileThreadState::Idle {
            return None;
        }
        let index = usize::try_from(key.checked_sub(self.first)?).ok()?;
        Some(self.choices.as_ref()?.get(index)?.id.clone())
    }

    fn list(&self, choices: &Arc<Vec<ModelChoice>>, mobile: bool) -> View<Action> {
        let mut current = None;
        let mut rows = Rows::new((self.first..).zip(choices.iter()).map(|(id, m)| {
            let item = Item::new(id, format!("Use {}, {}", m.label, m.provider.label()));
            if self.model == m.id {
                current = Some(id);
                item.detail("Selected")
            } else {
                item
            }
        }))
        .expect("model keys");
        let h = display(45) + 11;
        if mobile {
            let first = self.first;
            let data = choices.clone();
            rows = rows
                .with_cells(h, move |item, theme| {
                    let choice = &data[usize::try_from(item.id - first).expect("choice index")];
                    let text = TextStyle {
                        size: display(14),
                        ..theme.body
                    };
                    let icon = |key, image| {
                        label(key, "")
                            .width(display(16))
                            .height(display(16))
                            .control_style(ControlStyle {
                                text,
                                image: Some(image),
                                ..Default::default()
                            })
                    };
                    let selected = item.detail.is_some();
                    let mut parts = Vec::new();
                    if let Some(logo) = rows::logo(choice.provider) {
                        parts.push(icon("provider", logo));
                    }
                    let line = |key, title: &str, style| {
                        label(key, title)
                            .height(display(19))
                            .control_style(ControlStyle {
                                text: style,
                                cell_lines: Some(1),
                                ..Default::default()
                            })
                    };
                    parts.push(
                        column([
                            line("name", &choice.label, text),
                            line(
                                "provider-name",
                                choice.provider.label(),
                                TextStyle {
                                    size: display(13),
                                    ..theme.secondary
                                },
                            ),
                        ])
                        .height(display(19) * 2)
                        .gap(0),
                    );
                    if selected {
                        parts.push(icon("selected", asset!("check")));
                    }
                    row(parts)
                        .height(h)
                        .center_items()
                        .gap(8)
                        .padding_xy(10, 0)
                        .background(if selected {
                            theme.selection
                        } else {
                            theme.surface
                        })
                        .corner_radius(8)
                })
                .with_dynamic_type_limit(100)
                .with_full_width_cells();
        }
        let mut list = list_box("thread-models", "Models", rows, |key| {
            Action::Command(Command::Pick(key))
        });
        list = if let Some(current) = current {
            list.active_row(current)
        } else {
            list.without_default_selection()
        };
        if mobile {
            let count = u16::try_from(choices.len().min(5)).expect("bounded choices");
            list.height((count * h).min(230))
        } else {
            list
        }
    }
}

impl Commands {
    pub(in crate::companion) fn models_open(&self) -> bool {
        self.models.is_some()
    }

    pub(in crate::companion) fn revalidate_models(
        &mut self,
        snapshot: &MobileThreadSnapshot,
        cx: &mut Context<Action>,
    ) {
        if self.models.as_ref().is_some_and(|p| !p.current(snapshot)) {
            self.cancel_loading(cx);
        }
    }
}

impl Inbox {
    pub(super) fn start_models(&mut self, cx: &mut Context<Action>) {
        if self.commands.loading || !self.foreground {
            return;
        }
        let Some(History::Ready(snapshot)) = &self.history else {
            return;
        };
        let thread = &snapshot.source().thread;
        let id = thread.id.clone();
        self.commands.models = Some(Picker {
            thread: id.clone(),
            model: snapshot.model().to_owned(),
            state: thread.state.clone(),
            choices: None,
            first: 0,
        });
        self.commands.notice = None;
        self.prompts = Default::default();
        cx.focus(if self.phone_layout() {
            "close-models"
        } else {
            "back"
        });
        if thread.state != MobileThreadState::Idle || !self.can_change_model() {
            return;
        }
        let Some(connection) = self.pages.connection.as_ref() else {
            return;
        };
        let read = connection.read.clone();
        self.commands.loading = true;
        cx.latest("thread-models", move || {
            match read(pages::Request::ThreadModels(id)) {
                Ok(pages::Data::Models(values)) => {
                    Action::Command(Command::Choices(Some(Arc::new(values))))
                }
                Err(reason @ (paired::Failure::Access | paired::Failure::Storage)) => {
                    Action::Connection(paired::Event::Failed(reason))
                }
                _ => Action::Command(Command::Choices(None)),
            }
        });
    }

    pub(super) fn finish_models(
        &mut self,
        values: Option<Arc<Vec<ModelChoice>>>,
        cx: &mut Context<Action>,
    ) {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        if !self.commands.loading {
            return;
        }
        if !self.can_change_model() || self.commands.busy() {
            self.commands.cancel_loading(cx);
            return;
        }
        self.commands.loading = false;
        if let Some(picker) = self.commands.models.as_mut() {
            let count = values.as_ref().map_or(0, |v| v.len());
            picker.first = NEXT.fetch_add(
                u64::try_from(count).expect("model count"),
                Ordering::Relaxed,
            );
            picker.choices = values;
        }
    }

    pub(in crate::companion) fn model_picker(&self, bounds: Rect) -> Option<View<Action>> {
        let picker = self.commands.models.as_ref()?;
        let mobile = self.phone_layout();
        let cancel = Action::Command(Command::Cancel);
        let mut items = Vec::new();
        let theme = crate::appearance::theme_for(self.mode);
        let status = if self.opened()?.state != MobileThreadState::Idle {
            Some((
                "model-status",
                "You can change models when this thread is idle.",
                false,
            ))
        } else if !self.can_change_model() {
            Some((
                "model-status",
                "Wait for the computer to reconnect and finish pending changes.",
                false,
            ))
        } else if self.commands.loading || !self.foreground {
            Some(("models-loading", "Loading models…", false))
        } else if let Some(choices) = &picker.choices {
            if choices.is_empty() {
                Some(("no-models", "No models available for this project.", true))
            } else {
                items.push(picker.list(choices, mobile));
                None
            }
        } else {
            Some((
                "model-status",
                "Couldn’t load models. Check the connection and update Bruhs on the computer.",
                true,
            ))
        };
        if let Some((key, message, retry)) = status {
            let lines =
                conversation::review_lines(message, (bounds.width - 42.).max(1.), display(13), 12);
            items.push(
                label(key, message)
                    .height(display(19) * lines)
                    .control_style(ControlStyle {
                        text: TextStyle {
                            size: display(13),
                            ..theme.secondary
                        },
                        wrap_label: true,
                        ..Default::default()
                    }),
            );
            if retry {
                let lines = conversation::review_lines(
                    "Reload models",
                    (bounds.width - 62.).max(1.),
                    display(14),
                    4,
                );
                let height = (lines * display(19) + 12).max(44);
                let mut style = crate::appearance::outline(&theme, theme.surface);
                style.text.size = display(14);
                style.wrap_label = true;
                items.push(
                    button(
                        "retry-models",
                        "Reload models",
                        Action::Command(Command::Models),
                    )
                    .height(height)
                    .control_style(style),
                );
            }
        }
        Some(if mobile {
            self.phone_tray(bounds, "Thread model", cancel, items)
        } else {
            items.insert(0, heading("models-heading", "Thread model"));
            items.insert(0, button("back", "Back", cancel).height(44));
            column(items).padding(16)
        })
    }
}
