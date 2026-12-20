use bruhs_core::{prompt_suggestion::SuggestionError, thread_title};
use bruhs_models::{
    agent::{AgentProvider, Role},
    logic::prompt_suggestion::default_suggestion_model,
};
use bruhs_peel::chat::{FirstTitleFailure, TitleHost, TitleRequest, TitleTurn};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
};
use tokio::runtime::Handle;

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
    fn read(path: Option<&Path>) -> Option<Self> {
        path.and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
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

fn reason(error: SuggestionError) -> String {
    match error {
        SuggestionError::InvalidReply => "The selected model returned an unreadable title.".into(),
        SuggestionError::TimedOut => "The selected model timed out.".into(),
        other => other.to_string(),
    }
}

fn title_conversation(turns: &[TitleTurn]) -> thread_title::Conversation {
    thread_title::conversation(turns.iter().map(|turn| thread_title::TitleTurn {
        role: if turn.from_user {
            Role::User
        } else {
            Role::Assistant
        },
        text: &turn.text,
        files: &turn.files,
    }))
}

enum Failure {
    Invalid(&'static str),
    Model(SuggestionError),
}

impl Failure {
    fn kind(&self) -> FirstTitleFailure {
        match self {
            Self::Invalid(_)
            | Self::Model(
                SuggestionError::UsageReserved
                | SuggestionError::InvalidRequest
                | SuggestionError::UnsupportedProvider,
            ) => FirstTitleFailure::Permanent,
            Self::Model(_) => FirstTitleFailure::Temporary,
        }
    }
}

impl TitleHost for Host {
    fn regenerate(&self, request: &TitleRequest) -> Result<String, String> {
        self.generate(request, false).map_err(|error| match error {
            Failure::Invalid(reason) => reason.to_owned(),
            Failure::Model(error) => reason(error),
        })
    }

    fn first_title(&self, request: &TitleRequest) -> Result<String, FirstTitleFailure> {
        self.generate(request, true).map_err(|error| error.kind())
    }
}

impl Host {
    fn generate(&self, request: &TitleRequest, initial: bool) -> Result<String, Failure> {
        let Some(preferences) = Preferences::read(self.workspace.as_deref()) else {
            return Err(Failure::Invalid("Couldn’t read title settings."));
        };
        let mut model = preferences.model(&request.settings_path, &request.thread_model);
        if bruhs_core::text_generators::split_selection(&model).is_some()
            && matches!(
                self.runtime
                    .block_on(bruhs_core::text_generators::active(&model)),
                Ok(false)
            )
        {
            model = default_suggestion_model(AgentProvider::for_model(&request.thread_model))
                .to_owned();
        }
        let instructions = preferences.instructions(&request.project);
        if model == "local" || model.is_empty() {
            return Ok(request.local_title(&instructions));
        }
        let conversation = if initial {
            let [turn] = request.turns.as_slice() else {
                return Err(Failure::Invalid("Expected a single first message."));
            };
            if !turn.from_user || (turn.text.trim().is_empty() && turn.files.is_empty()) {
                return Ok(request.title.clone());
            }
            thread_title::Conversation {
                text: turn.text.clone(),
                files: turn.files.clone(),
            }
        } else {
            title_conversation(&request.turns)
        };
        let source = request
            .source
            .as_ref()
            .map(|parent| thread_title::ForkSource {
                title: parent.title.clone(),
                history: title_conversation(&parent.turns).text,
            });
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
                (!initial).then_some(request.title.as_str()),
                source.as_ref(),
            ))
            .map_err(Failure::Model)
    }
}

#[cfg(test)]
mod tests {
    use super::{Failure, FirstTitleFailure, Preferences, SuggestionError};

    #[test]
    fn first_title_failures_respect_usage_and_invalid_requests() {
        for error in [
            SuggestionError::UsageReserved,
            SuggestionError::InvalidRequest,
            SuggestionError::UnsupportedProvider,
        ] {
            assert_eq!(Failure::Model(error).kind(), FirstTitleFailure::Permanent);
        }
        assert_eq!(
            Failure::Invalid("settings").kind(),
            FirstTitleFailure::Permanent
        );
        for error in [
            SuggestionError::TimedOut,
            SuggestionError::Busy,
            SuggestionError::InvalidReply,
        ] {
            assert_eq!(Failure::Model(error).kind(), FirstTitleFailure::Temporary);
        }
    }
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
            source: None,
            thread_model: "claude-sonnet-4-6".into(),
            title: "Old".into(),
            project: "Repo".into(),
            project_path: "/worktrees/example".into(),
            settings_path: "/repo".into(),
            turns: vec![TitleTurn {
                from_user: true,
                text: "  Fix the sidebar menu\nthen run tests".into(),
                files: Vec::new(),
            }],
        };
        assert_eq!(request.local_title(""), "Fix the sidebar menu");
    }
}
