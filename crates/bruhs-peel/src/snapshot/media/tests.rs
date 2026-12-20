use super::super::{decode, prose};
use super::*;
use crate::EpochMs;
use peel::{Control, Input, Session};
use serde_json::json;
use std::sync::Mutex;

type Asked = Arc<Mutex<Vec<(String, Option<String>)>>>;

struct Host {
    asked: Asked,
    answer: Result<Vec<u8>, String>,
}

impl MediaHost for Host {
    fn image(&self, src: &str, project: Option<&str>) -> Result<Vec<u8>, String> {
        self.asked
            .lock()
            .unwrap()
            .push((src.to_owned(), project.map(str::to_owned)));
        self.answer.clone()
    }

    fn media(&self, src: &str, project: Option<&str>, kind: MediaKind) -> Result<Vec<u8>, String> {
        assert_eq!(kind, MediaKind::Audio);
        self.image(src, project)
    }

    fn captions(&self, src: &str, project: Option<&str>) -> Result<Vec<u8>, String> {
        self.asked
            .lock()
            .unwrap()
            .push((src.to_owned(), project.map(str::to_owned)));
        if src == "sub0.vtt" {
            return Err("Missing track".into());
        }
        Ok(b"WEBVTT\n\n".to_vec())
    }

    fn external_media(&self, src: &str, kind: MediaKind) -> Result<Vec<u8>, String> {
        assert!(matches!(kind, MediaKind::Pdf | MediaKind::Video));
        self.image(src, None)
    }

    fn external_image(&self, src: &str) -> Result<Vec<u8>, String> {
        self.image(src, None)
    }
}

fn session(answer: Result<Vec<u8>, String>) -> (Session<Sidebar>, Asked) {
    with_threads(
        answer,
        json!([{"id":"a","title":"One","project_name":"","messages":[
            {"role":"user","content":"Chart it"},
            {"role":"assistant","content":"Here is the chart.\n\n![Sales chart](/tmp/chart.png)\n\nThat is all."}
        ]}]),
    )
}

fn with_threads(
    answer: Result<Vec<u8>, String>,
    threads: serde_json::Value,
) -> (Session<Sidebar>, Asked) {
    let bytes = serde_json::to_vec(&json!({ "threads": threads })).unwrap();
    let mut model = decode(&bytes, EpochMs::new(0).unwrap()).unwrap();
    let asked = Arc::default();
    model.layout.pictures.host = Some(Arc::new(Host {
        asked: Arc::clone(&asked),
        answer,
    }));
    (Session::new(model, 1024., 650.), asked)
}

fn document(ui: &Session<Sidebar>) -> peel::TextSnapshot {
    let Control::Document { text, .. } = &ui.node("reply").expect("visible reply").control else {
        panic!("expected transcript")
    };
    text.clone()
}

fn transcript(ui: &Session<Sidebar>) -> String {
    let Control::Document { text, reveals, .. } = &ui.node("reply").expect("visible reply").control
    else {
        panic!("expected transcript")
    };
    prose(text, reveals)
}

fn pictures(ui: &Session<Sidebar>) -> Vec<(String, u16, u16)> {
    let text = document(ui);
    let all = text.text();
    text.runs()
        .iter()
        .filter_map(|run| match run.paragraph?.decoration? {
            TextDecoration::Image { height, gap, .. }
                if !all[run.bytes.clone()].trim().is_empty() =>
            {
                Some((all[run.bytes.clone()].to_owned(), height, gap))
            }
            _ => None,
        })
        .collect()
}

fn load(ui: &mut Session<Sidebar>) -> usize {
    let mut ran = 0;
    for request in ui.take_requests() {
        if request.key() == Some(LOADS) {
            ran += 1;
            if let Some(done) = request.run() {
                ui.complete(done);
            }
        }
    }
    ran
}

#[test]
fn response_images_load_through_the_media_host_and_draw_below_their_caption() {
    let (mut ui, asked) = session(Ok(b"chart-image-bytes".to_vec()));
    let before = transcript(&ui);
    assert!(
        before.contains("Here is the chart.\nSource\nSales chart\nThat is all."),
        "{before}"
    );
    assert!(pictures(&ui).is_empty());
    assert_eq!(load(&mut ui), 1);
    assert_eq!(
        *asked.lock().unwrap(),
        vec![("/tmp/chart.png".to_owned(), None)]
    );
    assert_eq!(pictures(&ui), vec![("Sales chart".to_owned(), BOX, GAP)]);
    assert!(transcript(&ui).contains("Sales chart\nThat is all."));
    assert_eq!(load(&mut ui), 0, "a shown image is not read again");
}

