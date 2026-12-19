use super::*;

#[derive(Deserialize)]
struct Desktop {
    active_thread_id: Option<String>,
    threads: Vec<Transcript>,
    #[serde(default)]
    archived_threads: Vec<Archived>,
    health_interval: Option<u32>,
    permission_mode: Option<String>,
}

#[derive(Deserialize)]
struct Archived {
    thread: Transcript,
    archived_at: Option<EpochMs>,
}

#[derive(Deserialize)]
struct Transcript {
    id: String,
    title: String,
    #[serde(default, deserialize_with = "bruhs_models::time::deserialize_legacy")]
    updated_at_ms: EpochMs,
    #[serde(default)]
    pinned: bool,
    #[serde(default)]
    settled: bool,
    permission_mode: Option<String>,
    model_id: Option<String>,
    #[serde(default)]
    project_name: String,
    #[serde(default)]
    project_permission_override: bool,
    messages: Vec<StoredMessage>,
}

impl Transcript {
    fn access(&self) -> Option<crate::model_picker::Access> {
        (self.project_permission_override && !self.project_name.is_empty()).then(|| {
            crate::model_picker::Access::from_mode(
                self.permission_mode
                    .as_deref()
                    .map(bruhs_models::agent::PermissionMode::parse_lossy)
                    .unwrap_or_default(),
            )
        })
    }
}

fn invalid_source() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Invalid desktop conversation history. The source has not been changed.",
    )
}

