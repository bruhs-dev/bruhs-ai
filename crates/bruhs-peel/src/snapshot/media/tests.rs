use super::super::{decode, prose};
use super::*;
use crate::EpochMs;
use peel::{Control, Session};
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
    let bytes = serde_json::to_vec(&json!({"threads":[{"id":"a","title":"One","project_name":"","messages":[
        {"role":"user","content":"Chart it"},
        {"role":"assistant","content":"Here is the chart.\n\n![Sales chart](/tmp/chart.png)\n\nThat is all."}
    ]}]}))
    .unwrap();
    let mut model = decode(&bytes, EpochMs::now()).unwrap();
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
