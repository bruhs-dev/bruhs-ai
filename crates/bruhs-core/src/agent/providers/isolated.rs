//! Provider options and completion handling for isolated text generation.
use super::{claude as claude_sdk_rs, codex as codex_sdk_rs, model_options, options};
use crate::prompt_suggestion::{quota, Instructions, ReplyUse, SuggestionError};
use bruhs_models::agent::AgentProvider;
#[cfg(test)]
use bruhs_models::delivery::generation::GenerationOptions;
use futures_util::StreamExt;
use std::path::Path;

pub(crate) async fn isolated_reply(
    provider: AgentProvider,
    prompt: &str,
    model: &str,
    instructions: &Instructions<'_>,
    cwd: &Path,
    purpose: ReplyUse<'_>,
) -> Result<String, SuggestionError> {
    let model = provider.model_id(model);
    let reply_limit = match (purpose, provider) {
        (ReplyUse::RequestedGuide, _) => 65_536,
        (_, AgentProvider::Codex) => 4096,
        _ => usize::MAX,
    };
    match provider {
        AgentProvider::Claude => {
            let reply = claude(prompt, model, instructions, cwd, purpose).await?;
            if reply.len() > reply_limit {
                return Err(SuggestionError::InvalidReply);
            }
            Ok(reply)
        }
        AgentProvider::Codex => codex(prompt, model, instructions, cwd, reply_limit, purpose).await,
        AgentProvider::Cursor
        | AgentProvider::Antigravity
        | AgentProvider::Grok
        | AgentProvider::OpenCode
        | AgentProvider::Acp => Err(SuggestionError::UnsupportedProvider),
    }
}

fn claude_options(
    prompt: &str,
    model: &str,
    instructions: &Instructions<'_>,
    cwd: &Path,
) -> claude_sdk_rs::QueryOptions {
    let mut options = options::claude_query_options_from_env(prompt);
    options.model = Some(model.to_owned());
    if let Some(selected) = instructions.generation {
        model_options::apply_claude(&mut options, selected);
    } else {
        options = options.effort("low");
        if !instructions.think {
            options = options.env("MAX_THINKING_TOKENS", "0");
        }
    }
    options
        .cwd(cwd)
        .tools(claude_sdk_rs::Tools::None)
        .system_prompt(instructions.text)
        .setting_sources(Vec::<String>::new())
        .persist_session(false)
        .env("CLAUDE_CODE_ENABLE_PROMPT_SUGGESTION", "false")
        .include_partial_messages(false)
}

async fn claude(
    prompt: &str,
    model: &str,
    instructions: &Instructions<'_>,
    cwd: &Path,
    purpose: ReplyUse<'_>,
) -> Result<String, SuggestionError> {
    let mut options = claude_options(prompt, model, instructions, cwd);
    if let ReplyUse::Naming(images) = purpose {
        options.images = images
            .iter()
            .map(|image| claude_sdk_rs::ImageInput {
                media_type: image.mime.into(),
                data: bruhs_models::base64::STANDARD.encode(&image.bytes),
            })
            .collect();
    }
    let mut stream = claude_sdk_rs::query(options)
        .map_err(|error| SuggestionError::Provider(error.to_string()))?;
    while let Some(event) = stream.next().await {
        match event {
            claude_sdk_rs::QueryEvent::Raw(event) => {
                quota::observe_claude(&event);
                if !matches!(purpose, ReplyUse::RequestedGuide)
                    && !quota::permits(AgentProvider::Claude).await
                {
                    return Err(SuggestionError::UsageReserved);
                }
            }
            claude_sdk_rs::QueryEvent::Result {
                result,
                is_error,
                errors,
                ..
            } => {
                return if is_error {
                    Err(SuggestionError::Provider(errors.join("; ")))
                } else {
                    Ok(result)
                };
            }
            claude_sdk_rs::QueryEvent::Error(error) => {
                return Err(SuggestionError::Provider(error));
            }
            claude_sdk_rs::QueryEvent::ProcessFailed(error) => {
                return Err(SuggestionError::Provider(error.to_string()));
            }
            _ => {}
        }
    }
    Err(SuggestionError::InvalidReply)
}

fn codex_options(
    prompt: &str,
    model: &str,
    instructions: &Instructions<'_>,
    cwd: &Path,
) -> Result<codex_sdk_rs::QueryOptions, SuggestionError> {
    use codex_sdk_rs::{ApprovalPolicy, CodexAccess, ConfigOverride, SandboxMode, Session};
    let mut options = options::codex_query_options(prompt)
        .cwd(cwd)
        .model(model)
        .session(Session::Ephemeral)
        .skip_git_repo_check(true)
        .ignore_user_config(true)
        .ignore_rules(true)
        .access(CodexAccess::Sandboxed {
            sandbox: SandboxMode::ReadOnly,
            approval: ApprovalPolicy::Never,
        })
        .developer_instructions(instructions.text);
    // No user MCP servers/plugins/hooks or project instructions in this empty
    // workspace. Retain CLI authentication.
    for (key, value) in [
        ("features.shell_tool", "false"),
        ("features.unified_exec", "false"),
        ("features.plugins", "false"),
        ("features.apps", "false"),
        ("features.multi_agent", "false"),
        ("features.browser_use", "false"),
        ("features.computer_use", "false"),
        ("web_search", "\"disabled\""),
    ] {
        options = options.config(
            ConfigOverride::new(key, value)
                .map_err(|error| SuggestionError::Provider(error.to_string()))?,
        );
    }
    if let Some(selected) = instructions.generation {
        model_options::apply_codex(&mut options, selected);
    } else {
        options.config.push(ConfigOverride::reasoning_effort("low"));
    }
    Ok(options)
}

async fn codex(
    prompt: &str,
    model: &str,
    instructions: &Instructions<'_>,
    cwd: &Path,
    reply_limit: usize,
    purpose: ReplyUse<'_>,
) -> Result<String, SuggestionError> {
    let mut options = codex_options(prompt, model, instructions, cwd)?;
    // codex exec takes image files. Keep an immutable snapshot outside the
    // empty working directory until the provider has finished reading them.
    let _snapshots = match purpose {
        ReplyUse::Naming(images) if !images.is_empty() => {
            let dir = bruhs_os::temp::tempdir()?;
            for (index, image) in images.iter().enumerate() {
                let extension = image
                    .mime
                    .strip_prefix("image/")
                    .expect("validated image MIME");
                let path = dir.path().join(format!("{index}.{extension}"));
                tokio::fs::write(&path, &image.bytes).await?;
                options.images.push(path);
            }
            Some(dir)
        }
        _ => None,
    };
    let mut stream = codex_sdk_rs::query(options)
        .map_err(|error| SuggestionError::Provider(error.to_string()))?;
    let mut text = String::new();
    while let Some(event) = stream.next().await {
        match event {
            codex_sdk_rs::QueryEvent::Text(reply) => {
                if reply.len() > reply_limit {
                    return Err(SuggestionError::InvalidReply);
                }
                text = reply;
            }
            codex_sdk_rs::QueryEvent::Error(error) => return Err(SuggestionError::Provider(error)),
            codex_sdk_rs::QueryEvent::ProcessFailed(error) => {
                return Err(SuggestionError::Provider(error.to_string()));
            }
            _ => {}
        }
    }
    Ok(text)
}

#[cfg(test)]
mod tests;
