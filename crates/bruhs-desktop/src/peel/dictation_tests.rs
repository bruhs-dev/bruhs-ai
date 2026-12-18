use super::*;
use bruhs_models::logic::wav::encode_wav_16bit_mono;
use peel::{App, Control, Input, Session as Ui};
use std::{
    env, fs,
    io::{Read, Write},
    net::TcpListener,
    process::Command,
    time::Instant,
};

fn until<A: App>(app: &mut Ui<A>, ready: impl Fn(&Ui<A>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        app.poll_local(|| {});
        if ready(app) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "dictation timed out: {:?}",
            app.node("dictation-detail").map(|node| node.control.name())
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn draft(app: &Ui<impl App>) -> &str {
    let Control::Editor { value, .. } = &app.node("draft").expect("composer").control else {
        panic!("missing draft")
    };
    value
}

#[test]
fn dictation_loopback_cancel_insert_and_reopen() {
    const CHILD: &str = "BRUHS_PEEL_TEST_MIC";
    if env::var_os(CHILD).is_none() {
        let root = bruhs_os::temp::tempdir().unwrap();
        let token = root.path().join("token");
        fs::write(&token, "c".repeat(64)).unwrap();
        let host = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut child = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "dictation::tests::dictation_loopback_cancel_insert_and_reopen",
                "--nocapture",
            ])
            .env_clear()
            .current_dir(root.path())
            .env(CHILD, "1")
            .env(
                "BRUHS_DESKTOP_STATE_FILE",
                root.path().join("desktop-state.json"),
            )
            .env("PATH", root.path())
            .env("HOME", root.path())
            .env("XDG_DATA_HOME", root.path())
            .env(
                "BRUHS_CAPTURE_URL",
                format!("http://{}", host.local_addr().unwrap()),
            )
            .env("BRUHS_CAPTURE_TOKEN_FILE", token)
            .env("BRUHS_SERVER_URL", "http://127.0.0.1:0")
            .spawn()
            .unwrap();
        host.set_nonblocking(true).unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut calls = 0;
        loop {
            if let Ok((mut socket, _)) = host.accept() {
                calls += 1;
                socket.set_nonblocking(false).unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let wav = encode_wav_16bit_mono(&[0., 0.25, -0.5, 0.], 16000).unwrap();
                let mut bytes = Vec::new();
                let mut buf = [0; 1024];
                loop {
                    let n = socket.read(&mut buf).unwrap();
                    assert!(n > 0 && bytes.len() < 16384);
                    bytes.extend_from_slice(&buf[..n]);
                    if let Some(end) = bytes.windows(4).position(|v| v == b"\r\n\r\n") {
                        if bytes.len() >= end + 4 + wav.len() {
                            let head = std::str::from_utf8(&bytes[..end]).unwrap();
                            let path = head.lines().next().unwrap();
                            let (route, model, language) = match calls {
                                1 => ("/dictation", None, Some("en")),
                                2 | 3 => ("/dictation", None, Some("ja")),
                                4 => ("/dictation/compatible", Some("fixture"), Some("ja")),
                                5 => (
                                    "/dictation/cloud/openrouter/transcribe",
                                    Some("nvidia/parakeet-tdt-0.6b-v3"),
                                    None,
                                ),
                                6 => (
                                    "/dictation/cloud/openrouter/transcribe",
                                    Some("cohere/transcribe-2"),
                                    Some("ja"),
                                ),
                                7 => ("/dictation", None, Some("fr")),
                                _ => panic!("unexpected request"),
                            };
                            let target = path
                                .strip_prefix("POST ")
                                .unwrap()
                                .split_once(' ')
                                .unwrap()
                                .0;
                            let url =
                                reqwest::Url::parse(&format!("http://localhost{target}")).unwrap();
                            assert_eq!(url.path(), route);
                            for (key, expected) in [("remote_model", model), ("language", language)]
                            {
                                let mut values = url.query_pairs().filter(|(name, _)| name == key);
                                assert_eq!(
                                    values.next().map(|(_, v)| v).as_deref(),
                                    expected,
                                    "{path}"
                                );
                                assert!(values.next().is_none(), "duplicate {key} in {path}");
                            }
                            if calls > 1 {
                                for pair in ["model=large_v3_turbo", "silence_filtering=true"] {
                                    assert!(path.contains(pair), "{path}");
                                }
                                assert!(path.contains(if calls == 2 {
                                    "client_filters_text=false"
                                } else {
                                    "client_filters_text=true"
                                }));
                            }
                            println!("Synthetic capture request {calls} {path}");
                            assert_eq!(&bytes[end + 4..], wav);
                            break;
                        }
                    }
                }
                let json = if calls == 2 {
                    r#"{"text":"partial","model":"large_v3_turbo"}"#
                } else {
                    r#"{"text":"green pear","model":"tiny_en"}"#
                };
                write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json}",json.len()).unwrap();
            }
            if let Some(status) = child.try_wait().unwrap() {
                assert!(status.success());
                assert_eq!(calls, if cfg!(unix) { 7 } else { 6 });
                break;
            }
            if Instant::now() > deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("dictation child timed out");
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        return;
    }
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let root = env::current_dir().unwrap();
    let (notify, received) = mpsc::channel();
    let open = || {
        let handle = runtime.handle().clone();
        let sent = notify.clone();
        let voice = chat::Dictation::new(move |input| {
            let sender = sent.clone();
            Box::new(Session::start(
                handle.clone(),
                &Preferences::default(),
                input,
                std::future::ready(Ok(())),
                move |mic| {
                    mic.started.send(()).expect("microphone ready");
                    let save = mic.stop.recv_timeout(Duration::from_secs(5)) == Ok(true);
                    sender.send(save).expect("record stop decision");
                    if !save {
                        return Err("cancelled".into());
                    }
                    Ok(encode_wav_16bit_mono(&[0., 0.25, -0.5, 0.], 16000).expect("fixture WAV"))
                },
            ))
        });
        let model = chat::desktop_with_files(
            Some(&root),
            Some(&root),
            "codex/fixture".into(),
            |_| panic!("catalog"),
            None,
            chat::DesktopServices::new(super::super::file_store(Default::default()), voice),
            |_| panic!("unexpected provider turn"),
        )
        .unwrap();
        Ui::new(model, 1280., 740.)
    };
    let mut ui = open();
    let original = "a 🍊 z";
    assert!(ui.input("draft", Input::Edit(original.to_owned())));
    for save in [false, true] {
        assert!(
            ui.input_with_selection("dictate", Input::Activate, |_| Some((
                original.to_owned(),
                2..6
            )))
        );
        until(&mut ui, |app| app.node("dictation-stop").is_some());
        if save {
            assert!(ui.input("dictation-stop", Input::Activate));
        } else {
            assert!(ui.dismiss_dialog());
        }
        assert_eq!(received.recv_timeout(Duration::from_secs(5)).unwrap(), save);
        until(&mut ui, |app| app.dialog_bounds().is_none());
        assert_eq!(draft(&ui), if save { "a green pear z" } else { original });
    }
    drop(ui);
    let restored = open();
    assert_eq!(draft(&restored), "a green pear z");
    assert!(restored.dialog_bounds().is_none());
    drop(restored);
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(12), async {
            configured_routes(&root).await;
            #[cfg(unix)]
            skip_cleanup(&root).await;
        })
        .await
        .unwrap();
    });
}

