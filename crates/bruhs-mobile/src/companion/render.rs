use super::navigation::icon_button;
use super::*;
use bruhs_ui::{icons, scroll::ScrollableElement, zoom::px as scaled};

const PAGE_INSET_PT: f32 = 16.;

fn page_insets(mut insets: WindowInsets, ios_dock: bool) -> Edges<Pixels> {
    if ios_dock {
        // The navigation bar includes bottom padding. Leave room for the
        // home indicator, then apply the keyboard inset at its full height.
        insets.safe_area.bottom = insets.safe_area.bottom.min(px(8.));
    }
    insets.effective()
}

pub(super) fn empty_state(id: &'static str) -> EmptyState {
    use bruhs_ui::empty_state::{EMPTY_STATE_X_PX, EMPTY_STATE_Y_PX};
    // Keep the reading column usable when Dynamic Type enlarges the text.
    EmptyState::new()
        .id(id)
        .px(px(EMPTY_STATE_X_PX))
        .py(px(EMPTY_STATE_Y_PX))
}

pub(super) fn label(id: impl Into<ElementId>, text: impl Into<SharedString>) -> impl IntoElement {
    let text = text.into();
    div()
        .id(id)
        .role(Role::Label)
        .aria_label(text.clone())
        .child(text)
}
/// Index within the visible section, so single rows and section ends stay open.
pub(super) fn thread_container(index: usize) -> Div {
    div().when(index > 0, |row| {
        row.border_t_1().border_color(theme::longan_800())
    })
}

pub(super) fn section(id: &'static str, text: &'static str) -> impl IntoElement {
    bruhs_ui::eyebrow::eyebrow(text)
        .id(id)
        .role(Role::Heading)
        .aria_level(2)
        .aria_label(text)
        .mt_1()
}

pub(super) fn feedback(
    id: impl Into<ElementId>,
    tone: BannerTone,
    message: impl Into<SharedString>,
) -> impl IntoElement {
    let text = message.into();
    banner(id, tone, text.clone()).aria_label(text)
}