#[test]
fn a_refused_response_image_keeps_its_caption_and_says_why() {
    let reason = "Response media must belong to this project or Bruhs attachments.";
    let (mut ui, _) = session(Err(reason.into()));
    assert_eq!(load(&mut ui), 1);
    assert!(pictures(&ui).is_empty());
    let text = transcript(&ui);
    assert!(
        text.contains(&format!("Sales chart\n{reason}\nThat is all.")),
        "{text}"
    );
}

fn two_threads(answer: Result<Vec<u8>, String>) -> (Session<Sidebar>, Asked) {
    with_threads(
        answer,
        json!([
            {"id":"a","title":"One","project_name":"","messages":[
                {"role":"user","content":"Chart it"},
                {"role":"assistant","content":"![Sales chart](/tmp/chart.png)"}
            ]},
            {"id":"b","title":"Two","project_name":"","messages":[
                {"role":"user","content":"Hello"},
                {"role":"assistant","content":"Hi."}
            ]}
        ]),
    )
}

fn shown(ui: &Session<Sidebar>) -> Option<DocumentImage> {
    document(ui)
        .runs()
        .iter()
        .find_map(|run| match run.paragraph?.decoration? {
            TextDecoration::Image { image, .. } => Some(image),
            _ => None,
        })
}

#[test]
fn reopening_a_thread_retries_an_image_that_failed_to_load() {
    let (mut ui, asked) = two_threads(Err("This media is missing.".into()));
    assert_eq!(load(&mut ui), 1);
    assert!(transcript(&ui).contains("This media is missing."));
    assert!(ui.input("threads", Input::Open(1)));
    assert_eq!(load(&mut ui), 0);
    assert!(ui.input("threads", Input::Open(0)));
    assert_eq!(load(&mut ui), 1, "the failed image is read again");
    assert_eq!(asked.lock().unwrap().len(), 2);
}

#[test]
fn leaving_a_thread_frees_its_images_and_returning_reads_them_again() {
    let (mut ui, asked) = two_threads(Ok(b"freed-when-the-thread-closes".to_vec()));
    assert_eq!(load(&mut ui), 1);
    let image = shown(&ui).expect("a drawn image");
    assert!(image.bytes().is_some());
    assert!(ui.input("threads", Input::Open(1)));
    assert_eq!(image.bytes(), None, "the closed thread's image is released");
    assert!(ui.input("threads", Input::Open(0)));
    assert!(shown(&ui).is_none());
    assert_eq!(load(&mut ui), 1);
    let again = shown(&ui).expect("the image again");
    assert_eq!(
        again.bytes().as_deref(),
        Some(&b"freed-when-the-thread-closes"[..])
    );
    assert_eq!(asked.lock().unwrap().len(), 2);
}

#[test]
fn media_captions_prefer_the_title_then_the_file_name() {
    let titled = MediaBlock {
        title: " Revenue ".into(),
        src: "/a/b.png".into(),
        ..MediaBlock::default()
    };
    assert_eq!(caption(&titled), "Revenue");
    let bare = MediaBlock {
        src: "/a/b/clip.mp4".into(),
        ..MediaBlock::default()
    };
    assert_eq!(caption(&bare), "clip.mp4");
}

#[test]
fn external_images_wait_for_an_explicit_request() {
    let (mut ui, asked) = with_threads(
        Ok(b"remote-chart".to_vec()),
        json!([{"id":"a","title":"One","project_name":"","messages":[
            {"role":"assistant","content":"![Private chart](https://example.com/chart.png)"}
        ]}]),
    );
    assert_eq!(
        load(&mut ui),
        0,
        "external image reached the media host without consent"
    );
    assert!(asked.lock().unwrap().is_empty());
    assert!(transcript(&ui).contains("Load external media"));
}

