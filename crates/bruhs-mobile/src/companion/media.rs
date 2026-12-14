use super::*;
use bruhs_device::{authorize_dictation, Dictation};
use bruhs_mobile_client::recording::RecordingGate;
pub(super) struct Speech {
    gate: RecordingGate,
    session: Option<Dictation>,
    finishing: bool,
}
impl Speech {
    pub(super) fn new() -> Self {
        let mut gate = RecordingGate::default();
        gate.mount(true);
        Self {
            gate,
            session: None,
            finishing: false,
        }
    }
    pub(super) fn cancel(&mut self) {
        self.gate.cancel();
        self.session = None;
        self.finishing = false;
    }
    pub(super) fn foreground(&mut self, active: bool) {
        self.gate.set_foreground(active);
        if !active {
            self.cancel();
        }
    }
}
impl Companion {
    pub(super) fn dictate_button(&self, cx: &Context<'_, Self>) -> impl IntoElement {
        let label = if self.speech.session.is_some() {
            "Finish dictation"
        } else if self.speech.gate.starting() {
            "Cancel dictation"
        } else if self.speech.finishing {
            "Transcribing…"
        } else {
            "Dictate"
        };
        let icon = if self.speech.session.is_some() {
            bruhs_ui::icons::SQUARE
        } else if self.speech.gate.starting() {
            bruhs_ui::icons::CLOSE
        } else if self.speech.finishing {
            bruhs_ui::icons::LOADER
        } else {
            bruhs_ui::icons::MIC
        };
        let variant = if self.speech.session.is_some() {
            WebButtonVariant::SoftDanger
        } else {
            WebButtonVariant::Ghost
        };
        super::render::activate_control(
            bruhs_ui::touch::round_button(
                "dictation",
                label,
                icon,
                variant,
                !self.speech.finishing,
            ),
            !self.speech.finishing,
            cx,
            |s, _, cx| s.dictate(cx),
        )
    }
    fn dictate(&mut self, cx: &mut Context<'_, Self>) {
        // Simulator can abort inside Core Audio startup even with mic access revoked.
        // Keep automated runs independent of the Mac's audio devices.
        #[cfg(all(target_os = "ios", target_env = "sim"))]
        if std::env::var("BRUHS_SIMULATOR_DICTATION").as_deref() != Ok("1") {
            self.status = Some((
                BannerTone::Info,
                "Dictation is off in Simulator. Try it on your iPhone or iPad.".into(),
            ));
            cx.notify();
            return;
        }
        if self.speech.gate.starting() {
            self.speech.cancel();
            cx.notify();
            return;
        }
        if let Some(session) = self.speech.session.take() {
            let Some(id) = self.speech.gate.begin() else {
                return;
            };
            self.speech.gate.finish(id);
            self.speech.finishing = true;
            cx.spawn(async move |view, cx| {
                let result = tokio::select! {
                    result = session.finish() => result,
                    () = cx.background_executor().timer(Duration::from_secs(15)) =>
                        Err(Failure::new(FailureKind::Invalid, "The offline recognizer timed out. Try dictating again."))
                };
                let _ = view.update_in(cx, |s, w, cx| {
                    s.finish_dictation(id, result, w, cx);
                });
            })
            .detach();
        } else {
            let Some(id) = self.speech.gate.begin() else {
                return;
            };
            cx.spawn(async move |view, cx| {
                let permission = authorize_dictation().await;
                let _ = view.update(cx, |s, cx| {
                    if !s.speech.gate.finish(id) {
                        return;
                    }
                    match permission.and_then(|()| Dictation::start()) {
                        Ok(session) => s.speech.session = Some(session),
                        Err(e) => s.status = Some((BannerTone::Error, e.message)),
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }
    fn finish_dictation(
        &mut self,
        id: u64,
        result: ClientResult<String>,
        w: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.speech.gate.current(id) {
            return;
        }
        self.speech.finishing = false;
        match result {
            Ok(text) => {
                let join = if self.draft.value(cx).ends_with(char::is_whitespace) {
                    ""
                } else {
                    " "
                };
                self.append_to_draft(join, &text, w, cx);
            }
            Err(e) => {
                self.status = Some((BannerTone::Error, e.message));
                cx.notify();
            }
        }
    }

    pub(super) fn read_pairing_code(
        &mut self,
        input: impl Future<Output = ClientResult<Option<String>>> + 'static,
        cx: &mut Context<'_, Self>,
    ) {
        self.status = None;
        cx.notify();
        // The iOS camera permission dialog can deactivate the window and cancel network work.
        // Navigation away from this page, rather than that interruption, invalidates a scan.
        self.connection_page = ConnectionPage::ReadingCode;
        cx.spawn(async move |view, cx| {
            let result = input.await;
            let _ = view.update(cx, |s, cx| {
                if !matches!(s.connection_page, ConnectionPage::ReadingCode) {
                    return;
                }
                s.connection_page = ConnectionPage::Pair;
                match result.and_then(|code| {
                    code.map(|value| parse_pairing(&value, DEVELOPMENT))
                        .transpose()
                }) {
                    Ok(Some(pairing)) => {
                        bruhs_device::selection_feedback();
                        s.connection_page = ConnectionPage::Review(Arc::new(pairing));
                    }
                    Ok(None) => {}
                    Err(e) => s.status = Some((BannerTone::Error, e.message)),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Companion, DeviceStore, MobileTextPage, MobileThread, MobileThreadSnapshot,
        MobileThreadState, Reader, Source, TextField, Vault, RESPONSE_BYTES,
    };
    use gpui::{AppContext as _, Context, TestAppContext, Window};

    fn snapshot(id: &str) -> MobileThreadSnapshot {
        MobileThreadSnapshot {
            thread: MobileThread {
                id: id.into(),
                title: id.into(),
                project: String::new(),
                updated_at_ms: 0,
                state: MobileThreadState::Idle,
                needs_answer: false,
                context: None,
                last_turn: None,
                model: String::new(),
                branch: String::new(),
            },
            model: String::new(),
            messages: Vec::new(),
            next_before: None,
            permission: None,
            question: None,
            queued_prompts: 0,
            laptop_action_required: false,
        }
    }

    fn with_companion(
        cx: &mut TestAppContext,
        test: impl FnOnce(&mut Companion, &mut Window, &mut Context<'_, Companion>),
    ) {
        cx.update(bruhs_ui::init);
        cx.add_empty_window().update(|w, cx| {
            let app = cx.new(|cx| {
                Companion::from_launch(Vault::new(DeviceStore, true), Ok((vec![], None)), w, cx)
            });
            app.update(cx, |s, cx| {
                s.show_thread(snapshot("first"), w, cx);
                test(s, w, cx);
            });
        });
    }

    #[gpui::test]
    fn dictation_cannot_follow_a_sidebar_switch(cx: &mut TestAppContext) {
        with_companion(cx, |s, w, cx| {
            let id = s.speech.gate.begin().unwrap();
            assert!(s.speech.gate.finish(id));
            s.speech.finishing = true;
            s.drafts.insert("second".into(), "Keep this".into());
            s.show_thread(snapshot("second"), w, cx);
            s.finish_dictation(id, Ok("private text".into()), w, cx);
            assert_eq!(s.draft.value(cx), "Keep this");
            assert!(!s.speech.finishing);
        });
    }

    #[gpui::test]
    fn dictation_permission_cannot_start_recording_in_the_reader(cx: &mut TestAppContext) {
        with_companion(cx, |s, w, cx| {
            let id = s.speech.gate.begin().unwrap();
            s.show_reader(
                Reader {
                    source: Source::Diff,
                    page: MobileTextPage {
                        text: String::new(),
                        offset: 0,
                        next_offset: None,
                        revision: "1".into(),
                        source_truncated: false,
                    },
                    previous: vec![],
                },
                w,
                cx,
            );
            assert!(!s.speech.gate.finish(id));
        });
    }

    #[gpui::test]
    fn dictation_keeps_the_draft_when_the_transcript_would_exceed_the_limit(
        cx: &mut TestAppContext,
    ) {
        with_companion(cx, |s, w, cx| {
            let original = "a".repeat(RESPONSE_BYTES - 3);
            s.draft.set_value(original.clone(), w, cx);
            let id = s.speech.gate.begin().unwrap();
            assert!(s.speech.gate.finish(id));
            s.finish_dictation(id, Ok("駅".into()), w, cx);
            assert_eq!(s.draft.value(cx).len(), original.len());
            assert!(s.status.is_some());
        });
    }

    #[gpui::test]
    fn dictation_leaves_the_caret_after_the_transcript(cx: &mut TestAppContext) {
        with_companion(cx, |s, w, cx| {
            s.draft.set_value("First line\n東京", w, cx);
            let id = s.speech.gate.begin().unwrap();
            assert!(s.speech.gate.finish(id));
            s.finish_dictation(id, Ok("駅".into()), w, cx);
            assert_eq!(s.draft.value(cx), "First line\n東京 駅");
            let TextField::Area(field) = &s.draft else {
                panic!("expected textarea")
            };
            assert_eq!(field.read(cx).cursor(), s.draft.value(cx).len());
        });
    }
}
