//! Capture a user-selected window into the initiating thread's draft.
use super::*;
#[cfg(target_os = "macos")]
mod shortcut;

#[derive(Default)]
pub(super) struct CaptureBinding {
    #[cfg(target_os = "macos")]
    registration: Option<(shortcut::Shortcut, Task<()>)>,
    key: Option<String>,
}

pub(super) use bruhs_desktop::snapshots::Preferences;
use bruhs_desktop::snapshots::{pick_window, Capture, WindowTarget};

impl Workspace {
    pub(super) fn sync_capture_shortcut(&mut self, cx: &mut Context<'_, Self>) {
        let rule = self
            .keybindings
            .iter()
            .find(|r| r.command == "snapshot.capture" && !r.key.is_empty() && r.when.is_none());
        let key = self
            .snapshots
            .global
            .then(|| rule.map(|r| r.key.clone()).unwrap_or_default());
        if self.capture_binding.key == key {
            return;
        }
        self.capture_binding = CaptureBinding {
            key: key.clone(),
            ..Default::default()
        };
        #[cfg(target_os = "macos")]
        if let Some(key) = key {
            match shortcut::Shortcut::register(&key) {
                Ok((registration, rx)) => {
                    let window = self.workflow_window;
                    let listen = cx.spawn(async move |this, cx| {
                        while rx.recv().await.is_ok() {
                            let _ = window.update(cx, |_, window, cx| {
                                this.update(cx, |this, cx| {
                                    if let Some(target) = bruhs_desktop::snapshots::front_window() {
                                        this.start_window_capture(Some(target), window, cx);
                                    } else {
                                        this.meetings_hub.update(cx, |hub, cx| {
                                            hub.show_notice(
                                                "No capturable window is focused.",
                                                true,
                                                cx,
                                            )
                                        });
                                    }
                                })
                            });
                        }
                    });
                    self.capture_binding.registration = Some((registration, listen));
                }
                Err(message) => {
                    tracing::warn!("Could not register window capture shortcut: {message}")
                }
            }
        }
        cx.notify();
    }

    pub(super) fn capture_window(
        &mut self,
        _: &CaptureWindow,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.start_window_capture(None, window, cx);
    }

    fn start_window_capture(
        &mut self,
        target: Option<WindowTarget>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.picking_window {
            return;
        }
        let Some(thread_id) = self.active_thread().map(|t| t.id.clone()) else {
            self.meetings_hub.update(cx, |hub, cx| {
                hub.show_notice("Open a thread to attach a window capture.", false, cx)
            });
            return;
        };
        self.open_chat_view(&OpenChatView, window, cx);
        self.focus_chat_input(&FocusChatInput, window, cx);
        self.picking_window = true;
        let prefs = self.snapshots;
        let work = cx.background_spawn(async move { pick_window(prefs, target) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| this.finish_capture(&thread_id, result, cx));
        })
        .detach();
    }

    fn finish_capture(
        &mut self,
        thread_id: &str,
        result: Result<Option<Capture>, String>,
        cx: &mut Context<'_, Self>,
    ) {
        self.picking_window = false;
        cx.notify();
        let notice = match result {
            Ok(None) => return,
            Err(error) => error,
            Ok(Some(capture)) => {
                let Some(thread) = self.threads.iter().find(|thread| thread.id == thread_id) else {
                    self.meetings_hub.update(cx, |hub, cx| {
                        hub.show_notice(
                            "Capture discarded because the original thread was closed.",
                            false,
                            cx,
                        )
                    });
                    return;
                };
                #[cfg(target_os = "macos")]
                if self.active_thread_id.as_deref() == Some(thread_id) {
                    bruhs_desktop::snapshots::feedback(
                        self.snapshots,
                        capture.target,
                        &capture.image,
                    );
                }
                thread.chat.update(cx, |chat, cx| {
                    chat.enqueue_named_bytes("window.png".into(), capture.image, cx);
                    if let Ok(text) = &capture.text {
                        if !text.trim().is_empty() {
                            chat.enqueue_named_bytes(
                                "window-text.txt".into(),
                                text.as_bytes().to_vec(),
                                cx,
                            );
                        }
                    }
                });
                match capture.text {
                    Err(error) => error,
                    Ok(_) => return,
                }
            }
        };
        self.meetings_hub
            .update(cx, |hub, cx| hub.show_notice(notice, true, cx));
    }
}