async fn next(session: &mut Session) -> Speech {
    use chat::Recording;
    std::future::poll_fn(|cx| session.poll(cx)).await
}

async fn configured_routes(root: &std::path::Path) {
    use chat::Recording;
    use serde_json::json;
    let project = root.to_str().unwrap();
    let profile = root.join("desktop-state.json");
    let mut prefs = json!({
        "dictation_prefs":{
            "streaming":true, "language":"ja",
            "remote_model":"fixture",
            "model":"large_v3_turbo", "silence_filtering":true,
            "microphone_order":["Studio","Desk","Studio"],
            "dictionary":{"Global":["pear"]},
            "project_dictionaries":{(project):{"Project":["pear"]}}
        },
        "text_generation_model":"automatic",
        "project_defaults":{(project):{"text_generation_model":"local"}}
    });
    for (destination, model) in [
        (json!("local"), ""),
        (json!("compatible"), ""),
        (json!({"cloud":"openrouter"}), "nvidia/parakeet-tdt-0.6b-v3"),
        (json!({"cloud":"openrouter"}), "cohere/transcribe-2"),
    ] {
        let local = destination == "local";
        let voice = &mut prefs["dictation_prefs"];
        voice["destination"] = destination;
        voice["openrouter_model"] = json!(model);
        voice["cleanup"] = json!({"enabled":local});
        fs::write(&profile, prefs.to_string()).unwrap();
        let settings = Preferences::load();
        let voice = super::import(&settings).unwrap();
        let input = chat::DictationInput {
            model: "codex/fixture",
            project: Some(project),
            draft: "a 🍊 z",
            selection: 2..6,
            voice: &voice,
        };
        assert_eq!(settings.text_model(input.project, input.model), "local");
        let (go, wait) = mpsc::channel();
        let mut session = Session::start(
            Handle::current(),
            &settings,
            input,
            std::future::ready(Ok(())),
            move |mic| {
                assert_eq!(
                    mic.order,
                    [Some("Studio".into()), Some("Desk".into()), None]
                );
                assert_eq!(mic.chunks.is_some(), local);
                mic.started.send(()).unwrap();
                wait.recv_timeout(Duration::from_secs(4)).unwrap();
                let wav = encode_wav_16bit_mono(&[0., 0.25, -0.5, 0.], 16000).unwrap();
                if let Some(chunks) = &mic.chunks {
                    chunks.blocking_send(wav.clone()).unwrap();
                }
                assert_eq!(mic.stop.recv_timeout(Duration::from_secs(4)), Ok(true));
                Ok(wav)
            },
        );
        assert!(matches!(next(&mut session).await, Speech::Recording));
        go.send(()).unwrap();
        if local {
            assert!(matches!(next(&mut session).await, Speech::Preview(text) if text=="partial"));
        }
        session.stop();
        let mut result = next(&mut session).await;
        if matches!(result, Speech::Transcribing) {
            result = next(&mut session).await;
        }
        if matches!(result, Speech::Cleaning) {
            result = next(&mut session).await;
        }
        if local {
            assert!(matches!(result, Speech::Warning {text,..} if text=="green Project"));
        } else {
            assert!(matches!(result, Speech::Text(text) if text=="green Project"));
        }
        prefs = serde_json::from_slice(&fs::read(&profile).unwrap()).unwrap();
        assert_eq!(prefs["dictation_prefs"]["language"], "ja");
    }
}

