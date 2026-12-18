use super::{chat, Cancel, Handle};
use bruhs_desktop::capture_preferences::Preferences;
use bruhs_desktop::voice_capture::{
    self, sample, Cleanup, Destination, DictationPreferences, ShortcutMode, SkipCleanup,
    Transcription,
};
use chat::Speech;
use std::{
    future::Future,
    pin::Pin,
    sync::{mpsc, Arc},
    task::{Context, Poll},
    time::Duration,
};
use tokio::sync::{mpsc as events, oneshot, watch};

pub(super) fn service(runtime: Handle, preferences: Arc<Preferences>) -> chat::Dictation {
    #[cfg(target_os = "macos")]
    let settings = runtime.clone();
    let service = chat::Dictation::new(move |input| {
        Box::new(Session::start(
            runtime.clone(),
            &preferences,
            input,
            permission(),
            |mic| {
                voice_capture::capture_voice_until_stop(
                    mic.stop,
                    mic.started,
                    Duration::from_secs(300),
                    &mic.order,
                    mic.chunks,
                )
            },
        ))
    });
    #[cfg(target_os = "macos")]
    let service = service.with_settings(move || {
        settings.spawn(async {
            let _ = tokio::process::Command::new("/usr/bin/open")
                .arg(voice_capture::permission::MICROPHONE_SETTINGS_URL)
                .status()
                .await;
        });
    });
    service
}

pub(super) fn import(preferences: &Preferences) -> Option<chat::VoiceSettings> {
    let p = preferences.dictation_prefs.as_ref()?;
    Some(chat::VoiceSettings {
        model: p.model,
        language: p.language.clone(),
        microphone: p.microphone.clone(),
        microphone_order: p.microphone_order.clone(),
        shortcut_mode: match p.shortcut_mode {
            ShortcutMode::Auto => chat::ShortcutMode::Auto,
            ShortcutMode::Hold => chat::ShortcutMode::Hold,
            ShortcutMode::Toggle => chat::ShortcutMode::Toggle,
        },
        destination: match p.destination {
            Destination::Off => chat::VoiceDestination::Off,
            Destination::Local => chat::VoiceDestination::Local,
            Destination::Compatible => chat::VoiceDestination::Compatible,
            Destination::Cloud(provider) => chat::VoiceDestination::Cloud(provider),
        },
        cleanup: chat::VoiceCleanup {
            enabled: p.cleanup.enabled,
            custom: p.cleanup.custom,
            instructions: p.cleanup.instructions.clone(),
            correction_cue: p.cleanup.correction_cue.clone(),
            model: p.cleanup.model.clone(),
        },
        remote_model: p.remote_model.clone(),
        openrouter_model: p.openrouter_model.clone(),
        silence_filtering: p.silence_filtering,
        streaming: p.streaming,
        remove_filler_words: p.remove_filler_words,
        dictionary: p.dictionary.clone(),
    })
}

fn merged(
    base: Option<&DictationPreferences>,
    voice: &chat::VoiceSettings,
) -> DictationPreferences {
    let mut p = base.cloned().unwrap_or_default();
    p.model = voice.model;
    p.language.clone_from(&voice.language);
    p.microphone.clone_from(&voice.microphone);
    p.microphone_order.clone_from(&voice.microphone_order);
    p.shortcut_mode = match voice.shortcut_mode {
        chat::ShortcutMode::Auto => ShortcutMode::Auto,
        chat::ShortcutMode::Hold => ShortcutMode::Hold,
        chat::ShortcutMode::Toggle => ShortcutMode::Toggle,
    };
    p.destination = match voice.destination {
        chat::VoiceDestination::Off => Destination::Off,
        chat::VoiceDestination::Local => Destination::Local,
        chat::VoiceDestination::Compatible => Destination::Compatible,
        chat::VoiceDestination::Cloud(provider) => Destination::Cloud(provider),
    };
    p.cleanup = Cleanup {
        enabled: voice.cleanup.enabled,
        custom: voice.cleanup.custom,
        instructions: voice.cleanup.instructions.clone(),
        correction_cue: voice.cleanup.correction_cue.clone(),
        model: voice.cleanup.model.clone(),
    };
    p.remote_model.clone_from(&voice.remote_model);
    p.openrouter_model.clone_from(&voice.openrouter_model);
    p.silence_filtering = voice.silence_filtering;
    p.streaming = voice.streaming;
    p.remove_filler_words = voice.remove_filler_words;
    p.dictionary.clone_from(&voice.dictionary);
    p
}

