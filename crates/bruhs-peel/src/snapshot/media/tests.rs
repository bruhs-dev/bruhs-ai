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
