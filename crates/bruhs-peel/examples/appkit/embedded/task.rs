use super::*;
use bruhs_models::{
    workbench_handoff::{work_item_draft, StartedWorkItemHandoff},
    EpochMs,
};
use objc2_app_kit::{
    NSAccessibility, NSBitmapImageFileType, NSBitmapImageRep, NSButton, NSImage, NSTextField,
};
use objc2_foundation::{NSDictionary, NSError, NSSize};
use serde_json::{json, Value};
use std::sync::Mutex;

const PERSONAL: &str = "Check orchard harvest";
const DESCRIPTION: &str = "Keep the accepted context";
const RUN: &str = "Review the orchard summary";
const HANDOFF: &str = "fixture-handoff";
const TASK: &str = "fixture-run";
const STAGE: &str = "Working · Orchard";
pub(super) const UI: &str = include_str!("../../../../bruhs-server/src/routes/workbench.html");
pub(super) const COORDINATION: &str =
    include_str!("../../../../bruhs-server/src/routes/coordination/remote.html");

#[derive(Default)]
pub(super) struct Fixture {
    copy: Mutex<Option<WorkItemHandoff>>,
    starts: AtomicUsize,
    changes: Mutex<Vec<TcpStream>>,
    checks: AtomicUsize,
    confirms: AtomicUsize,
}

fn id(s: &str) -> ThreadId {
    ThreadId::try_from(s.to_owned()).expect("synthetic ID")
}

impl Fixture {
    pub(super) fn prepared(&self) -> bool {
        self.copy.lock().expect("synthetic handoff").is_some()
    }

    pub(super) fn prepare(
        &self,
        request: &WorkItemHandoffRequest,
    ) -> Result<WorkItemHandoff, String> {
        assert_eq!(request.item.title, PERSONAL);
        assert_eq!(request.item.description.as_deref(), Some(DESCRIPTION));
        let handoff = WorkItemHandoff {
            id: id(HANDOFF),
            request: request.clone(),
            created_at: EpochMs::now(),
            started: None,
        };
        let mut out = self.copy.lock().expect("synthetic handoff");
        assert!(out.is_none());
        *out = Some(handoff.clone());
        drop(out);
        Ok(handoff)
    }

    pub(super) fn status(&self, item: &str) -> Option<(ThreadId, String)> {
        let copy = self.copy.lock().expect("synthetic handoff");
        let handoff = copy.as_ref().expect("saved handoff");
        assert_eq!(item, handoff.request.item.id);
        let run = handoff
            .started
            .as_ref()
            .map(|_| (handoff.id.clone(), STAGE.into()));
        drop(copy);
        self.checks.fetch_add(1, Ordering::SeqCst);
        run
    }