pub(super) struct Devices {
    pub(super) runtime: Handle,
    pub(super) preferences: Arc<Preferences>,
}

fn message(event: Speech) -> String {
    match event {
        Speech::Denied(message) | Speech::Failed(message) => message,
        _ => "Microphone access is unavailable.".into(),
    }
}

impl chat::VoiceDevices for Devices {
    fn microphones(&self) -> Result<Vec<String>, String> {
        voice_capture::microphone_names()
    }

    fn record(
        &self,
        order: &[Option<String>],
        level: &chat::MicrophoneLevel,
        stop: mpsc::Receiver<bool>,
    ) -> Result<chat::TestRecording, String> {
        use std::sync::atomic::Ordering::Relaxed;
        self.runtime.block_on(permission()).map_err(message)?;
        let meter = sample::Meter::default();
        let clip = std::thread::scope(|scope| {
            let job = scope.spawn(|| sample::record(order, stop, &meter));
            while !job.is_finished() {
                level
                    .elapsed_ms
                    .store(meter.elapsed_ms.load(Relaxed), Relaxed);
                level
                    .peak_percent
                    .store(meter.peak_percent.load(Relaxed), Relaxed);
                std::thread::sleep(Duration::from_millis(45));
            }
            job.join()
                .map_err(|_| "The microphone test stopped unexpectedly.".to_owned())
        })??;
        Ok(chat::TestRecording {
            duration_ms: clip.duration_ms(),
            audio: Arc::new(clip),
        })
    }

    fn play(
        &self,
        recording: &chat::TestRecording,
        stop: mpsc::Receiver<()>,
    ) -> Result<(), String> {
        let clip = recording
            .audio
            .downcast_ref::<sample::Clip>()
            .cloned()
            .ok_or("This recording can no longer be played.")?;
        sample::play(clip, Arc::new(sample::Cursor::default()), stop)
    }

    fn transcribe_sample(
        &self,
        voice: &chat::VoiceSettings,
        model: &str,
    ) -> Result<String, String> {
        let prefs = merged(self.preferences.dictation_prefs.as_ref(), voice);
        prefs.selected_service()?;
        self.runtime.block_on(permission()).map_err(message)?;
        let wav = voice_capture::record_microphone_sample(
            &prefs.ordered_microphones(),
            Duration::from_secs(2),
        )?;
        let text_model = self.preferences.text_model(None, model);
        let reply = self.runtime.block_on(prefs.transcribe(
            wav,
            Transcription {
                project: None,
                project_name: None,
                text_model: &text_model,
                draft: Default::default(),
                cleanup_started: None,
            },
            |req| async move {
                bruhs_core::voice_dictionary::execute(req)
                    .await
                    .unwrap_or_default()
            },
        ))?;
        Ok(match reply.warning {
            Some(warning) if !reply.text.trim().is_empty() => format!("{} ({warning})", reply.text),
            _ => reply.text,
        })
    }
}

async fn permission() -> Result<(), Speech> {
    #[cfg(target_os = "macos")]
    {
        use voice_capture::permission::{request, AccessError};
        request().await.map_err(|error| match error {
            AccessError::Denied => Speech::Denied(error.to_string()),
            _ => Speech::Failed(error.to_string()),
        })?;
    }
    Ok(())
}

struct Microphone {
    stop: mpsc::Receiver<bool>,
    started: oneshot::Sender<()>,
    order: Vec<Option<String>>,
    chunks: Option<events::Sender<Vec<u8>>>,
}

enum Progress {
    Status(Speech),
    Cleaning(SkipCleanup),
}

struct Session {
    stop: Option<mpsc::Sender<bool>>,
    skip: Option<SkipCleanup>,
    progress: events::Receiver<Progress>,
    task: Pin<Box<dyn Future<Output = Result<voice_capture::Transcript, Speech>>>>,
}