#[test]
fn windows_do_not_share_response_images() {
    let (mut first, _) = session(Ok(b"first window".to_vec()));
    assert_eq!(load(&mut first), 1);
    let (mut second, _) = session(Ok(b"second window".to_vec()));
    assert!(
        shown(&second).is_none(),
        "a new window inherited another window's image"
    );
    assert_eq!(load(&mut second), 1);
    assert_eq!(
        shown(&second).unwrap().bytes().as_deref(),
        Some(&b"second window"[..])
    );
    assert_eq!(
        shown(&first).unwrap().bytes().as_deref(),
        Some(&b"first window"[..])
    );
}

#[test]
fn leaving_a_thread_discards_in_flight_images() {
    let (mut ui, _) = two_threads(Ok(b"stale chart".to_vec()));
    let stale = ui
        .take_requests()
        .into_iter()
        .find(|r| r.key() == Some(LOADS))
        .unwrap()
        .run()
        .unwrap();
    assert!(ui.input("threads", Input::Open(1)));
    ui.complete(stale);
    assert!(ui.input("threads", Input::Open(0)));
    assert!(
        shown(&ui).is_none(),
        "stale image was restored after switching conversations"
    );
    assert_eq!(load(&mut ui), 1);
}

#[test]
fn finishing_a_stream_makes_its_images_available() {
    let mut history = History::default();
    history.begin("chart".into(), vec![]);
    history.apply(crate::chat::Event::Text(
        "![Sales chart](/tmp/chart.png)".into(),
    ));
    history.snapshot(None);
    history.finish(false, None);
    let mut model = decode(
        br#"{"threads":[{"id":"a","title":"One","project_name":"","messages":[]}]}"#,
        EpochMs::new(0).unwrap(),
    )
    .unwrap();
    model.threads.get_mut(&model.current).unwrap().reply = history;
    model.layout.pictures.host = Some(Arc::new(Host {
        asked: Arc::default(),
        answer: Ok(b"streamed bytes".to_vec()),
    }));
    let mut ui = Session::new(model, 1024., 650.);
    assert_eq!(
        load(&mut ui),
        1,
        "stream completion did not request the new image"
    );
    assert!(shown(&ui).is_some());
}

#[test]
fn closing_one_window_keeps_shared_bytes_alive_in_the_other() {
    let first = DocumentImage::new(Arc::from(&b"shared chart"[..])).unwrap();
    let second = DocumentImage::new(Arc::from(&b"shared chart"[..])).unwrap();
    first.release();
    assert!(
        second.bytes().is_some(),
        "another window still needs these image bytes"
    );
    second.release();
    assert!(second.bytes().is_none());
}

fn image_link(ui: &Session<Sidebar>, title: &str) -> u64 {
    let Control::Document { actions, .. } = &ui.node("reply").unwrap().control else {
        panic!("transcript")
    };
    actions
        .iter()
        .find(|a| a.name == title)
        .unwrap_or_else(|| panic!("missing {title}"))
        .id()
}

#[test]
fn approving_one_preview_does_not_approve_other_images_or_reopened_threads() {
    let (mut ui, asked) = with_threads(
        Ok(b"external chart".to_vec()),
        json!([{"id":"a","title":"One","project_name":"","messages":[
            {"role":"assistant","content":"![First](https://example.com/chart.png)\n\n![Second](https://example.com/chart.png)"}
        ]},{"id":"b","title":"Two","project_name":"","messages":[]}]),
    );
    let source = image_link(&ui, "Source · First");
    let stale = image_link(&ui, "Load external media · First");
    assert!(ui.input("reply", Input::Open(source)));
    assert!(transcript(&ui).contains("Preview\nhttps://example.com/chart.png"));
    assert_eq!(load(&mut ui), 0);
    let preview = image_link(&ui, "Preview · First");
    assert!(ui.input("reply", Input::Open(preview)));
    let _ = ui.input("reply", Input::Open(stale));
    assert_eq!(load(&mut ui), 0);
    let first = image_link(&ui, "Load external media · First");
    assert!(ui.input("reply", Input::Open(first)));
    assert_eq!(load(&mut ui), 1);
    assert_eq!(pictures(&ui), vec![("First".into(), BOX, GAP)]);
    assert_eq!(transcript(&ui).matches("Load external media").count(), 1);
    let other = image_link(&ui, "Load external media · Second");
    assert!(ui.input("threads", Input::Open(1)));
    assert!(ui.input("threads", Input::Open(0)));
    let _ = ui.input("reply", Input::Open(other));
    assert_eq!(load(&mut ui), 0);
    assert_eq!(transcript(&ui).matches("Load external media").count(), 2);
    assert_eq!(
        *asked.lock().unwrap(),
        vec![("https://example.com/chart.png".into(), None)]
    );
}