pub(super) fn choice(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    kind: ChoiceKind,
    checked: bool,
    enabled: bool,
    cx: &Context<'_, Companion>,
    action: impl Fn(&mut Companion, bool, &mut Context<'_, Companion>) + 'static,
) -> impl IntoElement {
    let view = cx.entity().downgrade();
    Checkbox::new(id)
        .label(label)
        .touch_row(kind)
        .checked(checked)
        .disabled(!enabled)
        .on_click(move |checked, _, cx| {
            let _ = view.update(cx, |s, cx| action(s, *checked, cx));
        })
}
pub(super) fn button(
    label: impl Into<SharedString>,
    primary: bool,
    enabled: bool,
    cx: &Context<'_, Companion>,
    action: impl Fn(&mut Companion, &mut Window, &mut Context<'_, Companion>) + 'static,
) -> impl IntoElement {
    let label = label.into();
    keyed_button(label.clone(), label, primary, enabled, cx, action)
}

pub(super) fn keyed_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    primary: bool,
    enabled: bool,
    cx: &Context<'_, Companion>,
    action: impl Fn(&mut Companion, &mut Window, &mut Context<'_, Companion>) + 'static,
) -> impl IntoElement {
    let label = label.into();
    let control = web_button(
        id,
        if primary {
            WebButtonVariant::Primary
        } else {
            WebButtonVariant::Outline
        },
        WebButtonSize::Default,
        ButtonState::disabled_if(!enabled),
    )
    .aria_label(label.clone())
    .h_auto()
    .min_h(px(theme::TOUCH_TARGET_PT))
    .max_w_full()
    .whitespace_normal()
    .child(div().min_w_0().child(label));
    activate_control(control, enabled, cx, action)
}
pub(super) fn activate_control(
    control: bruhs_ui::button::Control,
    enabled: bool,
    cx: &Context<'_, Companion>,
    action: impl Fn(&mut Companion, &mut Window, &mut Context<'_, Companion>) + 'static,
) -> bruhs_ui::button::Control {
    if enabled {
        let action = std::rc::Rc::new(action);
        let accessibility_action = action.clone();
        let view = cx.entity().downgrade();
        control
            .on_a11y_action(gpui::accesskit::Action::Click, move |_, window, cx| {
                let _ = view.update(cx, |view, cx| accessibility_action(view, window, cx));
            })
            .activate(cx, move |view, window, cx| action(view, window, cx))
    } else {
        control
    }
}
pub(super) fn diff_text(text: &str) -> StyledText {
    let mut offset = 0;
    let highlights = text.split_inclusive('\n').filter_map(|line| {
        let start = offset;
        offset += line.len();
        let color = if line.starts_with("diff --git ")
            || line.starts_with("+++ ")
            || line.starts_with("--- ")
        {
            theme::rambutan_300()
        } else if line.starts_with("@@") {
            theme::blueberry_300()
        } else if line.starts_with('+') {
            theme::pandan_300()
        } else if line.starts_with('-') {
            theme::lychee_300()
        } else {
            return None;
        };
        Some((
            start..offset,
            HighlightStyle {
                color: Some(color),
                ..Default::default()
            },
        ))
    });
    StyledText::new(text.to_owned()).with_highlights(highlights)
}

fn note_text(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(scaled(theme::APP_UI_TEXT_SIZE_PX))
        .text_color(theme::rambutan_400())
        .child(text.into())
}

fn thread_age(updated: i64, now: i64) -> String {
    if updated <= 0 {
        return String::new();
    }
    let mins = now.saturating_sub(updated) / 60_000;
    match mins {
        ..=0 => "Now".into(),
        1..=59 => format!("{mins}m"),
        60..=1439 => format!("{}h", mins / 60),
        1440..=10079 => format!("{}d", mins / 1440),
        _ => format!("{}w", mins / 10080),
    }
}

impl Companion {
    pub(super) fn can_compose(&self) -> bool {
        self.prompt_access_until
            .is_some_and(|until| until > now_ms())
    }

    pub(super) fn thread_state(thread: &MobileThread) -> &'static str {
        super::inbox::Status::of(thread).label()
    }
    pub(super) fn thread_row(
        &self,
        thread: &MobileThread,
        index: usize,
        show_project: bool,
        cx: &Context<'_, Self>,
    ) -> impl IntoElement {
        let state = Self::thread_state(thread);
        let id = thread.id.clone();
        let age = thread_age(thread.updated_at_ms, now_ms());
        let pinned = self.workspace.pinned.contains(&id);
        let draft = self.drafts.get(&id).filter(|d| !d.trim().is_empty());
        let project = if thread.project.is_empty() {
            "Without project"
        } else {
            &thread.project
        };
        let agent = super::tools::model_name(&thread.model);
        // Keep the full title width for long statuses and Dynamic Type.
        let stacked = bruhs_ui::zoom::zoom() >= 1.3;
        let detail = if let Some(draft) = draft {
            let preview: String = draft
                .trim_start()
                .lines()
                .next()
                .unwrap_or_default()
                .chars()
                .take(90)
                .collect();
            format!("Draft · {preview}")
        } else if !show_project && !thread.branch.is_empty() {
            thread.branch.clone()
        } else {
            project.to_owned()
        };
        let info = div()
            .min_w_0()
            .flex()
            .items_center()
            .gap_2()
            .text_size(scaled(theme::APP_SMALL_TEXT_SIZE_PX))
            .text_color(if draft.is_some() {
                theme::persimmon_400()
            } else {
                theme::rambutan_400()
            })
            .when(pinned, |r| {
                r.child(super::tools::glyph(icons::PIN, 14., theme::persimmon_400()))
            })
            .when(!thread.model.is_empty(), |r| {
                r.child(super::tools::provider_mark(&thread.model, 14.))
            })
            .child(div().min_w_0().truncate().child(detail));
        let meta = super::inbox::status(thread, now_ms(), &age).flex_none();
        let description = div()
            .min_w_0()
            .flex_1()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .whitespace_normal()
                    .when(!stacked, |d| d.line_clamp(2))
                    .line_height(relative(1.35))
                    .text_size(scaled(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::rambutan_100())
                    .child(thread.title.clone()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .when(stacked, |r| r.flex_col().items_start().gap_1())
                    .child(info)
                    .child(meta),
            );
        let card = div()
            .w_full()
            .min_w_0()
            .flex()
            .items_center()
            .gap_3()
            .when(show_project && !stacked, |r| {
                r.child(super::inbox::project_mark(&thread.project))
            })
            .child(description);
        let control = web_button(
            SharedString::from(format!("thread-{id}")),
            WebButtonVariant::Ghost,
            WebButtonSize::Default,
            ButtonState::Enabled,
        )
        .aria_label(format!(
            "{}, {}, {}, {}, {state}, {age}{}",
            thread.title,
            project,
            thread.branch,
            agent,
            if draft.is_some() { ", draft" } else { "" }
        ))
        .w_full()
        .min_h(px(theme::TOUCH_TARGET_PT))
        .h_auto()
        .px_0()
        .py(px(14.))
        .justify_start()
        .child(card);
        thread_container(index).child(activate_control(control, true, cx, move |s, w, cx| {
            s.open_thread(id.clone(), w, cx)
        }))
    }
    pub(super) fn back(&mut self, w: &mut Window, cx: &mut Context<'_, Self>) {
        w.blur(cx);
        if self.dismiss_usage_filters(cx) {
            return;
        }
        if self.tray.take().is_some() {
            cx.notify();
            return;
        }
        if self.creating || self.access {
            if let Some(picker) = self.pages.picker.take() {
                self.pages.model_load = None;
                if matches!(picker, creation::Picker::Model { resume_draft: true }) {
                    self.draft.focus(w, cx);
                }
                cx.notify();
                return;
            }
        }
        if self.expired {
            self.select(None, w, cx);
            return;
        }
        if self.access && std::mem::take(&mut self.pages.sharing) {
            self.removal = None;
            cx.notify();
            return;
        }
        if self.access {
            self.access = false;
            self.removal = None;
            cx.notify();
            return;
        }
        if self.creating || self.linked.is_some() {
            self.speech.cancel();
            self.creating = self
                .linked
                .take()
                .is_some_and(|link| link.from_new_thread && link.first_message.is_some());
            if !self.creating {
                self.draft.set_placeholder("Message Bruhs", w, cx);
            }
            self.status = None;
            cx.notify();
            return;
        }
        self.speech.cancel();
        self.cancel();
        self.status = None;
        self.terminal_text.set_value("", w, cx);
        if self.text.take().is_none()
            && self.thread.take().is_none()
            && self.task_form.take().is_none()
            && self.task_id.take().is_none()
        {
            self.select(None, w, cx);
        } else {
            self.refresh(w, cx);
        }
        cx.notify();
    }
    pub(super) fn read_page(
        &mut self,
        source: Source,
        offset: usize,
        revision: Option<String>,
        previous: Vec<usize>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(thread) = self.thread.as_ref().map(|s| s.thread.id.clone()) else {
            return;
        };
        self.cancel();
        let Some(c) = self.client() else { return };
        let request = source.clone();
        self.run(
            cx,
            async move {
                let page = match &request {
                    Source::Diff => TextSource::Diff,
                    Source::Terminal => {
                        return Err(Failure::new(
                            FailureKind::Invalid,
                            "Reopen the active terminal.",
                        ))
                    }
                    Source::Message(index, reference) => TextSource::Message {
                        index: *index,
                        reference,
                    },
                    Source::QuestionLink(id, review) => {
                        TextSource::QuestionLink { link: id, review }
                    }
                };
                c.text(&thread, offset, revision.as_deref(), page).await
            },
            move |s, page, window, cx| {
                s.show_reader(
                    Reader {
                        source,
                        page,
                        previous,
                    },
                    window,
                    cx,
                );
            },
        );
    }
    pub(super) fn show_reader(
        &mut self,
        reader: Reader,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        window.blur(cx);
        self.speech.cancel();
        self.text = Some(reader);
    }

    fn composer(&self, window: &Window, cx: &Context<'_, Self>) -> Div {
        let footer = div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .border_t_1()
            .border_color(theme::longan_800())
            .px(px(14.))
            .py(px(8.))
            .gap_1();
        if !self.can_compose() {
            let title = if self.session.is_some() {
                "Read only"
            } else {
                "Reply unavailable"
            };
            return footer.child(activate_control(
                web_button(
                    "reply-access",
                    WebButtonVariant::Ghost,
                    WebButtonSize::Default,
                    ButtonState::Enabled,
                )
                .aria_label(format!("{title}. View connection details"))
                .min_h(px(theme::TOUCH_TARGET_PT))
                .h_auto()
                .gap_2()
                .justify_start()
                .child(
                    svg()
                        .path(icons::LOCK_KEYHOLE)
                        .size(px(16.))
                        .text_color(theme::rambutan_400()),
                )
                .child(div().flex_1().min_w_0().text_size(scaled(14.)).child(title))
                .child(
                    div()
                        .text_size(scaled(theme::APP_UI_TEXT_SIZE_PX))
                        .text_color(theme::rambutan_300())
                        .child("Details"),
                )
                .child(
                    svg()
                        .path(icons::CHEVRON_RIGHT)
                        .size(px(16.))
                        .text_color(theme::rambutan_400()),
                ),
                true,
                cx,
                Self::show_access,
            ));
        }
        self.compose_panel(footer.border_t_0().px(px(12.)).pt_1(), window, cx)
    }

    fn message_row(&self, message: &MobileMessage, cx: &Context<'_, Self>) -> Div {
        let index = message.index;
        let user = message.role == "user";
        let mut row = div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .min_w_0()
            .gap_1()
            .when(user, |r| r.items_end().pl(px(44.)));
        let notice = message.notice.as_deref();
        let has_text = !message.text.trim().is_empty() && notice != Some(message.text.as_str());
        if has_text {
            if !user && message.role == "assistant" && !message.streaming {
                if let Some(ms) = message.duration_ms.filter(|ms| *ms >= 1000) {
                    let seconds = ms / 1000;
                    let span = if seconds < 60 {
                        format!("{seconds}s")
                    } else {
                        format!("{}m {}s", seconds / 60, seconds % 60)
                    };
                    row = row.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .mb_1()
                            .child(
                                note_text(format!("Worked for {span}"))
                                    .text_size(scaled(theme::APP_SMALL_TEXT_SIZE_PX)),
                            )
                            .child(div().flex_1().h(px(1.)).bg(theme::longan_800())),
                    );
                }
            }
            let body = div()
                .id(("message", index))
                .role(Role::Button)
                .aria_label(format!(
                    "{}, {}. Message actions",
                    if user {
                        "You"
                    } else if message.role == "assistant" {
                        "Bruhs"
                    } else {
                        "Tool"
                    },
                    message.text
                ))
                .aria_expanded(self.message_actions == Some(index))
                .min_w_0()
                .max_w_full()
                .text_size(scaled(16.))
                .line_height(relative(1.5))
                .when(user, |bubble| {
                    bubble
                        .rounded(scaled(bruhs_ui::card::CARD_RADIUS_PX))
                        .rounded_br(px(6.))
                        .px_3()
                        .py_2()
                        .bg(theme::longan_900())
                })
                .when(message.role == "tool", |m| {
                    m.font_family(theme::FontFace::Code).text_size(scaled(14.))
                })
                .child(
                    if message.role == "assistant" && message.byte_offset == 0 && !message.streaming
                    {
                        super::reply::body(&message.text)
                    } else {
                        message.text.clone().into_any_element()
                    },
                );
            let view = cx.entity().downgrade();
            let toggle = move |_: &mut Window, cx: &mut App| {
                let _ = view.update(cx, |s, cx| {
                    s.message_actions = (s.message_actions != Some(index)).then_some(index);
                    cx.notify();
                });
            };
            let accessible = toggle.clone();
            row = row.child(bruhs_ui::press::on_press(
                body.tab_index(0)
                    .on_a11y_action(gpui::accesskit::Action::Click, move |_, w, cx| {
                        accessible(w, cx)
                    }),
                toggle,
            ));
            let expanded = self.message_actions == Some(index);
            let age = message
                .at_ms
                .map(|at| thread_age(at, now_ms()))
                .unwrap_or_default();
            let key = format!("message-{}", message.reference);
            let copied = self.copied.is_shown(&key);
            if !expanded && (copied || !age.is_empty()) && !message.streaming {
                let time = if copied {
                    "Copied".to_owned()
                } else if age == "Now" {
                    age
                } else {
                    format!("{age} ago")
                };
                let meta = web_button(
                    ("message-options", index),
                    WebButtonVariant::Ghost,
                    WebButtonSize::Default,
                    ButtonState::Enabled,
                )
                .aria_label(format!("{time}, message options"))
                .min_h(px(theme::TOUCH_TARGET_PT))
                .gap_2()
                .px_1()
                .child(note_text(time).text_size(scaled(theme::APP_SMALL_TEXT_SIZE_PX)))
                .child(if copied {
                    super::tools::glyph(icons::CHECK, 16., theme::pandan_300())
                } else {
                    super::tools::glyph(icons::ELLIPSIS, 16., theme::rambutan_400())
                });
                row = row.child(
                    div()
                        .flex()
                        .items_center()
                        .my(px(-7.))
                        .child(activate_control(meta, true, cx, move |s, _, cx| {
                            s.message_actions = Some(index);
                            cx.notify();
                        })),
                );
            }
            if expanded {
                let content = message.text.clone();
                let copy = activate_control(
                    icon_button(
                        ("copy-message", index),
                        "Copy message",
                        icons::COPY,
                        WebButtonVariant::Ghost,
                        true,
                    ),
                    true,
                    cx,
                    move |s, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(content.clone()));
                        s.message_actions = None;
                        CopyFeedback::show(s, |s| &mut s.copied, key.clone(), cx);
                    },
                );
                let mut actions = div().flex().items_center().child(copy);
                if self.can_compose() {
                    let quote = message.text.clone();
                    actions = actions.child(activate_control(
                        icon_button(
                            ("quote", index),
                            "Quote message",
                            icons::MESSAGE_SQUARE,
                            WebButtonVariant::Ghost,
                            true,
                        ),
                        true,
                        cx,
                        move |s, w, cx| {
                            let quoted = quote
                                .lines()
                                .map(|line| format!("> {line}"))
                                .collect::<Vec<_>>()
                                .join("\n");
                            s.message_actions = None;
                            s.append_context(&format!("{quoted}\n\n"), w, cx);
                            s.draft.focus(w, cx);
                        },
                    ));
                }
                row = row.child(actions);
            }
        }
        if let Some(problem) = notice.or_else(|| {
            (!has_text && !message.streaming && message.role == "assistant")
                .then_some("No reply received. Check the agent on your computer.")
        }) {
            row = row.child(
                div()
                    .flex()
                    .items_start()
                    .gap_2()
                    .py_2()
                    .child(
                        svg()
                            .path(icons::CIRCLE_ALERT)
                            .size(px(17.))
                            .flex_none()
                            .mt_0p5()
                            .text_color(theme::durian_300()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(theme::rambutan_300())
                            .text_size(scaled(14.))
                            .line_height(relative(1.5))
                            .child(label(("turn-notice", index), problem.to_owned())),
                    ),
            );
        }
        row
    }

    fn connected(&self, cx: &Context<'_, Self>) -> Div {
        let mut pane = div().flex().flex_col().gap_3();
        if self.access {
            if self.has_dock() && !self.pages.sharing {
                return self.settings_page(pane, cx);
            }
            return self.access_page(pane, cx);
        }
        if self.creating {
            return self.creation_page(pane, cx);
        }
        if self.linked.is_some() {
            return self.link_page(pane, cx);
        }
        if let Some(text) = &self.text {
            if matches!(text.source, Source::Diff) && !text.page.text.is_empty() {
                let mut added = 0;
                let mut removed = 0;
                for line in text.page.text.lines() {
                    if line.starts_with('+') && !line.starts_with("+++ ") {
                        added += 1;
                    }
                    if line.starts_with('-') && !line.starts_with("--- ") {
                        removed += 1;
                    }
                }
                let copy = text.page.text.clone();
                let key = format!("diff-{}-{}", text.page.revision, text.page.offset);
                let copied = self.copied.is_shown(&key);
                pane = pane.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().flex_1().min_w_0().child(note_text("On this page")))
                        .child(note_text(format!("+{added}")).text_color(theme::pandan_300()))
                        .child(note_text(format!("−{removed}")).text_color(theme::lychee_300()))
                        .child(activate_control(
                            icon_button(
                                "copy-diff",
                                if copied {
                                    "Copied diff page"
                                } else {
                                    "Copy diff page"
                                },
                                if copied { icons::CHECK } else { icons::COPY },
                                WebButtonVariant::Ghost,
                                true,
                            ),
                            true,
                            cx,
                            move |s, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                                CopyFeedback::show(s, |s| &mut s.copied, key.clone(), cx);
                            },
                        )),
                );
            }
            let body = div().line_height(relative(1.5));
            pane = pane.child(match text.source {
                Source::Diff if text.page.text.is_empty() => body
                    .child(label("empty-diff", "No changes to show."))
                    .into_any_element(),
                Source::Diff => super::diff::page(&text.page.text),
                Source::Terminal => div()
                    .id("terminal-screen")
                    .overflow_x_scroll()
                    .font_family(theme::FontFace::Code)
                    .text_size(scaled(theme::APP_SMALL_TEXT_SIZE_PX))
                    .whitespace_nowrap()
                    .child(text.page.text.clone())
                    .into_any_element(),
                _ => body
                    .text_size(scaled(15.))
                    .child(label("page-text", text.page.text.clone()))
                    .into_any_element(),
            });
            if matches!(text.source, Source::Terminal) {
                if let Ok(id) = text.page.revision.parse() {
                    pane = pane.child(self.terminal_controls(id, cx));
                }
            }
            if text.page.source_truncated {
                pane = pane.child(feedback(
                    "reader-truncated",
                    BannerTone::Info,
                    "Open on your computer to see the rest.",
                ));
            }
            if let Some(next) = text.page.next_offset {
                let mut history = text.previous.clone();
                history.push(text.page.offset);
                let rev = text.page.revision.clone();
                let source = text.source.clone();
                pane = pane.child(button("Next page", false, true, cx, move |s, _, cx| {
                    s.read_page(source.clone(), next, Some(rev.clone()), history.clone(), cx)
                }));
            }
            let mut history = text.previous.clone();
            if let Some(offset) = history.pop() {
                let rev = text.page.revision.clone();
                let source = text.source.clone();
                pane = pane.child(button("Previous page", false, true, cx, move |s, _, cx| {
                    s.read_page(
                        source.clone(),
                        offset,
                        Some(rev.clone()),
                        history.clone(),
                        cx,
                    )
                }));
            }
            return pane;
        }
        if let Some(snapshot) = &self.thread {
            pane = pane.gap_4();
            if snapshot.messages.is_empty() && snapshot.thread.state == MobileThreadState::Idle {
                pane = pane.child(
                    div()
                        .py_6()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_3()
                        .child(super::tools::provider_mark(&snapshot.model, 34.))
                        .child(
                            page_title(if self.can_compose() {
                                "What should we build?"
                            } else {
                                "No messages yet"
                            })
                            .text_center()
                            .text_size(scaled(19.)),
                        )
                        .when(!snapshot.model.is_empty(), |d| {
                            d.child(note_text(super::tools::model_name(&snapshot.model)))
                        }),
                );
            }
            if let Some(before) = snapshot.next_before {
                let id = snapshot.thread.id.clone();
                pane = pane.child(button(
                    "Earlier messages",
                    false,
                    true,
                    cx,
                    move |s, _, cx| {
                        s.cancel();
                        let Some(c) = s.client() else { return };
                        let id = id.clone();
                        s.run(
                            cx,
                            async move { c.thread(&id, Some(before)).await },
                            |s, mut page, _, _| {
                                if let Some(current) = &mut s.thread {
                                    page.messages.retain(|m| {
                                        current.messages.first().is_none_or(|f| m.index < f.index)
                                    });
                                    page.messages.append(&mut current.messages);
                                    current.messages = page.messages;
                                    current.next_before = page.next_before;
                                }
                            },
                        );
                    },
                ));
            }
            for m in &snapshot.messages {
                pane = pane.child(self.message_row(m, cx));
                if m.byte_offset > 0 || m.full_bytes > m.text.len() {
                    let index = m.index;
                    let reference = m.reference.clone();
                    pane = pane.child(button(
                        format!("Full message {}", index + 1),
                        false,
                        true,
                        cx,
                        move |s, _, cx| {
                            s.read_page(
                                Source::Message(index, reference.clone()),
                                0,
                                None,
                                vec![],
                                cx,
                            )
                        },
                    ));
                }
            }
            if snapshot.thread.state == MobileThreadState::Running && self.online {
                pane = pane.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            svg()
                                .path(icons::LOADER)
                                .size(px(16.))
                                .text_color(theme::persimmon_400()),
                        )
                        .child(note_text("Working…")),
                );
            }
            if snapshot.queued_prompts > 0 {
                pane = pane.child(note_text(format!(
                    "Queued on computer ({})",
                    snapshot.queued_prompts
                )));
            }
            pane = self.outbox_list(pane, cx);
            if let (Some(q), Some(form)) = (&snapshot.question, &self.question) {
                pane = self.question_page(pane, snapshot, q, form, cx);
            }
            if let Some(approval) = self.approval_actions(snapshot, cx) {
                pane = pane.child(approval);
            }
        } else if self
            .selected
            .as_ref()
            .is_some_and(|h| h.authority == Authority::Tasks)
        {
            pane = self.task_page(pane, cx);
        } else {
            pane = self.directory(pane, cx);
        }
        pane
    }
    fn approval_actions(
        &self,
        snapshot: &MobileThreadSnapshot,
        cx: &Context<'_, Self>,
    ) -> Option<Div> {
        let permission = snapshot.permission.as_ref()?;
        let mut row = div().flex().flex_wrap().gap_2();
        for (title, decision) in [
            ("Allow", MobileDecision::Allow),
            ("Deny", MobileDecision::Deny),
        ] {
            let enabled = self.allowed(MobileScope::Approve)
                && (decision == MobileDecision::Deny || permission.can_allow);
            let action = MobileAction::Permission {
                thread_id: snapshot.thread.id.clone(),
                turn_generation: permission.turn_generation,
                request_id: permission.request_id.clone(),
                review_hash: permission.review_hash.clone(),
                decision,
            };
            row = row.child(div().flex_1().min_w(scaled(86.)).child(keyed_button(
                SharedString::from(format!(
                    "permission-{}-{}-{title}",
                    permission.request_id, permission.review_hash
                )),
                title,
                false,
                enabled,
                cx,
                move |s, _, cx| s.send(action.clone(), cx),
            )));
        }
        Some(
            bruhs_ui::card::card(bruhs_ui::card::CardVariant::Subtle)
                .p_3()
                .flex()
                .flex_col()
                .gap_3()
                .child(section("approval-heading", "Approval requested"))
                .child(label("approval-tool", permission.tool.clone()))
                .child(
                    div()
                        .font_family(theme::FontFace::Code)
                        .text_size(scaled(14.))
                        .child(label("approval-input", permission.input.clone())),
                )
                .when_else(
                    self.session
                        .as_ref()
                        .is_some_and(|s| !s.device.scopes.contains(&MobileScope::Approve)),
                    |d| {
                        d.child(feedback(
                            "approve-on-computer",
                            BannerTone::Info,
                            "Review this request on your computer.",
                        ))
                    },
                    |d| d.child(row),
                ),
        )
    }
    fn recovery_control(&self, cx: &Context<'_, Self>) -> Option<AnyElement> {
        if let (Some(cmd), Some(session)) = (&self.pending, &self.session) {
            match delivery::recover_delivery(Some(cmd), session) {
                recovery if recovery.permits_exact_retry() => {
                    let expected = cmd.id;
                    return Some(
                        button(
                            "Retry saved command",
                            false,
                            self.online && self.foreground,
                            cx,
                            move |s, _, cx| {
                                let (Some(current), Some(session)) = (&s.pending, &s.session)
                                else {
                                    return;
                                };
                                if current.id != expected
                                    || !s.online
                                    || !s.foreground
                                    || !delivery::recover_delivery(Some(current), session)
                                        .permits_exact_retry()
                                {
                                    return;
                                }
                                s.cancel();
                                if let Some(cmd) = &s.pending {
                                    s.post(cmd.clone(), cx)
                                }
                            },
                        )
                        .into_any_element(),
                    );
                }
                Recovery::Review => {
                    return Some(
                        feedback(
                            "delivery-review",
                            BannerTone::Warning,
                            "Check delivery on the computer before sending another command.",
                        )
                        .into_any_element(),
                    );
                }
                _ => {}
            }
        }
        None
    }
}

