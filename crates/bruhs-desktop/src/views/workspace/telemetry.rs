//! Edit receiver URLs on the server that actually exports each signal.
use super::*;
use crate::{app_state::spawn_tokio, server_client::ServerClient};
use bruhs_models::telemetry::{ExportSettings, SetEndpoint, Signal};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Save,
    Check,
}

fn valid_receiver(url: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|u| {
        matches!(u.scheme(), "http" | "https")
            && u.host().is_some()
            && u.username().is_empty()
            && u.password().is_none()
            && u.fragment().is_none()
    })
}

pub(super) struct Editor {
    fields: [Entity<InputState>; 3],
    _subscriptions: Vec<Subscription>,
    settings: Option<ExportSettings>,
    messages: [Option<String>; 3],
    working: [Option<Action>; 3],
    pending: [Option<Action>; 3],
    loading: bool,
    error: Option<String>,
}
impl Editor {
    pub(super) fn new(window: &mut Window, cx: &mut Context<'_, Workspace>) -> Self {
        let fields = Signal::ALL
            .map(|_| cx.new(|cx| InputState::new(window, cx).placeholder("Receiver URL")));
        // A receiver saves as other text settings do: on Enter or on leaving
        // the field, and only when it changed.
        let subscriptions = Signal::ALL
            .map(|signal| {
                cx.subscribe_in(
                    &fields[signal.index()],
                    window,
                    move |this: &mut Workspace, _, event: &InputEvent, _, cx| match event {
                        InputEvent::Change => {
                            let i = signal.index();
                            this.telemetry.messages[i] = None;
                            this.telemetry.pending[i] = None;
                            cx.notify();
                        }
                        InputEvent::PressEnter { .. } | InputEvent::Blur => {
                            this.save_export_if_changed(signal, cx);
                        }
                        _ => {}
                    },
                )
            })
            .into();
        Self {
            fields,
            _subscriptions: subscriptions,
            settings: None,
            messages: Default::default(),
            working: [None; 3],
            pending: [None; 3],
            loading: false,
            error: None,
        }
    }
}
impl Workspace {
    pub(super) fn read_export_settings(&mut self, cx: &mut Context<'_, Self>) {
        if self.telemetry.loading || self.telemetry.working.iter().any(Option::is_some) {
            return;
        }
        self.telemetry.loading = true;
        let before = self
            .telemetry
            .fields
            .each_ref()
            .map(|f| f.read(cx).value().to_string());
        let request = spawn_tokio(cx, async {
            ServerClient::workbench_client().export_settings(None).await
        });
        let window = self.workflow_window;
        cx.spawn(async move |this, cx| {
            let result = request.await;
            let _ = window.update(cx, |_, window, cx| {
                this.update(cx, |this, cx| {
                    let editor = &mut this.telemetry;
                    editor.loading = false;
                    match result {
                        Ok(settings) => {
                            for s in Signal::ALL {
                                let i = s.index();
                                let value = &settings.signals[i].url;
                                // A refresh may finish after the owner starts typing.
                                let untouched = editor.fields[i].read(cx).value().as_ref()
                                    == before[i]
                                    && editor
                                        .settings
                                        .as_ref()
                                        .is_none_or(|old| old.signals[i].url == before[i]);
                                if untouched || settings.signals[i].environment.is_some() {
                                    editor.messages[i] = None;
                                    editor.fields[i]
                                        .update(cx, |f, cx| f.set_value(value.clone(), window, cx));
                                }
                            }
                            editor.settings = Some(settings);
                            editor.error = None;
                        }
                        Err(e) => editor.error = Some(settings_ui::friendly_server_error(&e)),
                    }
                    cx.notify();
                })
            });
        })
        .detach();
    }
    fn save_export_if_changed(&mut self, signal: Signal, cx: &mut Context<'_, Self>) {
        let i = signal.index();
        let editor = &self.telemetry;
        let Some(saved) = editor.settings.as_ref().map(|s| &s.signals[i]) else {
            return;
        };
        if saved.environment.is_none()
            && (editor.working[i] == Some(Action::Save)
                || editor.fields[i].read(cx).value().trim() != saved.url)
        {
            self.run_export_action(signal, Action::Save, cx);
        }
    }
    fn run_export_action(&mut self, signal: Signal, action: Action, cx: &mut Context<'_, Self>) {
        let i = signal.index();
        let editor = &mut self.telemetry;
        let Some(settings) = &editor.settings else {
            return;
        };
        let check = action == Action::Check;
        if editor.loading || (!check && settings.signals[i].environment.is_some()) {
            return;
        }
        let url = editor.fields[i].read(cx).value().trim().to_owned();
        if check && url.is_empty() {
            return;
        }
        if !url.is_empty() && !valid_receiver(&url) {
            editor.messages[i] = Some("Use an http:// or https:// URL.".into());
            cx.notify();
            return;
        }
        // Clicking Check blurs the field and starts its save first. Honor
        // the click after the save, unless the owner edits the URL again.
        if editor.working[i].is_some() {
            if check || editor.pending[i].is_none() {
                editor.pending[i] = Some(action);
            }
            return;
        }
        editor.working[i] = Some(action);
        editor.messages[i] = None;
        let submitted = url.clone();
        let request = spawn_tokio(cx, async move {
            let c = ServerClient::workbench_client();
            let change = SetEndpoint { signal, url };
            if check {
                c.check_export_endpoint(&change).await.map(|_| None)
            } else {
                c.export_settings(Some(&change)).await.map(Some)
            }
        });
        let window = self.workflow_window;
        cx.spawn(async move |this, cx| {
            let result = request.await;
            let _ = window.update(cx, |_, w, cx| {
                this.update(cx, |this, cx| {
                    let editor = &mut this.telemetry;
                    editor.working[i] = None;
                    let pending = editor.pending[i].take();
                    let success = result.is_ok();
                    let unchanged = editor.fields[i].read(cx).value().trim() == submitted;
                    let message = match result {
                        Ok(Some(saved)) => {
                            let endpoint = saved.signals[i].clone();
                            if unchanged {
                                editor.fields[i].update(cx, |field, cx| {
                                    field.set_value(endpoint.url.clone(), w, cx)
                                });
                            }
                            if let Some(current) = &mut editor.settings {
                                current.signals[i] = endpoint;
                            }
                            if submitted.is_empty() {
                                "Off".into()
                            } else {
                                "Saved".into()
                            }
                        }
                        Ok(None) => "Receiver answered".into(),
                        Err(e) => e
                            .conflict_message()
                            .unwrap_or_else(|| settings_ui::friendly_server_error(&e)),
                    };
                    if unchanged {
                        editor.messages[i] = Some(message);
                    }
                    match pending {
                        Some(Action::Check) if !unchanged || success => {
                            // The click may be for a newer URL than the save
                            // that just finished. Save that edit before checking.
                            if !unchanged {
                                this.save_export_if_changed(signal, cx);
                            }
                            this.run_export_action(signal, Action::Check, cx);
                        }
                        Some(Action::Save) if !unchanged || check => {
                            this.save_export_if_changed(signal, cx);
                        }
                        _ => {}
                    }
                    cx.notify();
                })
            });
        })
        .detach();
        cx.notify();
    }
    pub(super) fn render_export_rows(&self, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        let editor = &self.telemetry;
        let mut rows = Vec::new();
        if let Some(error) = &editor.error {
            rows.push(
                self.settings_row(
                    "settings-diagnostic-export",
                    "Couldn't load export settings",
                    error.clone(),
                    on_press_view(
                        web_button(
                            "diagnostic-export-refresh",
                            WebButtonVariant::Outline,
                            WebButtonSize::Default,
                            ButtonState::disabled_if(editor.loading),
                        )
                        .aria_label("Try loading export settings again")
                        .child("Retry"),
                        cx,
                        |this, _, cx| this.read_export_settings(cx),
                    )
                    .into_any_element(),
                ),
            );
        }
        if editor.settings.is_none() && self.settings_search_inventory.borrow().is_none() {
            if editor.error.is_none() {
                rows.push(
                    div()
                        .px_4()
                        .py_3()
                        .text_color(theme::rambutan_400())
                        .child("Loading receivers…")
                        .into_any_element(),
                );
            }
            return rows;
        }
        for signal in Signal::ALL {
            let i = signal.index();
            let configured = editor
                .settings
                .as_ref()
                .map(|settings| &settings.signals[i]);
            let env = configured.and_then(|e| e.environment.as_deref());
            let url = editor.fields[i].read(cx).value();
            let waiting = editor.loading
                || editor.working[i] == Some(Action::Check)
                || editor.pending[i] == Some(Action::Check);
            let check = valid_receiver(url.trim()).then(|| {
                on_press_view(
                    web_button(
                        format!("diagnostic-export-{i}-Check"),
                        WebButtonVariant::Outline,
                        WebButtonSize::Default,
                        ButtonState::disabled_if(waiting),
                    )
                    .debug_selector(move || format!("diagnostic-export-{i}-Check"))
                    .aria_label(format!("Check {} receiver", signal.label()))
                    .child("Check"),
                    cx,
                    move |this, _, cx| this.run_export_action(signal, Action::Check, cx),
                )
            });
            let form = div()
                .w(px(SETTINGS_ROW_CONTROL_WIDTH_PX))
                .max_w_full()
                .min_w_0()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div().flex_1().min_w_0().child(
                        Input::new(&editor.fields[i])
                            .aria_label(format!("{} receiver URL", signal.label()))
                            .readonly(env.is_some())
                            .disabled(configured.is_none() || editor.loading),
                    ),
                )
                .children(check);
            let status = match editor.working[i] {
                Some(Action::Save) => Some("Saving…".into()),
                Some(Action::Check) => Some("Checking…".into()),
                None => editor.messages[i].clone().map(Into::into),
            };
            rows.push(self.settings_row_opts(
                [
                    "settings-export-traces",
                    "settings-export-metrics",
                    "settings-export-logs",
                ][i],
                signal.label(),
                env.map(|key| format!("Set by {key}")).unwrap_or_default(),
                status,
                false,
                form.into_any_element(),
            ));
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, ExportSettings, Signal};