#[test]
fn image_download_uses_the_displayed_bytes_and_the_native_destination() {
    let (mut ui, asked) = session(Ok(b"original chart".to_vec()));
    assert_eq!(load(&mut ui), 1);
    let dir = bruhs_os::temp::tempdir().unwrap();
    let target = dir.path().join("selected.png");
    for chosen in [vec![], vec![target.clone()]] {
        let action = image_link(&ui, "Download · Sales chart");
        assert!(ui.input("reply", Input::Open(action)));
        let prompt = ui.take_file_prompt().unwrap();
        assert_eq!(prompt.suggested_name.as_deref(), Some("chart.png"));
        let cancelled = chosen.is_empty();
        assert!(ui.complete(prompt.finish(Ok(chosen)).unwrap()));
        let mut saves = 0;
        for request in ui.take_requests() {
            if request.key() == Some(SAVE) {
                saves += 1;
                assert!(ui.complete(request.run().unwrap()));
            }
        }
        assert_eq!(saves, usize::from(!cancelled));
        assert_eq!(target.exists(), !cancelled);
    }
    assert_eq!(std::fs::read(target).unwrap(), b"original chart");
    assert_eq!(asked.lock().unwrap().len(), 1);
    assert_eq!(
        download_name("https://example.com/path/chart.png?token=unused#extra"),
        "chart.png"
    );
    assert_eq!(
        download_name("https://example.com/trick.png.command"),
        "image"
    );
}

#[test]
fn a_late_save_dialog_cannot_write_another_threads_image() {
    let (mut ui, _) = two_threads(Ok(b"one chart".to_vec()));
    assert_eq!(load(&mut ui), 1);
    let action = image_link(&ui, "Download · Sales chart");
    assert!(ui.input("reply", Input::Open(action)));
    let prompt = ui.take_file_prompt().unwrap();
    assert!(ui.input("threads", Input::Open(1)));
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("stale.png");
    if let Some(response) = prompt.finish(Ok(vec![path.clone()])) {
        ui.complete(response);
    }
    assert!(ui
        .take_requests()
        .into_iter()
        .all(|r| r.key() != Some(SAVE)));
    assert!(!path.exists());
}

#[test]
fn non_image_blocks_offer_a_source_and_require_consent_before_external_reads() {
    let answer = r#"Review the demo.

```bruhs-media
{"kind":"audio","src":"https://example.invalid/brief.mp3","title":"Brief","transcript":"Hello chat"}
```

```bruhs-media
{"kind":"video","src":"//example.invalid/demo.mp4","title":"Demo"}
```

```bruhs-media
{"kind":"pdf","src":"https://example.invalid/guide.pdf","title":"Guide"}
```

Thanks."#;
    let (mut ui, asked) = with_threads(
        Ok(Vec::new()),
        json!([{"id":"a","title":"Demo","project_name":"","messages":[
            {"role":"user","content":"Show it"},
            {"role":"assistant","content":answer}
        ]}]),
    );
    let shown = transcript(&ui);
    assert_eq!(
        shown.matches("Load external media").count(),
        3,
        "each non-image block needs its own consent action"
    );
    assert!(shown.contains("Hello chat") && shown.contains("Thanks."));
    assert!(!shown.contains("bruhs-media"));
    for name in ["Demo", "Brief", "Guide"] {
        let source = image_link(&ui, &format!("Source · {name}"));
        assert!(ui.input("reply", Input::Open(source)));
        let preview = image_link(&ui, &format!("Preview · {name}"));
        assert!(ui.input("reply", Input::Open(preview)));
    }
    assert_eq!(load(&mut ui), 0);
    assert!(asked.lock().unwrap().is_empty());
}

fn mixed_media() -> (Session<Sidebar>, Asked) {
    with_threads(
        Ok(b"local bytes".to_vec()),
        json!([
            {"id":"a","title":"One","project_name":"","messages":[
            {"role":"user","content":"Briefing"},
            {"role":"assistant","content":"[Brief](brief.wav)\n\n[Slides](https://example.invalid/slides.pdf)\n\n[Demo](https://example.invalid/demo.mp4)"}]},
            {"id":"b","title":"Two","project_name":"","messages":[]}
        ]),
    )
}