pub(super) fn read(
    initial: &Sidebar,
    recovery: &Recovery,
    source: &Path,
) -> io::Result<Option<Workspace>> {
    state_file::reject_non_file(source)?;
    let bytes = match fs::read(source) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let desktop: Desktop = serde_json::from_slice(&bytes).map_err(|_| invalid_source())?;
    if desktop.threads.is_empty() && desktop.archived_threads.is_empty() {
        return Ok(None);
    }
    let live = initial.live.as_ref().expect("live");
    let home = live.general_home.as_ref().ok_or_else(invalid_source)?;
    let mut workspace = Workspace::capture(initial, live, recovery);
    workspace.health_interval = desktop
        .health_interval
        .map(crate::dock::settings::providers::normalize);
    let thread_mode = || {
        let active = desktop.active_thread_id.as_deref();
        active
            .and_then(|id| desktop.threads.iter().find(|thread| thread.id == id))
            .or_else(|| desktop.threads.first())
            .and_then(|thread| thread.permission_mode.as_deref())
    };
    if let Some(mode) = desktop.permission_mode.as_deref().or_else(thread_mode) {
        workspace.peel_access = crate::model_picker::Access::from_mode(
            bruhs_models::agent::PermissionMode::parse_lossy(mode),
        );
    }
    if !desktop.threads.is_empty() {
        workspace.threads.clear();
    }
    let mut seen = HashSet::new();
    let visible = desktop.threads.into_iter().map(|t| (t, None));
    let archived = desktop
        .archived_threads
        .into_iter()
        .map(|a| (a.thread, Some(a.archived_at)));
    for (thread, archive) in visible.chain(archived) {
        if thread.id.trim().is_empty() || !seen.insert(thread.id.clone()) {
            return Err(invalid_source());
        }
        let id = Uuid::new_v4().to_string();
        if let Some(archived_at) = archive {
            workspace.peel_archive.push(crate::archive::Entry {
                id: id.clone(),
                archived_at,
            });
        } else if workspace.threads.is_empty()
            || desktop.active_thread_id.as_ref() == Some(&thread.id)
        {
            workspace.active_thread_id = id.clone();
        }
        workspace.threads.push(Chat {
            id,
            access: thread.access(),
            title: thread.title,
            updated_at_ms: thread.updated_at_ms.as_millis(),
            pinned: thread.pinned,
            settled: thread.settled,
            project_path: home.clone(),
            model_id: thread
                .model_id
                .filter(|id| id.parse::<ModelId>().is_ok())
                .unwrap_or_else(|| initial.models.initial.id.clone()),
            desktop_history: true,
            messages: thread
                .messages
                .into_iter()
                .map(|m| Arc::new(m.transcript_only()))
                .collect(),
            ..Default::default()
        });
    }
    Ok(Some(workspace))
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use peel::{Input, Session};
    use serde_json::json;

    fn window(dir: &Path, source: &Path) -> io::Result<Sidebar> {
        let initial = super::super::super::with_setup(
            None,
            "codex/fixture".into(),
            |_| unreachable!(),
            None,
            |_| panic!("history must never launch a provider"),
        )?;
        open_with_history(initial, dir, Some(source))
    }

    #[test]
    fn desktop_history_opens_the_selected_thread_in_the_compatibility_fixture() {
        let data = bruhs_os::temp::tempdir().unwrap();
        let path = data.path().join("workspace.json");
        fs::write(
            &path,
            include_bytes!(
                "../../../../bruhs-desktop/tests/fixtures/workspace-state-2026-10-03.json"
            ),
        )
        .unwrap();
        let model = window(data.path(), &path).unwrap();
        let selected = &model.threads[&model.current];
        assert_eq!(selected.title, "bruhs session");
        assert!(model.projects.is_empty() && selected.project.is_none());
        assert_eq!(selected.model.id, "gpt-5.5");
    }

    #[test]
    fn desktop_history_keeps_selection_and_text_without_resuming_work() {
        let data = bruhs_os::temp::tempdir().unwrap();
        let path = data.path().join("workspace.json");
        let bytes = serde_json::to_vec(&json!({
            "active_thread_id":"selected",
            "threads":[
                {"id":"first","title":"First","project_name":"Example","messages":[]},
                {"id":"selected","title":"Second","project_name":"Example",
                 "project_path":"/foreign","session_id":"foreign-session",
                 "model_id":"claude/imported","prompt_queue":[{"text":"foreign-prompt"}],
                 "messages":[{"role":"user","content":"My question"},
                             {"role":"assistant","content":"My answer"},
                             {"role":"user","content":"","files":[{"name":"document","path":"/foreign"}]},
                             {"role":"assistant","content":"","interrupted_by_restart":true,
                              "tool_calls":[{"id":"job","tool":"exec","input":{"command":"foreign"}}]}]}
            ],
            "archived_threads":[{"thread":{"id":"archived","title":"Older","messages":[]}}]
        })).unwrap();
        fs::write(&path, &bytes).unwrap();
        let ui = Session::new(window(data.path(), &path).unwrap(), 1280., 900.);
        let model = ui.model();
        assert_eq!(model.threads.len(), 2, "missing desktop conversations");
        assert_eq!(model.archive.threads.len(), 1);
        let thread = &model.threads[&model.current];
        assert_eq!(thread.title, "Second");
        assert!(thread.project.is_none());
        assert_eq!(thread.model.id, "claude/imported");
        let text = thread.reply.snapshot(None).text();
        assert!(text.contains("My question") && text.contains("My answer"));
        let state = &model.live.as_ref().unwrap().conversations[&thread.key];
        assert!(state.session.is_none() && !state.import_history && state.queue.is_empty());
        assert!(text.contains("Attachment omitted"));
        assert!(text.contains("Tool activity omitted"));
        assert!(text.contains("Interrupted by restart"));
        assert!(ui
            .node("notice")
            .unwrap()
            .control
            .name()
            .contains("Imported history"));
        let active = model.current.clone();
        assert_ne!(active, "selected");
        drop(ui);
        assert_eq!(fs::read(&path).unwrap(), bytes);
        fs::write(&path, b"broken").unwrap();
        let restored = window(data.path(), &path).unwrap();
        assert_eq!(restored.current, active);
        assert_eq!(restored.threads[&active].title, "Second");
        assert_eq!(restored.archive.threads.len(), 1);
        let saved = fs::read_to_string(super::super::tests::saved_file(data.path())).unwrap();
        assert!(!saved.contains("foreign"));
    }

    #[test]
    fn desktop_history_rejects_ambiguous_or_invalid_data_and_skips_project_launches() {
        let data = bruhs_os::temp::tempdir().unwrap();
        let path = data.path().join("workspace.json");
        drop(window(data.path(), &path).unwrap());
        for bytes in [
            b"invalid".as_slice(),
            br#"{"threads":[{"id":"a","title":"A","messages":[]},{"id":"a","title":"B","messages":[]}]}"#,
            br#"{"threads":[{"id":" ","title":"A","messages":[]}]}"#,
            br#"{"threads":[{"id":"b","title":"A","messages":[{}]}]}"#,
        ] {
            fs::write(&path, bytes).unwrap();
            assert!(matches!(window(data.path(), &path), Err(error) if error.kind() == io::ErrorKind::InvalidData));
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }
        let initial = super::super::super::with_setup(
            Some(data.path()),
            "codex/fixture".into(),
            |_| unreachable!(),
            None,
            |_| panic!("unexpected provider"),
        )
        .unwrap();
        let project = open_with_history(initial, data.path(), Some(&path)).unwrap();
        assert!(project.threads[&project.current].project.is_some());
        drop(project);
        assert!(window(data.path(), data.path()).is_err());
        assert!(fs::read_dir(data.path().join("peel"))
            .unwrap()
            .all(|entry| entry
                .unwrap()
                .path()
                .extension()
                .is_none_or(|ext| ext != "json")));
    }

    #[test]
    fn sidebar_slash_clear_persists_without_editing_the_import_source() {
        let data = bruhs_os::temp::tempdir().unwrap();
        let path = data.path().join("workspace.json");
        let original = br#"{"threads":[{"id":"old","title":"Keep title","messages":[{"role":"user","content":"Private text"}]}]}"#;
        fs::write(&path, original).unwrap();
        let mut ui = Session::new(window(data.path(), &path).unwrap(), 1280., 740.);
        assert!(ui.node("reply").is_some());
        assert!(ui.input("draft", Input::Edit("/clear".into())));
        assert!(ui.input("draft", Input::Activate));
        assert!(ui.input("slash-confirm", Input::Activate));
        drop(ui);
        let restored = window(data.path(), &path).unwrap();
        let thread = &restored.threads[&restored.current];
        assert_eq!(thread.title, "Keep title");
        assert!(thread.reply.checkpoint().is_empty());
        assert!(thread.draft.is_empty());
        assert!(restored.live.as_ref().unwrap().conversations[&thread.key].import_history);
        assert_eq!(fs::read(&path).unwrap(), original);
    }

    #[test]
    fn desktop_history_reply_uses_only_fresh_user_input() {
        struct Pending;
        impl crate::chat::Turn for Pending {
            fn poll_event(
                &mut self,
                _: &mut std::task::Context<'_>,
            ) -> std::task::Poll<crate::chat::Event> {
                std::task::Poll::Pending
            }
        }
        let data = bruhs_os::temp::tempdir().unwrap();
        let path = data.path().join("workspace.json");
        fs::write(&path, br#"{"threads":[{"id":"original","title":"Example","session_id":"foreign","messages":[{"role":"user","content":"Private text"},{"role":"assistant","content":"","error":"failure"}]}]}"#).unwrap();
        drop(window(data.path(), &path).unwrap());
        let mut restored = window(data.path(), &path).unwrap();
        let thread = &restored.threads[&restored.current];
        assert!(
            thread.reply.conversation_context(&thread.title).is_none(),
            "private history leaked into side chats"
        );
        assert!(!thread.reply.can_retry());
        let called = std::rc::Rc::new(std::cell::Cell::new(false));
        let flag = called.clone();
        restored.live.as_mut().unwrap().launch = Box::new(move |request| {
            assert!(request.fresh_session);
            assert!(request.session.is_none() && request.retry_prompt.is_none());
            assert!(!request.project_scoped);
            assert_ne!(request.thread_id, "original");
            assert_eq!(request.prompt, "New turn");
            assert!(!flag.replace(true));
            Box::new(Pending)
        });
        let mut ui = Session::new(restored, 1280., 900.);
        assert!(!called.get());
        assert!(ui.input("draft", Input::Edit("New turn".into())));
        assert!(ui.input("send", Input::Activate));
        assert!(called.get());
        let thread = &ui.model().threads[&ui.model().current];
        let retry = thread
            .reply
            .retry_prompt(&thread.title, "Try again")
            .unwrap();
        assert!(
            retry.contains("New turn")
                && !retry.contains("Private text")
                && !retry.contains("Example")
        );
    }

    #[test]
    fn desktop_history_imports_the_provider_health_interval() {
        let data = bruhs_os::temp::tempdir().unwrap();
        let path = data.path().join("workspace.json");
        let bytes = serde_json::to_vec(&json!({
            "threads":[{"id":"a","title":"One","messages":[]}],
            "health_interval": 12
        }))
        .unwrap();
        fs::write(&path, &bytes).unwrap();
        assert_eq!(
            window(data.path(), &path).unwrap().dock.runtimes.interval,
            30
        );
        let saved = fs::read_to_string(super::super::tests::saved_file(data.path())).unwrap();
        assert!(saved.contains("\"health_interval\":30"));
    }

    #[test]
    fn desktop_history_imports_the_access_mode() {
        use bruhs_models::agent::PermissionMode;
        for (saved, mode, chosen) in [
            ("plan", PermissionMode::Plan, PermissionMode::Default),
            (
                "acceptEdits",
                PermissionMode::AcceptEdits,
                PermissionMode::AcceptEdits,
            ),
            ("unknown", PermissionMode::Default, PermissionMode::Default),
        ] {
            let data = bruhs_os::temp::tempdir().unwrap();
            let path = data.path().join("workspace.json");
            let bytes = serde_json::to_vec(&json!({
                "threads":[{"id":"a","title":"One","messages":[]}],
                "permission_mode": saved
            }))
            .unwrap();
            fs::write(&path, &bytes).unwrap();
            let sidebar = window(data.path(), &path).unwrap();
            let access = sidebar.live.as_ref().unwrap().access;
            assert_eq!((access.mode(), access.chosen()), (mode, chosen), "{saved}");
        }
    }

    #[test]
    fn desktop_history_without_a_window_mode_uses_the_active_threads() {
        use bruhs_models::agent::PermissionMode;
        for (active, mode) in [
            (Some("b"), PermissionMode::AcceptEdits),
            (None, PermissionMode::Plan),
        ] {
            let data = bruhs_os::temp::tempdir().unwrap();
            let path = data.path().join("workspace.json");
            let bytes = serde_json::to_vec(&json!({
                "active_thread_id": active,
                "threads":[
                    {"id":"a","title":"One","permission_mode":"plan","messages":[]},
                    {"id":"b","title":"Two","permission_mode":"acceptEdits","messages":[]}
                ]
            }))
            .unwrap();
            fs::write(&path, &bytes).unwrap();
            let sidebar = window(data.path(), &path).unwrap();
            assert_eq!(
                sidebar.live.as_ref().unwrap().access.mode(),
                mode,
                "{active:?}"
            );
        }
    }

    #[test]
    fn desktop_history_keeps_only_project_overrides_per_thread() {
        use bruhs_models::agent::PermissionMode;
        let data = bruhs_os::temp::tempdir().unwrap();
        let path = data.path().join("workspace.json");
        let bytes = serde_json::to_vec(&json!({
            "active_thread_id": "window",
            "permission_mode": "acceptEdits",
            "threads":[
                {"id":"window","title":"Window","permission_mode":"plan","messages":[]},
                {"id":"scoped","title":"Scoped","project_name":"Example",
                 "permission_mode":"bypassPermissions","project_permission_override":true,
                 "messages":[]},
                {"id":"general","title":"General","permission_mode":"plan",
                 "project_permission_override":true,"messages":[]}
            ]
        }))
        .unwrap();
        fs::write(&path, &bytes).unwrap();
        let sidebar = window(data.path(), &path).unwrap();
        let live = sidebar.live.as_ref().unwrap();
        let modes: BTreeMap<_, _> = sidebar
            .threads
            .values()
            .map(|t| (t.title.as_str(), live.access_for(t).mode()))
            .collect();
        assert_eq!(
            modes,
            BTreeMap::from([
                ("General", PermissionMode::AcceptEdits),
                ("Scoped", PermissionMode::BypassPermissions),
                ("Window", PermissionMode::AcceptEdits),
            ])
        );
    }
}
