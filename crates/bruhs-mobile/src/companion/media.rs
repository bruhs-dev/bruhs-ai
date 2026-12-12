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
            super::navigation::icon_button(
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
                    if !s.speech.gate.current(id) {
                        return;
                    }
                    s.speech.finishing = false;
                    match result {
                        Ok(text) => {
                            let current = s.draft.value(cx);
                            let join =
                                if current.is_empty() || current.ends_with(char::is_whitespace) {
                                    ""
                                } else {
                                    " "
                                };
                            s.draft.set_value(format!("{current}{join}{text}"), w, cx);
                            s.save_draft(cx);
                        }
                        Err(e) => s.status = Some((BannerTone::Error, e.message)),
                    }
                    cx.notify();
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