fn press(ui: &mut Session<Sidebar>, name: &str) {
    let id = image_link(ui, name);
    assert!(ui.input("reply", Input::Open(id)), "{name}");
}

#[test]
fn media_preview_is_scoped_to_one_card_and_closes_on_thread_change() {
    let (mut ui, asked) = mixed_media();
    assert_eq!(load(&mut ui), 0);
    for (action, mime, caption) in [
        (
            if cfg!(target_os = "macos") {
                "Show audio · Brief"
            } else {
                "Load for download · Brief"
            },
            "audio/wav",
            "Brief",
        ),
        ("Load external media · Slides", "application/pdf", "Slides"),
        ("Load external media · Demo", "video/mp4", "Demo"),
    ] {
        press(&mut ui, action);
        assert_eq!(load(&mut ui), 1);
        let shown = document(&ui);
        assert_eq!(transcript(&ui).matches("Download").count(), 1);
        if cfg!(target_os = "macos") {
            let anchors = shown.media();
            assert_eq!(anchors.len(), 1);
            assert_eq!(anchors[0].media.mime, mime);
            assert_eq!(&*anchors[0].media.bytes, b"local bytes");
            let units: Vec<_> = shown.text().encode_utf16().collect();
            assert_eq!(
                String::from_utf16(&units[anchors[0].utf16.clone()]).unwrap(),
                caption
            );
        }
        press(&mut ui, &format!("Source · {caption}"));
        assert!(document(&ui).media().is_empty());
        press(&mut ui, &format!("Preview · {caption}"));
        assert_eq!(load(&mut ui), 0);
    }
    press(&mut ui, "Close preview · Demo");
    assert!(document(&ui).media().is_empty());
    assert_eq!(transcript(&ui).matches("Load external media").count(), 2);
    press(&mut ui, "Load external media · Slides");
    let pending = ui
        .take_requests()
        .into_iter()
        .find(|req| req.key() == Some(LOADS))
        .unwrap()
        .run()
        .unwrap();
    assert!(ui.input("threads", Input::Open(1)));
    assert!(!ui.complete(pending));
    assert!(ui.input("threads", Input::Open(0)));
    assert_eq!(transcript(&ui).matches("Load external media").count(), 2);
    assert_eq!(asked.lock().unwrap().len(), 4);
}

#[test]
fn media_download_saves_the_approved_payload_without_contacting_the_host_again() {
    let (mut ui, asked) = mixed_media();
    press(&mut ui, "Load external media · Slides");
    assert_eq!(load(&mut ui), 1);
    press(&mut ui, "Download · Slides");
    let prompt = ui.take_file_prompt().unwrap();
    assert_eq!(prompt.suggested_name.as_deref(), Some("slides.pdf"));
    let directory = bruhs_os::temp::tempdir().unwrap();
    let path = directory.path().join("slides.pdf");
    assert!(ui.complete(prompt.finish(Ok(vec![path.clone()])).unwrap()));
    let job = ui
        .take_requests()
        .into_iter()
        .find(|request| request.key() == Some(SAVE))
        .unwrap();
    assert!(ui.complete(job.run().unwrap()));
    assert_eq!(std::fs::read(path).unwrap(), b"local bytes");
    assert_eq!(asked.lock().unwrap().len(), 1);
}

#[test]
fn closing_a_preview_expires_its_outstanding_save_dialog() {
    let (mut ui, _) = mixed_media();
    press(&mut ui, "Load external media · Slides");
    assert_eq!(load(&mut ui), 1);
    press(&mut ui, "Download · Slides");
    let prompt = ui.take_file_prompt().unwrap();
    press(&mut ui, "Close preview · Slides");
    press(&mut ui, "Load external media · Slides");
    assert_eq!(load(&mut ui), 1);
    let directory = bruhs_os::temp::tempdir().unwrap();
    let path = directory.path().join("slides.pdf");
    ui.complete(prompt.finish(Ok(vec![path])).unwrap());
    assert!(
        ui.take_requests()
            .into_iter()
            .all(|req| req.key() != Some(SAVE)),
        "a stale dialog must not save the reopened payload"
    );
}

