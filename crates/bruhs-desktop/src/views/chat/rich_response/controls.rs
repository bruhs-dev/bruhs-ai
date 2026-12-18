use super::*;
use bruhs_models::logic::rich_response::standalone_widget_document;
use bruhs_ui::zoom::px;
use bruhs_ui::FocusTrapElement as _;

fn standalone_document(entry: &Entry, app: &App) -> Option<String> {
    let ResponseBlock::Html(html) = entry.resolved.as_deref()? else {
        return None;
    };
    // Saving source is distinct from explicitly exporting entered widget state.
    Some(standalone_widget_document(
        &html.html,
        &WidgetState::default(),
        &widget_theme(app),
    ))
}

fn invalidate_widget(entry: &mut Entry, reset: bool) {
    entry.host.clear();
    entry.nonce = bruhs_models::Uuid::new_v4().to_string();
    entry.error = None;
    entry.errors.clear();
    entry.action = None;
    entry.flushing = false;
    entry.flush_acked = false;
    entry.reload_pending = false;
    entry.reload_acked = false;
    if reset {
        entry.state = WidgetState::default();
        entry.revision = entry.revision.saturating_add(1);
    }
}

async fn save_document(path: &std::path::Path, document: String) -> Result<(), String> {
    let temporary = path.with_file_name(format!(
        ".bruhs-widget-{}.part",
        bruhs_models::Uuid::new_v4()
    ));
    let result = async {
        tokio::fs::write(&temporary, document)
            .await
            .map_err(|error| error.to_string())?;
        tokio::fs::rename(&temporary, path)
            .await
            .map_err(|error| error.to_string())
    }
    .await;
    if result.is_err() {
        let _ = tokio::fs::remove_file(&temporary).await;
    }
    result
}

fn fenced_source(html: &str) -> String {
    let fence = "`".repeat(
        html.split(|c| c != '`')
            .map(str::len)
            .max()
            .unwrap_or(0)
            .max(2)
            + 1,
    );
    format!("{fence}html\n{html}\n{fence}")
}

impl ChatView {
    fn restart_widget(&self, key: &BlockKey, reset: bool, cx: &mut Context<'_, Self>) {
        {
            let mut embeds = self.rich_embeds.borrow_mut();
            // Previews wait on bruhs-server; after it failed to answer,
            // Reload asks it again.
            if matches!(embeds.shell, ShellStatus::Failed(_)) {
                embeds.shell = ShellStatus::Unchecked;
                drop(embeds);
                cx.notify();
                return;
            }
            let Some(entry) = embeds.entries.get_mut(key) else {
                return;
            };
            if entry.preparing || entry.state_key.is_empty() {
                cx.emit(ChatViewEvent::Notice(
                    "The widget is still opening. Try again when its preview is ready.".into(),
                ));
                return;
            }
            if !reset && !entry.reload_pending && entry.host.is_live() {
                entry.reload_pending = true;
                entry.reload_acked = false;
                entry.host.flush();
            } else {
                if reset {
                    // Cancel foreground bookkeeping, never the native IO
                    // receipt. The default state is queued after it even if
                    // the older write fails.
                    entry.save_task.take();
                    entry.saving = false;
                }
                invalidate_widget(entry, reset);
            }
        }
        if reset {
            self.save_rich_widget(key, cx);
        }
        cx.notify();
    }

    pub(super) fn apply_acked_widget_reload(&self, key: &BlockKey) {
        let mut embeds = self.rich_embeds.borrow_mut();
        if let Some(entry) = embeds
            .entries
            .get_mut(key)
            .filter(|entry| entry.reload_pending && entry.reload_acked)
        {
            // Run during rendering, after the IPC callback has unwound.
            invalidate_widget(entry, false);
        }
    }

    fn expand_widget(
        &self,
        key: &BlockKey,
        fullscreen: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let mut embeds = self.rich_embeds.borrow_mut();
        if embeds.expanded.is_none() {
            embeds.previous_focus = window.focused(cx);
            let focus = embeds
                .expanded_focus
                .get_or_insert_with(|| cx.focus_handle())
                .clone();
            focus.focus(window, cx);
        }
        embeds.expanded = Some(key.clone());
        embeds.hide();
        if fullscreen && !window.is_fullscreen() {
            embeds.entered_fullscreen = true;
            window.toggle_fullscreen();
        }
        cx.notify();
    }

    fn collapse_widget(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let mut embeds = self.rich_embeds.borrow_mut();
        embeds.expanded = None;
        if embeds.entered_fullscreen && window.is_fullscreen() {
            window.toggle_fullscreen();
        }
        embeds.entered_fullscreen = false;
        let focus = embeds.previous_focus.take();
        drop(embeds);
        focus
            .as_ref()
            .unwrap_or(&self.messages_focus)
            .focus(window, cx);
        cx.notify();
    }

    pub(in crate::views::chat) fn sync_widget_expansion(&self, window: &Window) {
        let mut embeds = self.rich_embeds.borrow_mut();
        if embeds
            .expanded
            .as_ref()
            .is_some_and(|key| !embeds.entries.contains_key(key))
        {
            embeds.expanded = None;
            embeds.exit_fullscreen |= embeds.entered_fullscreen;
            embeds.entered_fullscreen = false;
        }
        if embeds.exit_fullscreen {
            if window.is_fullscreen() {
                window.toggle_fullscreen();
            }
            embeds.exit_fullscreen = false;
        }
    }

