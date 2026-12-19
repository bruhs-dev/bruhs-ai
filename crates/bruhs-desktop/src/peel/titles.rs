use bruhs_core::{prompt_suggestion::SuggestionError, thread_title};
use bruhs_models::{
    agent::{AgentProvider, Role},
    logic::{prompt_suggestion::default_suggestion_model, sidebar::apply_title_instructions},
};
use bruhs_peel::chat::{TitleHost, TitleRequest};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
};
use tokio::runtime::Handle;

const LOCAL_TITLE_CHARS: usize = 48;

pub(super) struct Host {
    pub(super) runtime: Handle,
    pub(super) workspace: Option<PathBuf>,
}

#[derive(Default, Deserialize)]
struct Preferences {
    #[serde(default)]
    text_generation_model: Option<String>,
    #[serde(default)]
    title_instructions: Option<String>,
    #[serde(default)]
    title_instructions_by_project: BTreeMap<String, String>,
    #[serde(default)]
    project_defaults: HashMap<String, ProjectPreferences>,
}

#[derive(Default, Deserialize)]
struct ProjectPreferences {
    #[serde(default)]
    text_generation_model: Option<String>,
}

impl Preferences {
    fn read(path: Option<&Path>) -> Self {
        path.and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn model(&self, project_path: &str, thread_model: &str) -> String {
        let selected = self
            .project_defaults
            .get(project_path)
            .and_then(|p| p.text_generation_model.as_deref())
            .or(self.text_generation_model.as_deref());
        match selected {
            None | Some("automatic") => {
                default_suggestion_model(AgentProvider::for_model(thread_model)).to_owned()
            }
            Some(model) => model.to_owned(),
        }
    }

    fn instructions(&self, project: &str) -> String {
        let global = self
            .title_instructions
            .as_deref()
            .unwrap_or_default()
            .trim();
        let scoped = self
            .title_instructions_by_project
            .get(project)
            .map(|text| text.trim())
            .filter(|text| !text.is_empty());
        match (global.is_empty(), scoped) {
            (true, None) => String::new(),
            (false, None) => global.to_owned(),
            (true, Some(scoped)) => scoped.to_owned(),
            (false, Some(scoped)) => format!("{global}\n{scoped}"),
        }
    }
}

fn local_title(request: &TitleRequest, instructions: &str) -> String {
    let first = request
        .turns
        .iter()
        .find(|turn| turn.from_user)
        .and_then(|turn| turn.text.trim().lines().next())
        .map(str::trim)
        .filter(|line| !line.is_empty());
    let base = match first {
        Some(line) => {
            let mut title: String = line.chars().take(LOCAL_TITLE_CHARS).collect();
            if line.chars().count() > LOCAL_TITLE_CHARS {
                title.push('…');
            }
            title
        }
        None => request.title.clone(),
    };
    apply_title_instructions(&base, instructions)
}

fn reason(error: SuggestionError) -> String {
    match error {
        SuggestionError::InvalidReply => "The selected model returned an unreadable title.".into(),
        SuggestionError::TimedOut => "The selected model timed out.".into(),
        other => other.to_string(),
    }
}

impl TitleHost for Host {
    fn regenerate(&self, request: &TitleRequest) -> Result<String, String> {
        let preferences = Preferences::read(self.workspace.as_deref());
        let model = preferences.model(&request.project_path, &request.thread_model);
        let instructions = preferences.instructions(&request.project);
        if model == "local" || model.is_empty() {
            return Ok(local_title(request, &instructions));
        }
        let conversation =
            thread_title::conversation(request.turns.iter().map(|turn| thread_title::TitleTurn {
                role: if turn.from_user {
                    Role::User
                } else {
                    Role::Assistant
                },
                text: &turn.text,
                files: &turn.files,
            }));
        let root = PathBuf::from(&request.project_path);
        let cwd = if root.is_dir() {
            root
        } else {
            bruhs_os::home_dir().unwrap_or_default()
        };
        self.runtime
            .block_on(thread_title::title_with_source(
                &model,
                thread_title::FirstMessage {
                    text: &conversation.text,
                    files: &conversation.files,
                },
                &instructions,
                &request.project,
                &cwd,
                Some(&request.title),
                None,
            ))
            .map_err(reason)
    }
}

#[cfg(test)]
mod tests {
    use super::{local_title, Preferences};
    use bruhs_peel::chat::{TitleRequest, TitleTurn};

    #[test]
    fn title_preferences_follow_the_desktop_scopes() {
        let saved: Preferences = serde_json::from_str(
            r#"{"text_generation_model":"local","title_instructions":"prefix: Bruhs",
            "title_instructions_by_project":{"Repo":"max 12"},
            "project_defaults":{"/repo":{"text_generation_model":"claude-haiku-4-5"}}}"#,
        )
        .unwrap();
        assert_eq!(saved.model("/repo", "gpt-6"), "claude-haiku-4-5");
        assert_eq!(saved.model("/other", "gpt-6"), "local");
        assert_eq!(
            Preferences::default().model("", "claude-sonnet-4-6"),
            "claude-haiku-4-5"
        );
        assert_eq!(saved.instructions("Repo"), "prefix: Bruhs\nmax 12");
        assert_eq!(saved.instructions("Else"), "prefix: Bruhs");
        let request = TitleRequest {
            thread_model: "claude-sonnet-4-6".into(),
            title: "Old".into(),
            project: "Repo".into(),
            project_path: "/repo".into(),
            turns: vec![TitleTurn {
                from_user: true,
                text: "  Fix the sidebar menu\nthen run tests".into(),
                files: Vec::new(),
            }],
        };
        assert_eq!(local_title(&request, ""), "Fix the sidebar menu");
    }
}