#[test]
fn an_external_track_requires_approval_even_with_a_local_recording() {
    let response = r#"```bruhs-media
{"kind":"audio","src":"memo.wav","title":"Memo","tracks":[{"src":"https://example.invalid/notes.vtt","kind":"captions","label":"English","language":"en"}]}
```"#;
    let (mut ui, asked) = with_threads(
        Ok(b"audio".to_vec()),
        json!([{"id":"a","title":"Memo","project_name":"","messages":[
            {"role":"user","content":"Show the recording"},
            {"role":"assistant","content":response}
        ]}]),
    );
    let text = transcript(&ui);
    assert!(
        text.contains("https://example.invalid/notes.vtt") && text.contains("Load external media"),
        "external caption source missing from the approval"
    );
    assert_eq!(load(&mut ui), 0);
    press(&mut ui, "Source · Memo");
    assert!(transcript(&ui).contains("https://example.invalid/notes.vtt"));
    press(&mut ui, "Preview · Memo");
    assert_eq!(load(&mut ui), 0);
    assert!(asked.lock().unwrap().is_empty());
}
#[cfg(target_os = "macos")]
#[test]
fn video_extras_are_bounded_and_a_missing_track_leaves_the_video_usable() {
    let response = format!(
        "```bruhs-media\n{}\n```",
        json!({"kind":"video","src":"https://example.invalid/demo.mp4","title":"Movie",
        "poster":"cover.png","tracks":(0..12).map(|i|json!({"src":format!("sub{i}.vtt"),"label":format!("Caption {i}"),"language":"en"})).collect::<Vec<_>>()})
    );
    let (mut ui, asked) = with_threads(
        Ok(b"movie".to_vec()),
        json!([{"id":"a","title":"Movie","project_name":"","messages":[
            {"role":"user","content":"Show the movie"},
            {"role":"assistant","content":response}
        ]}]),
    );
    assert_eq!(load(&mut ui), 0);
    press(&mut ui, "Load external media · Movie");
    assert_eq!(load(&mut ui), 1);
    let shown = document(&ui);
    let anchors = shown.media();
    let media = &anchors[0].media;
    assert_eq!(&*media.bytes, b"movie");
    let resources = media.resources.as_ref().unwrap();
    assert_eq!(resources.poster.as_deref(), Some(&b"movie"[..]));
    assert_eq!(resources.tracks.len(), 7);
    assert_eq!(resources.tracks[0].language, "en");
    assert_eq!(resources.tracks[0].label, "Caption 1");
    assert!(transcript(&ui).contains("Some captions or the poster could not be loaded."));
    assert_eq!(asked.lock().unwrap().len(), 10);
    press(&mut ui, "Source · Movie");
    press(&mut ui, "Preview · Movie");
    assert_eq!(load(&mut ui), 0);
}

#[cfg(target_os = "macos")]
#[test]
fn zoom_and_fit_reuse_the_approved_picture_and_expire_on_thread_switch() {
    let (mut ui, asked) = with_threads(
        Ok(b"approved-zoom-sample".to_vec()),
        json!([
            {"id":"a","title":"One","project_name":"","messages":[{"role":"assistant","content":"![Chart](https://example.invalid/chart.png)"}]},
            {"id":"b","title":"Two","project_name":"","messages":[{"role":"assistant","content":"Welcome"}]}
        ]),
    );
    assert!(!transcript(&ui).contains("Zoom"));
    press(&mut ui, "Load external media · Chart");
    assert_eq!(load(&mut ui), 1);
    let original = shown(&ui).unwrap();
    let bytes = original.bytes().unwrap();
    press(&mut ui, "Zoom · Chart");
    assert!(pictures(&ui).is_empty());
    let enlarged = document(&ui);
    assert_eq!(enlarged.media().len(), 1);
    assert!(Arc::ptr_eq(&enlarged.media()[0].media.bytes, &bytes));
    press(&mut ui, "Fit · Chart");
    assert_eq!(shown(&ui), Some(original));
    press(&mut ui, "Zoom · Chart");
    press(&mut ui, "Source · Chart");
    assert!(document(&ui).media().is_empty());
    press(&mut ui, "Preview · Chart");
    assert_eq!(shown(&ui), Some(original));
    press(&mut ui, "Zoom · Chart");
    assert!(ui.input("threads", Input::Open(1)));
    assert!(document(&ui).media().is_empty());
    assert!(original.bytes().is_none());
    assert!(ui.input("threads", Input::Open(0)));
    assert!(transcript(&ui).contains("Load external media"));
    assert_eq!(load(&mut ui), 0);
    assert_eq!(asked.lock().unwrap().len(), 1);
}

#[test]
fn invalid_response_cards_keep_the_shared_diagnosis_and_verbatim_source() {
    for (source, expected) in [
        (
            "~~~bruhs-media\n{\"kind\":\"video\",\"src\":\"ftp://example.invalid/v.mp4\"}\n~~~",
            "Media must use a project file",
        ),
        (
            "```bruhs-artifact\n{\"id\":\"bad\"}\n```",
            "This artifact needs a valid published",
        ),
        ("```bruhs-html\n\n```", "The interactive response is empty."),
    ] {
        let (mut ui, asked) = with_threads(
            Err("unexpected request".into()),
            json!([{"id":"a","title":"One","project_name":"","messages":[
                {"role":"assistant","content":format!("Before.\n\n{source}\n\nAfter.")}
            ]}]),
        );
        let text = transcript(&ui);
        assert!(
            text.contains(expected),
            "invalid response lost its diagnosis: {text}"
        );
        assert!(
            text.contains(source),
            "the invalid block must be available to copy"
        );
        assert!(text.contains("Before.") && text.contains("After."));
        assert_eq!(load(&mut ui), 0);
        assert!(asked.lock().unwrap().is_empty());
    }
}

