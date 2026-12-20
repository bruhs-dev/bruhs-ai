use super::*;
use crate::Paragraph;

#[test]
fn media_ranges_follow_frozen_fragments_without_copying_payloads() {
    let bytes = Arc::<[u8]>::from(&b"sample"[..]);
    let mut source = TextBuffer::default();
    source.set_paragraph(Some(Paragraph {
        inset: 8,
        end_inset: 3,
        ..Default::default()
    }));
    let media = DocumentMedia {
        bytes: bytes.clone(),
        mime: "audio/mpeg",
        resources: None,
        height: 40,
        gap: 5,
    };
    source.push("🦀\n");
    let plain = source.snapshot();
    source.push_media("One", TextStyle::default(), media.clone());
    let first = source.snapshot();
    let mut view = TextBuffer::default();
    view.push("🔊\n");
    view.push_snapshot(&first);
    let frozen = view.snapshot();
    assert!(frozen.has_media_since(6));
    assert!(!frozen.has_media_since(9));
    assert!(frozen.data.borrow().pending.is_some());
    assert_eq!(frozen.media()[0].utf16, 6..9);
    source.push("\n");
    source.push_media("Two", TextStyle::default(), media);
    assert!(view.extend_snapshot(&source.snapshot()));
    assert!(!plain.has_media_since(0));
    assert!(plain.media().is_empty());
    assert_eq!(first.media().len(), 1);
    assert_eq!(frozen.media().len(), 1);
    let next = view.snapshot();
    let anchors = next.media();
    assert_eq!(anchors.len(), 2);
    assert_eq!(anchors[1].utf16, 10..13);
    assert_eq!((anchors[1].inset, anchors[1].end_inset), (8, 3));
    assert!(Arc::ptr_eq(&anchors[1].media.bytes, &bytes));
    assert_eq!(next.runs()[1].paragraph.unwrap().after, 50);
}

#[test]
fn only_the_current_documents_widget_can_deliver_a_bounded_message() {
    use crate::{column, document, App, Context, Input, Key, Session, View};

    struct Window(Option<String>);

    impl App for Window {
        type Action = String;
        fn view(&self) -> View<String> {
            let mut buffer = TextBuffer::default();
            if self.0.is_none() {
                buffer.push_widget(
                    "Example",
                    TextStyle::default(),
                    DocumentMedia {
                        bytes: Arc::from(&b"<!doctype html>"[..]),
                        mime: "text/html",
                        height: 100,
                        gap: 4,
                        resources: None,
                    },
                    "left",
                    17,
                    "Interactive example",
                );
            } else {
                buffer.push("Closed");
            }
            column([
                document("left", "Left", buffer.snapshot()),
                document("other", "Other", TextBuffer::default().snapshot()),
            ])
        }
        fn widget_message(&self, _: Key, _: u64, packet: String) -> Option<Self::Action> {
            Some(packet)
        }
        fn update(&mut self, message: String, _: &mut Context<String>) {
            self.0 = Some(message);
        }
    }
    let mut window = Session::new(Window(None), 360., 480.);
    assert!(!window.input("other", Input::Widget(17, "other".into())));
    assert!(!window.input("left", Input::Widget(16, "old".into())));
    assert!(!window.input(
        "left",
        Input::Widget(17, "x".repeat(crate::runtime::MAX_WIDGET_PACKET + 1))
    ));
    assert!(window.input("left", Input::Widget(17, "saved".into())));
    assert!(!window.input("left", Input::Widget(17, "late".into())));
    assert_eq!(window.model().0.as_deref(), Some("saved"));
}