impl Session {
    fn start(
        runtime: Handle,
        settings: &Preferences,
        input: chat::DictationInput<'_>,
        access: impl Future<Output = Result<(), Speech>> + 'static,
        capture: impl FnOnce(Microphone) -> Result<Vec<u8>, String> + Send + 'static,
    ) -> Self {
        let preferences = merged(settings.dictation_prefs.as_ref(), input.voice);
        let project = input.project.map(str::to_owned);
        let text_model = settings.text_model(input.project, input.model);
        let draft = if preferences.cleanup.enabled {
            bruhs_core::dictation_cleanup::DraftContext::around(input.draft, input.selection)
        } else {
            Default::default()
        };
        let (stop, receiver) = mpsc::channel();
        let (updates, progress) = events::channel(4);
        let task = Box::pin(async move {
            preferences
                .selected_service()
                .map_err(|message| Speech::Failed(message.into()))?;
            access.await?;
            let (started, ready) = oneshot::channel();
            let (chunks, worker) = if preferences.streaming
                && preferences.destination == Destination::Local
            {
                let (chunks, audio) = events::channel(1);
                let worker = runtime.spawn(preview(audio, preferences.options(), updates.clone()));
                (Some(chunks), Some(worker))
            } else {
                (None, None)
            };
            let _cancel_preview = worker.as_ref().map(|job| Cancel(job.abort_handle()));
            let mic = Microphone {
                stop: receiver,
                started,
                order: preferences.ordered_microphones(),
                chunks,
            };
            let audio = runtime.spawn_blocking(move || capture(mic));
            if ready.await.is_ok() {
                let _ = updates.send(Progress::Status(Speech::Recording)).await;
            }
            let wav = audio
                .await
                .map_err(|e| Speech::Failed(format!("Microphone worker stopped: {e}")))?
                .map_err(Speech::Failed)?;
            let _ = updates.send(Progress::Status(Speech::Transcribing)).await;
            if let Some(worker) = worker {
                let _ = worker.await;
            }
            let transcription = runtime.spawn(async move {
                let (started, signal) = oneshot::channel();
                let cleanup = preferences.cleanup.enabled;
                let info = Transcription {
                    project: project.as_deref(),
                    project_name: project
                        .as_deref()
                        .and_then(|p| std::path::Path::new(p).file_name()?.to_str()),
                    text_model: &text_model,
                    draft,
                    cleanup_started: cleanup.then_some(started),
                };
                let result = preferences.transcribe(wav, info, |req| async move {
                    bruhs_core::voice_dictionary::execute(req)
                        .await
                        .unwrap_or_default()
                });
                tokio::pin!(result);
                tokio::select! {
                    result = &mut result => result,
                    ready = signal, if cleanup => {
                        if let Ok(skip) = ready {
                            let _ = updates.send(Progress::Cleaning(skip)).await;
                        }
                        result.await
                    }
                }
            });
            let _cancel = Cancel(transcription.abort_handle());
            transcription
                .await
                .map_err(|e| Speech::Failed(format!("Transcription worker stopped: {e}")))?
                .map_err(Speech::Failed)
        });
        Self {
            stop: Some(stop),
            skip: None,
            progress,
            task,
        }
    }
}

async fn preview(
    audio: events::Receiver<Vec<u8>>,
    options: bruhs_models::local_tools::DictationOptions,
    updates: events::Sender<Progress>,
) {
    let (sender, mut words) = watch::channel(String::new());
    let decoder = voice_capture::preview::transcribe(audio, options, sender);
    tokio::pin!(decoder);
    loop {
        tokio::select! {
            () = &mut decoder => break,
            changed = words.changed() => {
                if changed.is_err() { break; }
                let text = words.borrow_and_update().clone();
                let _ = updates.try_send(Progress::Status(Speech::Preview(text)));
            }
        }
    }
}

impl chat::Recording for Session {
    fn stop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(true);
        }
    }

    fn skip_cleanup(&mut self) {
        if let Some(skip) = self.skip.take() {
            let _ = skip.send(());
        }
    }

    fn poll(&mut self, cx: &mut Context<'_>) -> Poll<Speech> {
        match self.task.as_mut().poll(cx) {
            Poll::Ready(Ok(transcript)) => Poll::Ready(match transcript.warning {
                Some(message) => Speech::Warning {
                    text: transcript.text,
                    message: message.into(),
                },
                None => Speech::Text(transcript.text),
            }),
            Poll::Ready(Err(event)) => Poll::Ready(event),
            Poll::Pending => match self.progress.poll_recv(cx) {
                Poll::Ready(Some(Progress::Status(event))) => Poll::Ready(event),
                Poll::Ready(Some(Progress::Cleaning(skip))) => {
                    self.skip = Some(skip);
                    Poll::Ready(Speech::Cleaning)
                }
                _ => Poll::Pending,
            },
        }
    }
}

#[cfg(test)]
#[path = "dictation_tests.rs"]
mod tests;
