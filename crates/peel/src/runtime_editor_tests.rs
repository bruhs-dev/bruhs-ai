use super::*;
use crate::{editor, label};

#[derive(Clone, Copy)]
enum Mode {
    Chat,
    Library,
    Edit(u64),
    Preview,
}
impl App for Mode {
    type Action = Self;
    fn view(&self) -> View<Self> {
        if matches!(self, Self::Chat) {
            editor("draft", "Draft", 1, "saved", |_| Self::Chat)
        } else {
            label("library", "Library")
        }
    }
    fn suspended_editor(&self) -> Option<(Key, u64)> {
        (!matches!(self, Self::Chat)).then_some(("draft", 1))
    }
    fn dialog(&self, bounds: Rect) -> Option<Dialog<Self>> {
        let body = match *self {
            Self::Edit(id) => editor("body", "Document", id, "edited", move |_| Self::Preview),
            Self::Preview => label("preview", "Preview"),
            _ => return None,
        };
        Some(Dialog {
            bounds,
            body,
            dismiss: Self::Library,
        })
    }
    fn update(&mut self, event: Self, _: &mut Context<Self>) {
        *self = event;
    }
}

#[test]
fn dialog_editor_keeps_undo_separate_from_covered_chat_and_forgets_closed_documents() {
    let mut session = Session::new(Mode::Chat, 800., 640.);
    let mut saved = Default::default();
    let mut controls: HashMap<Key, (u64, &'static str)> =
        HashMap::from([("draft", (1, "chat undo"))]);
    let mut sync = |mode, controls: &mut HashMap<Key, (u64, &'static str)>| {
        session.dispatch(mode);
        session.sync_suspended_editor(&mut saved, controls, |c| Some(c.0), |_| {}, |_| {});
        controls.retain(|key, _| session.node(key).is_some());
    };
    sync(Mode::Library, &mut controls);
    sync(Mode::Edit(2), &mut controls);
    controls.insert("body", (2, "selection and edits"));
    sync(Mode::Preview, &mut controls);
    assert!(controls.is_empty());
    sync(Mode::Preview, &mut controls);
    sync(Mode::Edit(2), &mut controls);
    assert_eq!(
        controls.get("body"),
        Some(&(2, "selection and edits")),
        "preview must retain the modal editor"
    );
    sync(Mode::Preview, &mut controls);
    sync(Mode::Edit(3), &mut controls);
    assert!(!controls.contains_key("body"));
    controls.insert("body", (3, "another edit"));
    sync(Mode::Preview, &mut controls);
    sync(Mode::Library, &mut controls);
    sync(Mode::Edit(3), &mut controls);
    assert!(!controls.contains_key("body"));
    sync(Mode::Chat, &mut controls);
    assert_eq!(controls.get("draft"), Some(&(1, "chat undo")));
}

#[test]
fn inline_document_preview_preserves_body_and_chat_undo_by_key_and_id() {
    #[derive(Clone, Copy)]
    enum Page {
        Chat,
        Edit(u64),
        Preview(u64),
        Library,
    }
    impl App for Page {
        type Action = Self;
        fn view(&self) -> View<Self> {
            match *self {
                Self::Chat => editor("draft", "Draft", 1, "chat", |_| Self::Chat),
                Self::Edit(id) => editor("body", "Body", id, "doc", |_| Self::Library),
                _ => label("other", "Preview"),
            }
        }
        fn suspended_editor(&self) -> Option<(Key, u64)> {
            match *self {
                Self::Chat => None,
                Self::Preview(id) => Some(("body", id)),
                _ => Some(("draft", 1)),
            }
        }
        fn update(&mut self, event: Self, _: &mut Context<Self>) {
            *self = event;
        }
    }
    let mut session = Session::new(Page::Chat, 800., 640.);
    let mut saved = Default::default();
    let mut controls: HashMap<Key, (u64, &'static str)> =
        HashMap::from([("draft", (1, "chat undo"))]);
    let mut sync = |page, controls: &mut HashMap<Key, (u64, &'static str)>| {
        session.dispatch(page);
        session.sync_suspended_editor(&mut saved, controls, |c| Some(c.0), |_| {}, |_| {});
        controls.retain(|key, _| session.node(key).is_some());
    };
    sync(Page::Edit(2), &mut controls);
    controls.insert("body", (2, "body selection"));
    sync(Page::Preview(2), &mut controls);
    assert!(controls.is_empty());
    sync(Page::Preview(2), &mut controls);
    sync(Page::Edit(2), &mut controls);
    assert_eq!(controls.get("body"), Some(&(2, "body selection")));
    sync(Page::Preview(2), &mut controls);
    sync(Page::Edit(3), &mut controls);
    assert!(!controls.contains_key("body"));
    controls.insert("body", (3, "next body"));
    sync(Page::Preview(3), &mut controls);
    sync(Page::Library, &mut controls);
    sync(Page::Edit(3), &mut controls);
    assert!(!controls.contains_key("body"));
    sync(Page::Chat, &mut controls);
    assert_eq!(
        controls.get("draft"),
        Some(&(1, "chat undo")),
        "Previewing an inline document discarded the chat undo stack"
    );
}