    #[gpui::test]
    fn receiver_check_tracks_edits_and_waits_for_a_save(cx: &mut gpui::TestAppContext) {
        use super::super::{OpenSettings, SettingsSection};
        let (workspace, cx, _, _) = super::super::tests::thread_menu_workspace(cx);
        cx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(1000.)));
        let i = Signal::Traces.index();
        workspace.update_in(cx, |ws, window, cx| {
            ws.open_settings(&OpenSettings, window, cx);
            // Show a local fixture without starting a real fetch or process sampler.
            ws.settings_section = SettingsSection::Diagnostics;
            ws.telemetry.settings = Some(ExportSettings::default());
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("diagnostic-export-0-Check").is_none());
        workspace.update_in(cx, |ws, window, cx| {
            ws.telemetry.fields[i].update(cx, |input, cx| input.focus(window, cx));
        });
        cx.simulate_input("https://");
        cx.run_until_parked();
        workspace.read_with(cx, |ws, cx| {
            assert_eq!(ws.telemetry.fields[i].read(cx).value().as_ref(), "https://");
        });
        assert!(cx.debug_bounds("diagnostic-export-0-Check").is_none());
        cx.simulate_input("example.invalid/v1/traces");
        cx.run_until_parked();
        workspace.read_with(cx, |ws, cx| {
            assert_eq!(
                ws.telemetry.fields[i].read(cx).value().as_ref(),
                "https://example.invalid/v1/traces"
            );
        });
        let check = cx
            .debug_bounds("diagnostic-export-0-Check")
            .expect("valid receiver")
            .center();
        workspace.update(cx, |ws, _| {
            ws.telemetry.working[i] = Some(Action::Save);
        });
        cx.simulate_click(check, gpui::Modifiers::default());
        cx.run_until_parked();
        workspace.update_in(cx, |ws, window, cx| {
            assert!(ws.telemetry.pending[i] == Some(Action::Check));
            ws.telemetry.fields[i].update(cx, |input, cx| input.focus(window, cx));
        });
        cx.simulate_input("/changed");
        cx.run_until_parked();
        workspace.read_with(cx, |ws, _| assert!(ws.telemetry.pending[i].is_none()));
    }
}