    fn save_widget_html(&self, key: &BlockKey, cx: &mut Context<'_, Self>) {
        let document = self
            .rich_embeds
            .borrow()
            .entries
            .get(key)
            .and_then(|entry| standalone_document(entry, cx));
        let Some(document) = document else {
            cx.emit(ChatViewEvent::Notice(
                "The widget is still opening. Try Save HTML when its preview is ready.".into(),
            ));
            return;
        };
        let directory = bruhs_os::BaseDirs::new().map_or_else(
            || PathBuf::from("."),
            |dirs| dirs.home_dir().join("Downloads"),
        );
        let picker = cx.prompt_for_new_path(&directory, Some("widget.html"));
        cx.spawn(async move |chat, cx| {
            let Ok(Ok(Some(path))) = picker.await else {
                return;
            };
            let work = chat.update(cx, |_, cx| {
                spawn_tokio(cx, async move { save_document(&path, document).await })
            });
            if let Ok(work) = work {
                if let Err(error) = work.await {
                    let _ = chat.update(cx, |_, cx| {
                        cx.emit(ChatViewEvent::Notice(format!(
                            "Could not save widget HTML: {error}"
                        )))
                    });
                }
            }
        })
        .detach();
    }

    pub(super) fn render_widget_controls(
        &self,
        key: &BlockKey,
        expanded: bool,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let pending = self
            .rich_embeds
            .borrow()
            .entries
            .get(key)
            .is_some_and(|entry| entry.reload_pending);
        let mut row = div().flex().flex_wrap().items_center().gap_1();
        for (name, label, reset) in [
            (
                "reload",
                if pending { "Reload now" } else { "Reload" },
                false,
            ),
            ("reset", "Reset saved values", true),
        ] {
            let key = key.clone();
            let selector = format!(
                "desktop-widget-{}{}-{}-{}",
                if expanded { "expanded-" } else { "" },
                name,
                key.0,
                key.1
            );
            row = row.child(
                runtime::action_button(name, label, cx, move |this, _, cx| {
                    this.restart_widget(&key, reset, cx)
                })
                .debug_selector(move || selector),
            );
        }
        if pending {
            row =
                row.child("Waiting for widget state. Reload now uses the latest captured values.");
        }
        let save = key.clone();
        row = row.child(runtime::action_button(
            "save-widget-html",
            "Save HTML",
            cx,
            move |this, _, cx| this.save_widget_html(&save, cx),
        ));
        if !expanded {
            let key = key.clone();
            let selector = format!("desktop-widget-expand-{}-{}", key.0, key.1);
            row = row.child(
                runtime::action_button("expand-widget", "Expand", cx, move |this, window, cx| {
                    this.expand_widget(&key, false, window, cx)
                })
                .debug_selector(move || selector),
            );
        }
        let fullscreen = key.clone();
        row = row.child(runtime::action_button(
            "fullscreen-widget",
            "Fullscreen",
            cx,
            move |this, window, cx| this.expand_widget(&fullscreen, true, window, cx),
        ));
        if expanded {
            let source = key.clone();
            row = row.child(runtime::action_button(
                "expanded-widget-source",
                "Source / Preview",
                cx,
                move |this, _, cx| {
                    this.toggle_rich_source(&source);
                    cx.notify();
                },
            ));
            row = row.child(
                runtime::action_button(
                    "collapse-widget",
                    "Close expanded view",
                    cx,
                    |this, window, cx| this.collapse_widget(window, cx),
                )
                .debug_selector(|| "desktop-widget-collapse".into()),
            );
        }
        row.into_any_element()
    }

    pub(in crate::views::chat) fn render_expanded_widget(
        &self,
        cx: &Context<'_, Self>,
    ) -> Option<AnyElement> {
        let expanded = self.rich_embeds.borrow().expanded.clone()?;
        self.apply_acked_widget_reload(&expanded);
        let (key, block, source_open, error, focus) = {
            let embeds = self.rich_embeds.borrow();
            let key = embeds.expanded.as_ref()?;
            let entry = embeds.entries.get(key)?;
            (
                key.clone(),
                entry.resolved.clone()?,
                entry.source_open,
                entry.error.clone(),
                embeds.expanded_focus.clone()?,
            )
        };
        let ResponseBlock::Html(html) = block.as_ref() else {
            return None;
        };
        let source_open = source_open || error.is_some() || !NativeEmbed::available();
        let body = if source_open {
            TextView::markdown("expanded-widget-source-content", fenced_source(&html.html))
                .selectable(true)
                .into_any_element()
        } else {
            self.rich_canvas(key.clone(), Rc::clone(&block), key.3.clone(), cx)
        };
        let mut element = div()
            .id("expanded-widget")
            .role(Role::Dialog)
            .aria_label("Expanded interactive response")
            .track_focus(&focus)
            .debug_selector(|| "desktop-widget-expanded".into())
            .absolute()
            .inset_0()
            .size_full()
            .bg(theme::longan_950())
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    this.collapse_widget(window, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .child(div().text_size(px(12.0)).child(if html.title.is_empty() {
                "Interactive response".to_string()
            } else {
                html.title.clone()
            }))
            .child(self.render_widget_controls(&key, true, cx));
        if let Some(error) = error {
            element = element.child(
                div()
                    .text_color(theme::lychee_400())
                    .child(format!("Preview unavailable: {error}")),
            );
        }
        Some(
            self.render_rich_details(element, &key, &block, cx)
                .child(
                    div()
                        .id("expanded-widget-body")
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .overflow_hidden()
                        .when(source_open, |body| body.overflow_y_scroll())
                        .child(body),
                )
                .focus_trap("expanded-widget-focus", &focus)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests;
