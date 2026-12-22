use super::*;
use serde_json::json;
use std::sync::Mutex;

#[derive(Default)]
pub(super) struct Fixture {
    pages: AtomicUsize,
    writes: AtomicUsize,
    changes: Mutex<Vec<TcpStream>>,
    project: Mutex<Option<String>>,
}

impl Fixture {
    pub(super) fn started(&self, task: NewTask) {
        assert!(!task.prompt.contains("Check the next shipment"));
        assert!(self
            .project
            .lock()
            .expect("working folder")
            .replace(task.project_path)
            .is_none());
        let mut readers = self.changes.lock().expect("fixture listeners");
        assert!(!readers.is_empty());
        readers.retain_mut(|socket| socket.write_all(b"event: refresh\ndata: 1\n\n").is_ok());
        assert!(!readers.is_empty());
        drop(readers);
    }

    pub(super) fn respond(&self, mut stream: TcpStream, line: &str) -> io::Result<()> {
        let mut words = line.split_whitespace();
        let method = words.next().unwrap_or_default();
        let path = words.next().unwrap_or_default();
        if method != "GET" {
            self.writes.fetch_add(1, Ordering::SeqCst);
            return stream.write_all(b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        }
        let project = self.project.lock().expect("working folder").clone();
        let mut mime = "application/json";
        let body = match path {
            "/api/workbench/ui" => {
                self.pages.fetch_add(1, Ordering::SeqCst);
                mime = "text/html";
                task::UI.to_owned()
            }
            "/api/coordination/ui" => {
                mime = "text/html";
                task::COORDINATION.to_owned()
            }
            "/api/coordination/engineering" => "null".into(),
            "/api/coordination/changes" => {
                stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: keep-alive\r\n\r\n: synthetic\n\n")?;
                self.changes.lock().expect("fixture listeners").push(stream);
                return Ok(());
            }
            "/api/coordination" => {
                let tasks = project.iter().map(|path|json!({
                    "id":"chat-run","title":"Morning report","project_path":path,"model":"codex/fixture",
                    "state":"running","permission_mode":"default","relationship":"root",
                    "approvals":[],"messages":[{"role":"user","text":PROMPT}]
                })).collect::<Vec<_>>();
                json!({"revision":1+tasks.len(),"specs":[],"guest_proposals":[],"tasks":tasks})
                    .to_string()
            }
            "/api/coordination/board" => {
                let cards = project.iter().map(|path|json!({
                    "id":"chat-run","title":"Morning report","project_path":path,"model":"codex/fixture",
                    "model_label":"codex/fixture","lane":"building","relationship":"root","pulls":[],
                    "updated_at":bruhs_models::EpochMs::now(),"status":{"busy":true,"label":"Working","tone":"neutral"}
                })).collect::<Vec<_>>();
                json!({"revision":1+cards.len(),"cards":cards,"refreshing":false}).to_string()
            }
            _ => {
                return stream.write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
            }
        };
        write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: {mime}; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nContent-Security-Policy: default-src 'self'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; object-src 'none'\r\nConnection: close\r\n\r\n{body}",body.len())
    }

    pub(super) fn check(&self, window: &NSWindow, base: &Url, stage: &str) -> bool {
        if find_control(window, "workbench-page").is_none()
            || self.changes.lock().expect("fixture listeners").is_empty()
        {
            return false;
        }
        assert_eq!(
            self.pages.load(Ordering::SeqCst),
            1,
            "the owner session reloaded"
        );
        assert_eq!(self.writes.load(Ordering::SeqCst), 0);
        if ready(window, stage) {
            println!("Workbench {stage}: retained unsent draft and selection, owner loads 1, web writes 0");
            return true;
        }
        let script = format!(
            r#"(()=>{{
            if(location.origin+location.pathname!=='{base}')return;
            const frame=document.getElementById('panel');
            if(!frame || frame.contentWindow.location.pathname!=='/api/coordination/ui')return;
            const $=id=>frame.contentDocument.getElementById(id);
            if(!$('new-task') || $('new-task').hidden)return;
            const drawer=$('drawer'), prompt=$('prompt');
            if('{stage}'==='Pending' && !window.edited){{
                window.edited=true;
                $('new-task').click();
                drawer.style.transition='none';drawer.classList.remove('entering');
                $('title').value='Check the next shipment';
                $('project').value='/fixture/Orchard';
                prompt.value='Keep this unsent note about the pear trees.';
                prompt.focus();prompt.setSelectionRange(10,16);
            }}
            if('{stage}'!=='Pending' && !$('board').textContent.includes('Morning report'))return;
            if(!window.edited || drawer.hidden || $('create-pane').hidden)return;
            if($('title').value==='Check the next shipment' && $('project').value==='/fixture/Orchard'
                && prompt.value==='Keep this unsent note about the pear trees.'
                && prompt.selectionStart===10 && prompt.selectionEnd===16)document.title='{stage}';
        }})()"#
        );
        // SAFETY: Only the synthetic loopback page in the test window receives this script.
        unsafe {
            task::page(window)
                .evaluateJavaScript_completionHandler(&NSString::from_str(&script), None);
        }
        false
    }
}