impl Render for Companion {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        bruhs_ui::zoom::set_zoom(bruhs_device::text_scale(), cx);
        bruhs_ui::motion::set_reduced_motion(bruhs_device::reduce_motion(), cx);
        self.sync_question(window, cx);
        let insets = page_insets(window.insets(), cfg!(target_os = "ios") && self.has_dock());
        let height = window.viewport_size().height - insets.top - insets.bottom;
        let waiting = self.waiting_for_computer();
        let pane = if waiting {
            self.connection_view(cx)
        } else if self.selected.is_some() {
            self.connected(cx)
        } else {
            self.home(height - px(2. * PAGE_INSET_PT), cx)
        };
        let thread_open = self.thread.is_some()
            && !self.creating
            && self.text.is_none()
            && self.linked.is_none()
            && !self.access;
        // Follow new messages and keyboard changes until the reader scrolls up.
        if thread_open && self.transcript.max_offset().y + self.transcript.offset().y <= px(24.) {
            self.transcript.scroll_to_bottom();
        }
        let content = div()
            .w_full()
            .mx_auto()
            .max_w(px(if self.selected.is_none() { 488. } else { 760. }))
            .p(px(PAGE_INSET_PT))
            .when(self.is_directory(), |el| el.pt_0())
            .flex()
            .flex_col()
            .gap_3()
            .child(pane)
            .when_some(
                self.status.as_ref().filter(|_| {
                    self.selected.is_some() || !self.connection_page.is_setup(&self.hosts)
                }),
                |p, (tone, message)| {
                    p.child(feedback("status", *tone, message.clone())).when(
                        cfg!(target_os = "ios") && message.contains("in Settings"),
                        |p| {
                            p.child(button("Open Settings", false, true, cx, |_, _, cx| {
                                cx.open_url("app-settings:")
                            }))
                        },
                    )
                },
            );
        let mut footer = div()
            .w_full()
            .max_w(px(760.))
            .mx_auto()
            .flex()
            .flex_col()
            .flex_shrink_0();
        if let Some(recovery) = self.recovery_control(cx) {
            footer = footer.child(div().px(px(PAGE_INSET_PT)).py_1().child(recovery));
        }
        if self.has_dock() {
            if self.creating && self.pages.picker.is_none() {
                footer = footer.child(self.creation_composer(window, cx));
            }
            if !waiting && self.editing_usage_filters() {
                footer = footer.child(self.apply_filters_button(cx));
            }
            if self.is_directory() && !super::inbox::large_type() {
                if let Some(section) = self.working_section(Some(height * 0.26), cx) {
                    footer = footer.child(section);
                }
            }
            // The keyboard takes the place of the tabs while writing a new
            // prompt. Keep them available on every other page and picker.
            if self.creating && self.pages.picker.is_none() && window.insets().ime.bottom > px(0.) {
                footer = footer.pb(px(8.));
            } else {
                footer = footer.child(self.directory_controls(cx));
            }
        }
        if thread_open {
            if self.transcript.max_offset().y + self.transcript.offset().y > px(60.) {
                let jump = activate_control(
                    icon_button(
                        "jump",
                        "Jump to latest",
                        icons::CHEVRON_DOWN,
                        WebButtonVariant::Outline,
                        true,
                    )
                    .rounded_full()
                    .bg(theme::longan_900()),
                    true,
                    cx,
                    |s, _, cx| {
                        s.transcript.scroll_to_bottom();
                        cx.notify();
                    },
                );
                footer = footer.child(div().flex().justify_center().child(jump));
            }
            footer = footer.child(self.composer(window, cx));
        }
        // Keep the transcript reachable with the keyboard open or accessibility-sized text.
        let scroll_footer = if self.has_dock()
            && (!self.is_directory() || self.filter == directory::Filter::Usage)
        {
            false
        } else if self.is_directory() {
            height < px(320.)
        } else {
            bruhs_ui::zoom::css_px(height) < if self.tray.is_some() { 560. } else { 310. }
        };
        let page_id = if self.selected.is_some() {
            if self.access && self.has_dock() && !self.pages.sharing {
                "mobile-settings"
            } else if self.access {
                "connection-details"
            } else if self.creating && self.pages.picker.is_some() {
                "new-thread-picker"
            } else if self.creating {
                "new-thread"
            } else if self.linked.is_some() {
                "linked-draft"
            } else if self.text.is_some() {
                "reader"
            } else if self.thread.is_some() {
                "transcript"
            } else if self.task_form.is_some() {
                "new-task"
            } else if self.task_id.is_some() {
                "task-detail"
            } else if self.filter == directory::Filter::Usage {
                "usage"
            } else {
                "mobile-content"
            }
        } else {
            self.connection_page.scroll_id(&self.hosts)
        };
        let scroll_id = match (&self.text, page_id) {
            (Some(reader), "reader") => ElementId::from(("reader-page", reader.page.offset)),
            _ => ElementId::from(page_id),
        };
        // Auto margins center the welcome state but collapse to zero once
        // the content overflows (short windows, keyboard, or large type).
        let centered =
            (waiting && !scroll_footer) || (self.creating && self.pages.picker.is_none());
        let mut scroll = if self.has_dock() {
            // Give Voice Control distinct names for the destination and
            // its contents. Tapping the panel can open a row under its center.
            bruhs_ui::tabs::tab_panel(
                scroll_id,
                if self.creating {
                    "New thread"
                } else {
                    ["Thread content", "Usage report", "App preferences"][self.active_tab()]
                },
            )
        } else {
            div().id(scroll_id)
        }
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .when(thread_open, |scroll| scroll.track_scroll(&self.transcript))
        .when(self.has_dock(), |scroll| {
            scroll
                .track_scroll(&self.directory_scroll)
                .vertical_scrollbar(&self.directory_scroll)
        })
        .when(centered, |el| el.flex().flex_col())
        .when(self.creating && self.pages.picker.is_none(), |el| {
            el.on_mouse_down(MouseButton::Left, |_, w, cx| w.blur(cx))
        })
        .child(content.flex_none().when(centered, |el| el.my_auto()));
        let mut detail = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .when(self.selected.is_some(), |d| d.child(self.navigation(cx)));
        if scroll_footer {
            scroll = scroll.child(footer);
            detail = detail.child(scroll);
        } else {
            detail = detail.child(scroll).child(footer);
        }
        let wide = bruhs_ui::zoom::css_px(window.viewport_size().width) >= 720.;
        let mut root = div()
            .size_full()
            .flex()
            .bg(theme::longan_950())
            .text_color(theme::rambutan_100())
            .font_family(theme::FontFace::Interface)
            .text_size(scaled(theme::APP_UI_TEXT_SIZE_PX))
            .pt(insets.top)
            .pb(insets.bottom)
            .pl(insets.left)
            .pr(insets.right);
        if wide && thread_open && !self.threads.is_empty() {
            let mut list = div()
                .id("thread-sidebar")
                .w(px(252.))
                .h_full()
                .overflow_y_scroll()
                .p_4()
                .child(page_title("Threads"));
            for (index, thread) in self.threads.iter().enumerate() {
                let selected = self
                    .thread
                    .as_ref()
                    .is_some_and(|s| s.thread.id == thread.id);
                list = list.child(
                    div()
                        .when(selected, |d| d.bg(theme::selection()))
                        .child(self.thread_row(thread, index, true, cx)),
                );
            }
            root = root.child(list);
        }
        root.child(detail)
    }
}