#[test]
fn multiline_markdown_media_references_require_consent_when_a_stream_finishes() {
    for markdown in [
        "[Brief][audio]\n\n[audio]:\n  https://example.invalid/memo.wav",
        "[Brief](\n  https://example.invalid/memo.wav\n)",
        "[Brief](https://example.invalid/memo&#46;wav)",
    ] {
        let parsed = response_blocks(markdown, false);
        assert!(
            parsed
                .iter()
                .any(|block| matches!(block, ResponseBlock::Media(_))),
            "fixture is not a media link: {markdown}"
        );
        let mut history = History::default();
        history.begin("listen".into(), vec![]);
        history.apply(crate::chat::Event::Text(markdown.into()));
        history.snapshot(None);
        history.finish(false, None);
        let snapshot = history.snapshot(None);
        assert!(
            snapshot.text().contains("Load external media"),
            "the completed link is missing its approval action: {markdown}"
        );
    }
}

#[test]
fn published_artifacts_survive_tool_only_replies_and_are_not_duplicated_when_echoed() {
    let id = "00000000-0000-4000-8000-000000000001";
    let artifact = format!("```bruhs-artifact\n{{\"id\":\"{id}\",\"title\":\"Map\"}}\n```");
    let wrapped = json!({"content":[{"type":"text","text":artifact}]}).to_string();
    let publish = json!({"id":"tool", "tool":"mcp__bruhs__publish_artifact", "output":wrapped});
    for content in ["", artifact.as_str()] {
        let (mut ui, asked) = with_threads(
            Err("unexpected request".into()),
            json!([
                {"id":"a","title":"One","project_name":"","messages":[
                    {"role":"user","content":"Build a map"},
                    {"role":"assistant","content":content,"tool_calls":[publish],"started_at_ms":7}
                ]}
            ]),
        );
        let text = transcript(&ui);
        assert_eq!(
            text.matches("Published artifact · Map").count(),
            1,
            "published artifact card missing or duplicated: {text}"
        );
        assert!(text.contains(id));
        assert_eq!(load(&mut ui), 0);
        assert!(asked.lock().unwrap().is_empty());
    }
}

#[test]
fn response_html_remains_literal_even_when_its_source_contains_markdown_fences() {
    let source = "<pre>\n```\n[Keep this text](https://example.invalid)\n```\n</pre>";
    let content = format!("~~~bruhs-html Notes\n{source}\n~~~\n\n![Diagram](chart.png)");
    let (ui, _) = with_threads(
        Ok(vec![]),
        json!([
            {"id":"a","title":"One","project_name":"","messages":[{"role":"assistant","content":content}]}
        ]),
    );
    let text = transcript(&ui);
    assert!(
        text.contains(source),
        "HTML source was interpreted as Markdown: {text}"
    );
    assert!(text.contains("Notes"));
}
