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
        before.contains("Here is the chart.\nSales chart\nThat is all."),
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