#[cfg(test)]
mod tests {
    use super::{thread_age, Companion, MobileThread, MobileThreadState, MobileTurn};

    #[test]
    fn mobile_dock_lowers_only_the_home_indicator_margin() {
        use super::{page_insets, px, WindowInsets};
        let mut window = WindowInsets::default();
        window.safe_area.top = px(62.);
        window.safe_area.bottom = px(34.);
        assert_eq!(page_insets(window.clone(), false), window.effective());
        let dock = page_insets(window.clone(), true);
        assert_eq!(dock.top, px(62.));
        assert_eq!(dock.bottom, px(8.));
        window.ime.bottom = px(320.);
        assert_eq!(page_insets(window, true).bottom, px(320.));
        assert_eq!(page_insets(WindowInsets::default(), true).bottom, px(0.));
    }

    #[test]
    fn only_completed_replies_show_done_and_requests_take_priority() {
        let mut t = MobileThread {
            id: "thread".into(),
            project: String::new(),
            branch: String::new(),
            model: String::new(),
            title: "Thread".into(),
            updated_at_ms: 0,
            state: MobileThreadState::Idle,
            context: None,
            last_turn: None,
            needs_answer: false,
        };
        assert_eq!(Companion::thread_state(&t), "Idle");
        for (turn, state) in [
            (MobileTurn::Failed, "Failed"),
            (MobileTurn::Stopped, "Stopped"),
            (MobileTurn::Finished, "Done"),
        ] {
            t.last_turn = Some(turn);
            assert_eq!(Companion::thread_state(&t), state);
        }
        t.state = MobileThreadState::Running;
        assert_eq!(Companion::thread_state(&t), "Working");
        t.needs_answer = true;
        assert_eq!(Companion::thread_state(&t), "Needs an answer");
        t.state = MobileThreadState::NeedsApproval;
        assert_eq!(Companion::thread_state(&t), "Needs approval");
    }

    #[test]
    fn activity_times_handle_clock_skew_and_missing_data() {
        let now = 2_000_000_000;
        assert_eq!(thread_age(0, now), "");
        assert_eq!(thread_age(now + 60_000, now), "Now");
        for (mins, label) in [(59, "59m"), (60, "1h"), (1440, "1d"), (10080, "1w")] {
            assert_eq!(thread_age(now - mins * 60_000, now), label);
        }
    }
}