    pub(super) fn verify_saved(&self, root: &Path) {
        let file = fs::read_dir(root.join("peel"))
            .expect("fixture workspace")
            .map(|entry| entry.expect("workspace entry").path())
            .find(|path| path.extension().is_some_and(|ext| ext == "json"))
            .expect("saved workspace");
        let workspace: Value =
            serde_json::from_slice(&fs::read(file).expect("checkpoint")).expect("workspace state");
        let items = workspace["work_items"].as_array().expect("personal tasks");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["title"], PERSONAL);
        assert_eq!(items[0]["description"], DESCRIPTION);
        assert_eq!(
            items[0]["id"],
            self.copy
                .lock()
                .expect("copied task")
                .as_ref()
                .expect("review")
                .request
                .item
                .id
        );
        assert!(workspace["threads"]
            .as_array()
            .expect("chats")
            .iter()
            .any(|thread| thread["peel_draft"] == DRAFT));
        println!("Saved workspace kept the original task and private chat draft");
    }

    fn state(handoff: &WorkItemHandoff) -> Value {
        let tasks: Vec<_> = handoff
            .started
            .iter()
            .map(|s| {
                json!({
                    "id":TASK,"title":s.request.title,"model":s.request.model,"state":"running",
                    "permission_mode":s.request.permission_mode,"relationship":"root",
                    "project_path":s.request.project_path,"work_item_origin":handoff.origin(),
                    "approvals":[],"messages":[{"role":"user","text":DESCRIPTION}]
                })
            })
            .collect();
        json!({"revision":1,"specs":[],"guest_proposals":[],"tasks":tasks})
    }

    pub(super) fn respond(
        &self,
        mut stream: TcpStream,
        line: &str,
        payload: &[u8],
    ) -> io::Result<()> {
        let mut words = line.split_whitespace();
        let method = words.next().unwrap_or_default();
        let path = words.next().unwrap_or_default();
        let mut copy = self.copy.lock().expect("synthetic handoff");
        let handoff = copy.as_mut().expect("handoff ready");
        let mut mime = "application/json";
        let body = match (method, path) {
            ("GET", "/api/workbench/ui") => {
                mime = "text/html";
                UI.to_owned()
            }
            ("GET", "/api/coordination/ui") => {
                mime = "text/html";
                COORDINATION.to_owned()
            }
            ("GET", "/api/coordination") => Self::state(handoff).to_string(),
            ("GET", "/api/coordination/engineering") => "null".into(),
            ("GET", "/api/coordination/changes") => {
                drop(copy);
                stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: keep-alive\r\n\r\n: synthetic\n\n")?;
                self.changes
                    .lock()
                    .expect("live board readers")
                    .push(stream);
                return Ok(());
            }
            ("GET", "/api/coordination/board") => {
                let cards=handoff.started.iter().map(|s|json!({
                    "id":TASK,"title":s.request.title,"project_path":s.request.project_path,
                    "lane":"building","status":{"busy":true,"label":"Working","tone":"neutral"},
                    "pulls":[],"relationship":"root","updated_at":EpochMs::now(),
                    "model":s.request.model,"model_label":s.request.model
                })).collect::<Vec<_>>();
                json!({"revision":1,"cards":cards,"refreshing":false}).to_string()
            }
            ("GET", "/api/coordination/handoffs/fixture-handoff") => {
                let task = work_item_draft(&handoff.request).expect("review copy");
                json!({"handoff":handoff,"task":task}).to_string()
            }
            ("POST", "/api/coordination/handoffs/fixture-handoff/start") => {
                let task: NewTask = serde_json::from_slice(payload)?;
                assert_eq!(self.starts.fetch_add(1, Ordering::SeqCst), 0);
                assert_eq!(task.title, RUN);
                assert!(task.prompt.contains(DESCRIPTION));
                assert_eq!(task.permission_mode, handoff.request.permission_mode);
                handoff.started = Some(StartedWorkItemHandoff {
                    task_id: id(TASK),
                    request: task,
                });
                Self::state(handoff).to_string()
            }
            _ => {
                return stream.write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
            }
        };
        drop(copy);
        write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: {mime}; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nContent-Security-Policy: default-src 'self'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; object-src 'none'\r\nConnection: close\r\n\r\n{body}",body.len())
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) enum Phase {
    Create,
    Edit,
    Review,
    Loaded,
    Confirm,
    Started,
    Return,
    Reopen,
    Resume,
    Existing,
    Finish,
}

pub(super) fn page(w: &NSWindow) -> Retained<WKWebView> {
    control(w, "workbench-page")
        .downcast()
        .expect("embedded Workbench")
}

fn inspect(w: &NSWindow, base: &Url, action: &str) {
    let script=format!("(()=>{{if(location.href!=='{base}#handoff={HANDOFF}')return;const frame=document.getElementById('panel');if(!frame||frame.contentWindow.location.hash!=='#handoff={HANDOFF}')return;const $=id=>frame.contentDocument.getElementById(id);const drawer=$('drawer');if(!drawer||drawer.hidden)return;drawer.style.transition='none';drawer.classList.remove('entering');{action}}})()");
    // SAFETY: Only the retained fixture view on the AppKit thread receives this synthetic script.
    unsafe {
        page(w).evaluateJavaScript_completionHandler(&NSString::from_str(&script), None);
    }
}

