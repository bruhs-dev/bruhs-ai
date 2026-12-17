use super::{chat, Cancel, Handle};
use bruhs_desktop::capture_preferences::Preferences;
use bruhs_desktop::voice_capture::{self, Destination, SkipCleanup, Transcription};
use chat::Speech;
use std::{
    future::Future,
    pin::Pin,
    sync::mpsc,
    task::{Context, Poll},
    time::Duration,
};
use tokio::sync::{mpsc as events, oneshot, watch};

pub(super) fn service(runtime: Handle, preferences: Preferences) -> chat::Dictation {
    #[cfg(target_os = "macos")]
    let settings = runtime.clone();
    let mode = preferences
        .dictation_prefs
        .as_ref()
        .map(|p| p.shortcut_mode)
        .unwrap_or_default();
    let destination = preferences
        .dictation_prefs
        .as_ref()
        .map(|p| p.destination)
        .unwrap_or_default();
    let service = chat::Dictation::new(
        destination.action(),
        match destination {
            Destination::Local => "Mic",
            Destination::Off => "Off",
            Destination::Cloud(_) => "Cloud",
            Destination::Compatible => "Server",
        },
        destination != Destination::Off,
        move |input| {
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
        },
    )
    .with_stop_on_release(move |elapsed| mode.stops_on_release(elapsed));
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
        let preferences = settings.dictation_prefs.clone().unwrap_or_default();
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
