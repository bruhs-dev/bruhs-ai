use super::*;
use bruhs_models::{
    agent::ModelId,
    logic::portable::{import_model, transcript_markdown, PortablePart, IMPORT_CONTEXT_MAX_CHARS},
};
use std::path::Path;

pub(crate) struct Review {
    pub(super) id: u64,
    pub(super) thread: ImportedThread,
    pub(super) project: Option<String>,
    pub(super) preview: String,
}

impl Review {
    pub(super) fn new(
        id: u64,
        selected: &ImportCandidate,
        mut thread: ImportedThread,
        project: Option<String>,
        trust: Option<Arc<dyn super::super::WorkspaceTrustHost>>,
    ) -> Result<Self, String> {
        let candidate = &thread.candidate;
        if selected.id != candidate.id
            || selected.source != candidate.source
            || selected.provider != candidate.provider
            || selected.session_id != candidate.session_id
        {
            return Err("The source changed. Refresh the list and try again.".into());
        }
        if !thread.messages.iter().any(|message| {
            message
                .parts
                .iter()
                .any(|part| matches!(part, PortablePart::Text(text) if !text.trim().is_empty()))
        }) {
            return Err("This conversation has no readable messages.".into());
        }
        let resume = matches!(
            (candidate.source, candidate.provider),
            (ImportSource::ClaudeCode, Some(AgentProvider::Claude))
                | (ImportSource::Codex, Some(AgentProvider::Codex))
        ) && candidate.session_id.as_ref() == Some(&candidate.id)
            && bruhs_models::Uuid::parse_str(&candidate.id).is_ok()
            && project == candidate.cwd;
        let project = project.filter(|path| {
            resume && trust.is_some_and(|host| host.inspect(Path::new(path)).trusted)
        });
        let preview = transcript_markdown(
            &candidate.title,
            candidate.source.label(),
            &thread.messages,
            IMPORT_CONTEXT_MAX_CHARS,
        );
        thread.context = project.is_none().then(|| preview.clone());
        Ok(Self {
            id,
            thread,
            project,
            preview,
        })
    }
}

impl Sidebar {
    pub(super) fn commit_import(&mut self, id: u64, cx: &mut Context<Action>) {
        let Some(form) = self.dock.imports.form.as_ref() else {
            return;
        };
        let Some(review) = form.review.clone().filter(|r| r.id == id) else {
            return;
        };
        let Some(live) = self.live.as_ref() else {
            return;
        };
        if !self.dock.library.writable || live.read_only_store() {
            return;
        }
        let candidate = &review.thread.candidate;
        let key = import_key(candidate.source, &candidate.id);
        let known = live.known_imports();
        if known.contains(&key)
            || candidate
                .session_id
                .as_ref()
                .is_some_and(|id| known.contains(id))
        {
            return;
        }
        let mut model = self.models.initial.clone();
        let project = if let Some(path) = &review.project {
            let Some(project) = self.projects.iter().position(|p| p.path == *path) else {
                return;
            };
            let mut selected = import_model(candidate);
            if selected.parse::<ModelId>().is_err()
                || bruhs_models::agent::model_info(&selected).is_none()
            {
                let Some(fallback) = candidate.provider.and_then(AgentProvider::default_model)
                else {
                    return;
                };
                selected = fallback.to_owned();
            }
            model = crate::model_picker::Selection::new(selected);
            Some(project)
        } else {
            None
        };
        let new = self.insert_thread(project, crate::ThreadStart::Placeholder, model, cx);
        let name = self.id(new).to_owned();
        let thread = self.threads.get_mut(&name).expect("new thread");
        if !candidate.title.trim().is_empty() {
            thread.title = candidate.title.clone();
        }
        if candidate.source.is_export() {
            thread.updated_at_ms = candidate.updated_at.as_millis();
        }
        thread.reply.import_messages(&review.thread.messages);
        let live = self.live.as_mut().expect("writable live workspace");
        let state = live.conversations.entry(new).or_default();
        if project.is_some() {
            state.session.clone_from(&candidate.session_id);
            state.session_provider = candidate.provider;
            thread.reply.place_mut().lock();
        } else {
            state.inherited = review.thread.context.clone().map(Into::into);
            state.import_key = Some(key.into());
        }
        cx.cancel(READ);
        self.query.clear();
        self.regroup();
        self.refresh();
        self.activate_thread(new, cx);
        self.schedule_checkpoint(cx, false);
        let picker = &mut self.dock.imports;
        if candidate.source.is_export() {
            let form = picker.form.as_mut().expect("reviewed export");
            form.review = None;
            form.origin = "draft";
            form.notice = format!("Imported {}.", candidate.title);
            form.listed(self.live.as_ref().expect("live"), &mut picker.serial, cx);
            cx.focus(QUERY);
        } else {
            picker.form = None;
        }
    }
}