#[test]
fn dictation_invalid_destination_fails_before_permission_or_recording() {
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        for value in ["off", "compatible"] {
            let prefs = serde_json::from_value(
                serde_json::json!({"dictation_prefs":{"destination":value}}),
            )
            .unwrap();
            let voice = super::import(&prefs).unwrap();
            let mut session = Session::start(
                Handle::current(),
                &prefs,
                chat::DictationInput {
                    project: None,
                    model: "codex/fixture",
                    draft: "",
                    selection: 0..0,
                    voice: &voice,
                },
                async { panic!("permission requested") },
                |_| panic!("unexpected recording"),
            );
            assert!(matches!(next(&mut session).await, Speech::Failed(_)));
        }
    });
}

#[cfg(unix)]
async fn skip_cleanup(root: &std::path::Path) {
    use chat::Recording;
    use std::os::unix::fs::PermissionsExt;
    let cli = root.join("claude");
    fs::write(
        &cli,
        r#"#!/bin/sh
printf '%s\n' "$@" > "$HOME/pending"
/bin/mv "$HOME/pending" "$HOME/arguments"
exec /bin/sleep 20
"#,
    )
    .unwrap();
    fs::set_permissions(&cli, fs::Permissions::from_mode(0o700)).unwrap();
    let settings = serde_json::from_value(serde_json::json!({
        "dictation_prefs":{
            "model":"large_v3_turbo","silence_filtering":true,"language":"fr",
            "cleanup":{"enabled":true}
        },
        "text_generation_model":"claude-sonnet-4-6"
    }))
    .unwrap();
    let voice = super::import(&settings).unwrap();
    let mut session = Session::start(
        Handle::current(),
        &settings,
        chat::DictationInput {
            model: "codex/fixture",
            project: None,
            draft: "before 🍊 after",
            selection: 7..11,
            voice: &voice,
        },
        std::future::ready(Ok(())),
        |mic| {
            mic.started.send(()).unwrap();
            assert_eq!(mic.stop.recv_timeout(Duration::from_secs(4)), Ok(true));
            Ok(encode_wav_16bit_mono(&[0., 0.25, -0.5, 0.], 16000).unwrap())
        },
    );
    assert!(matches!(next(&mut session).await, Speech::Recording));
    session.stop();
    assert!(matches!(next(&mut session).await, Speech::Transcribing));
    assert!(matches!(next(&mut session).await, Speech::Cleaning));
    let args = loop {
        if let Ok(text) = fs::read_to_string(root.join("arguments")) {
            if text.ends_with('\n') {
                break text;
            }
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    let prompt: serde_json::Value = serde_json::from_str(args.lines().last().unwrap()).unwrap();
    assert_eq!(prompt["draft_before"], "before ");
    assert_eq!(prompt["draft_after"], " after");
    assert_eq!(prompt["transcript"], "green pear");
    session.skip_cleanup();
    assert!(matches!(next(&mut session).await, Speech::Text(text) if text=="green pear"));
}

#[test]
fn voice_settings_import_the_profile_and_override_only_their_own_fields() {
    let settings: Preferences = serde_json::from_value(serde_json::json!({
        "dictation_prefs":{
            "destination":{"cloud":"openrouter"}, "openrouter_model":"cohere/transcribe-2",
            "language":"ja", "shortcut_mode":"toggle", "transcription_environment":"remote",
            "microphone_order":["Studio",null], "cleanup":{"enabled":true,"model":"local"},
            "dictionary":{"Global":["pear"]},
            "project_dictionaries":{"/tmp/project":{"Project":["pear"]}}
        }
    }))
    .unwrap();
    let profile = settings.dictation_prefs.as_ref().unwrap();
    let mut voice = super::import(&settings).unwrap();
    assert_eq!(voice.shortcut_mode, chat::ShortcutMode::Toggle);
    assert_eq!(super::merged(Some(profile), &voice), *profile);
    voice.language = Some("fr".into());
    voice.destination = chat::VoiceDestination::Local;
    voice.shortcut_mode = chat::ShortcutMode::Hold;
    let merged = super::merged(Some(profile), &voice);
    assert_eq!(merged.language.as_deref(), Some("fr"));
    assert_eq!(merged.destination, Destination::Local);
    assert_eq!(merged.shortcut_mode, ShortcutMode::Hold);
    assert_eq!(merged.transcription_environment.as_deref(), Some("remote"));
    assert_eq!(merged.project_dictionaries, profile.project_dictionaries);
    assert!(super::import(&Preferences::default()).is_none());
}