pub(super) fn snapshot(w: &NSWindow, path: PathBuf) {
    let done = block2::RcBlock::new(move |image: *mut NSImage, _: *mut NSError| {
        // SAFETY: The snapshot stays alive throughout this WebKit completion.
        let Some(rep) = unsafe { image.as_ref() }
            .and_then(|i| i.TIFFRepresentation())
            .and_then(|data| NSBitmapImageRep::imageRepWithData(&data))
        else {
            return;
        };
        // SAFETY: The empty property dictionary contains no incorrectly typed options.
        let png = unsafe {
            rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
        };
        if let Some(data) = png {
            let _ = fs::write(&path, data.to_vec());
        }
    });
    // SAFETY: WebKit copies the completion for the main-thread fixture and delivers a borrowed image.
    unsafe {
        page(w).takeSnapshotWithConfiguration_completionHandler(None, &done);
    }
}

impl Fixture {
    pub(super) fn drive(&self, step: Phase, w: &NSWindow, dir: &Path, url: &Url) -> Option<Phase> {
        let body = || {
            control(w, "task-body")
                .downcast::<NSTextView>()
                .expect("description")
        };
        let title = || {
            control(w, "task-detail-title")
                .downcast::<NSTextField>()
                .expect("title")
                .stringValue()
                .to_string()
        };
        let key = |key| w.firstResponder().as_deref() == Some(&*control(w, key));
        let wait_for = |name: &str| !dir.join(name).exists();
        match step {
            Phase::Create => {
                type_field(w, "task-title", "Task title", PERSONAL);
                enter(w);
                let list = control(w, "task-list")
                    .downcast::<NSTableView>()
                    .expect("task list");
                assert_eq!(list.numberOfRows(), 1);
                assert!(w.makeFirstResponder(Some(&list)));
                list.selectRowIndexes_byExtendingSelection(
                    &objc2_foundation::NSIndexSet::indexSetWithIndex(0),
                    false,
                );
                enter(w);
                Some(Phase::Edit)
            }
            Phase::Edit => {
                assert_eq!(title(), PERSONAL);
                let editor = body();
                assert!(w.makeFirstResponder(Some(&editor)));
                replace(&editor, DESCRIPTION);
                Some(Phase::Review)
            }
            Phase::Review => {
                let review = control(w, "task-agent-review")
                    .downcast::<NSButton>()
                    .expect("review");
                if !review.isEnabled() {
                    return Some(step);
                }
                capture(w, dir, "task-review");
                w.setContentSize(NSSize::new(610., 570.));
                capture(w, dir, "task-review-narrow");
                w.setContentSize(NSSize::new(1280., 900.));
                assert!(w.makeFirstResponder(Some(&review)));
                super::super::mac::send_key(
                    w,
                    " ",
                    49,
                    objc2_app_kit::NSEventModifierFlags::empty(),
                );
                Some(Phase::Loaded)
            }
            Phase::Loaded => {
                if find_control(w, "workbench-page").is_none() {
                    return Some(step);
                }
                if !ready(w, "Review copy") {
                    inspect(w,url,"if($('drawer-title')?.textContent==='Review agent work'&&$('prompt').value.includes('Keep the accepted context')&&!$('prompt').value.includes('Leave this draft in chat')&&$('title').value==='Check orchard harvest')document.title='Review copy'");
                    return Some(step);
                }
                assert_eq!(self.starts.load(Ordering::SeqCst), 0);
                assert_eq!(
                    NSAccessibility::accessibilityLabel(&*control(w, "workbench-task"))
                        .expect("task return accessibility label")
                        .to_string(),
                    "Back to task"
                );
                snapshot(w, dir.join("task-review-web.png"));
                Some(Phase::Confirm)
            }
            Phase::Confirm => {
                if wait_for("task-review-web.png") {
                    return Some(step);
                }
                assert_eq!(self.confirms.fetch_add(1, Ordering::SeqCst), 0);
                inspect(w,url,"$('title').value='Review the orchard summary';if(!$('project').value)$('project').value='/fixture/Orchard';const start=$('create').querySelector('button.primary');start.click();start.click()");
                Some(Phase::Started)
            }
            Phase::Started | Phase::Resume => {
                if !ready(w, "Existing run") {
                    inspect(w,url,"if($('drawer-title')?.textContent==='Review the orchard summary'&&$('detail').textContent.includes('From personal task: Check orchard harvest'))document.title='Existing run'");
                    return Some(step);
                }
                assert_eq!(self.starts.load(Ordering::SeqCst), 1);
                if matches!(step, Phase::Started) {
                    snapshot(w, dir.join("task-run-web.png"));
                    Some(Phase::Return)
                } else {
                    snapshot(w, dir.join("task-existing-web.png"));
                    Some(Phase::Existing)
                }
            }
            Phase::Existing => {
                if wait_for("task-existing-web.png") {
                    return Some(step);
                }
                press(w, "workbench-task");
                Some(Phase::Finish)
            }
            Phase::Return => {
                if wait_for("task-run-web.png") {
                    return Some(step);
                }
                assert!(w.makeFirstResponder(Some(&control(w, "workbench-task"))));
                assert!(key("workbench-task"));
                super::super::mac::send_key(
                    w,
                    " ",
                    49,
                    objc2_app_kit::NSEventModifierFlags::empty(),
                );
                Some(Phase::Reopen)
            }
            Phase::Reopen | Phase::Finish => {
                if find_control(w, "task-agent-result").is_none() {
                    return Some(step);
                }
                assert_eq!(title(), PERSONAL);
                assert_eq!(body().string().to_string(), DESCRIPTION);
                assert_eq!(
                    control(w, "task-agent-run")
                        .downcast::<NSTextField>()
                        .expect("run status")
                        .stringValue()
                        .to_string(),
                    STAGE
                );
                assert_eq!(self.starts.load(Ordering::SeqCst), 1);
                if matches!(step, Phase::Reopen) {
                    assert!(
                        key("task-agent-status"),
                        "Focus after returning to the saved task"
                    );
                    capture(w, dir, "task-run");
                    for width in [320., 354., 390., 420., 479., 480., 600., 610.] {
                        w.setContentSize(NSSize::new(width, 570.));
                        let title = control(w, "tasks-heading")
                            .downcast::<NSTextField>()
                            .expect("task heading");
                        let available = title.visibleRect().size.width;
                        let needed = title.intrinsicContentSize().width;
                        println!("Tasks heading at {width}: {needed} in {available}");
                        assert_eq!(title.stringValue().to_string(), "All tasks");
                        assert!(needed > 0. && available >= needed - 1.);
                        let search = control(w, "task-search")
                            .downcast::<NSTextField>()
                            .expect("task search");
                        let hint = search
                            .placeholderAttributedString()
                            .map(|text| text.string())
                            .or_else(|| search.placeholderString())
                            .expect("search hint");
                        assert_eq!(hint.to_string(), "Search tasks");
                        let measure = NSTextField::labelWithString(
                            &hint,
                            objc2_foundation::MainThreadMarker::new().expect("AppKit thread"),
                        );
                        measure.setFont(search.font().as_deref());
                        let needed = measure.cell().expect("search measurement").cellSize().width;
                        let available = search
                            .bounds()
                            .size
                            .width
                            .min(search.visibleRect().size.width);
                        println!("Tasks search at {width}: {needed} in {available}");
                        assert!(needed > 0. && available >= needed + 10.);
                        let chat = control(w, "tasks-chat")
                            .downcast::<NSButton>()
                            .expect("return to chat");
                        assert_eq!(
                            chat.accessibilityLabel().expect("Chat label").to_string(),
                            "Chat"
                        );
                        if width == 320. || width == 420. {
                            capture(w, dir, &format!("task-run-{width}"));
                        }
                    }
                    assert!(w.makeFirstResponder(Some(&control(w, "task-agent-result"))));
                    assert!(key("task-agent-result"));
                    let list = control(w, "task-list")
                        .downcast::<NSTableView>()
                        .expect("side list");
                    assert!(row_name(&list, 0).contains(PERSONAL));
                    capture(w, dir, "task-run-narrow");
                    press(w, "task-agent-result");
                    Some(Phase::Resume)
                } else {
                    assert_eq!(self.checks.load(Ordering::SeqCst), 2);
                    w.setContentSize(NSSize::new(1280., 900.));
                    println!("Task handoff reviewed once, retained original edits and reopened the existing run");
                    None
                }
            }
        }
    }
}
