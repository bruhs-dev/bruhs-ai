use super::*;
use serde_json::Value;

struct Agent {
    coauthor_emails: &'static [&'static str],
    github_ids_and_lowercase_logins: &'static [(u64, &'static str)],
    lowercase_session_trailer_keys: &'static [&'static str],
    lowercase_attribution_lines: &'static [&'static str],
}

const NONE: Agent = Agent {
    coauthor_emails: &[],
    github_ids_and_lowercase_logins: &[],
    lowercase_session_trailer_keys: &[],
    lowercase_attribution_lines: &[],
};

const CLAUDE_CODE: Agent = Agent {
    coauthor_emails: &["noreply@anthropic.com"],
    lowercase_session_trailer_keys: &["claude-session"],
    lowercase_attribution_lines: &["generated with [claude code](https://claude.com/claude-code)"],
    ..NONE
};

const CODEX: Agent = Agent {
    coauthor_emails: &["noreply@openai.com"],
    lowercase_attribution_lines: &["generated with [codex](https://openai.com/codex/)"],
    ..NONE
};

const AIDER: Agent = Agent {
    coauthor_emails: &["aider@aider.chat"],
    ..NONE
};

const AMP: Agent = Agent {
    coauthor_emails: &["amp@ampcode.com"],
    lowercase_session_trailer_keys: &["amp-thread-id"],
    ..NONE
};

const CURSOR: Agent = Agent {
    lowercase_attribution_lines: &["made with cursor"],
    ..NONE
};

const GITHUB_COPILOT_CODING_AGENT: Agent = Agent {
    github_ids_and_lowercase_logins: &[(198_982_749, "copilot")],
    ..NONE
};

const JULES: Agent = Agent {
    github_ids_and_lowercase_logins: &[(161_369_871, "google-labs-jules[bot]")],
    ..NONE
};

const DEVIN: Agent = Agent {
    github_ids_and_lowercase_logins: &[(158_243_242, "devin-ai-integration[bot]")],
    ..NONE
};

const AGENTS: &[Agent] = &[
    CLAUDE_CODE,
    CODEX,
    AIDER,
    AMP,
    CURSOR,
    GITHUB_COPILOT_CODING_AGENT,
    JULES,
    DEVIN,
];

fn is_github_noreply_address_of(email: &str, accounts: &[(u64, &str)]) -> bool {
    let Some((id, login)) = email
        .strip_suffix("@users.noreply.github.com")
        .and_then(|local| local.split_once('+'))
    else {
        return false;
    };
    accounts
        .iter()
        .any(|(known, name)| id == known.to_string() && login == *name)
}

fn only_credits_an_agent(line: &str) -> bool {
    let text = line.trim().to_lowercase();
    if let Some((key, value)) = text.split_once(':') {
        if !key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            let value = value.trim();
            if key == "co-authored-by" {
                let Some(email) = value
                    .strip_suffix('>')
                    .and_then(|rest| rest.rsplit_once('<'))
                    .map(|(_, email)| email.trim())
                else {
                    return false;
                };
                return AGENTS.iter().any(|agent| {
                    agent.coauthor_emails.contains(&email)
                        || is_github_noreply_address_of(
                            email,
                            agent.github_ids_and_lowercase_logins,
                        )
                });
            }
            if !value.is_empty()
                && AGENTS
                    .iter()
                    .any(|agent| agent.lowercase_session_trailer_keys.contains(&key))
            {
                return true;
            }
        }
    }
    let text = text.trim_start_matches('🤖').trim();
    let text = text.strip_suffix('.').unwrap_or(text);
    AGENTS
        .iter()
        .any(|agent| agent.lowercase_attribution_lines.contains(&text))
}

fn cleaned(message: &str) -> Option<String> {
    let mut fence: Option<(u8, usize)> = None;
    let mut kept: Vec<(&str, bool)> = Vec::new();
    let mut removed = false;
    for original in message.split_inclusive('\n') {
        let line = original.trim_end_matches(['\r', '\n']);
        let content = line.trim_start_matches(' ');
        let indented = line.len() - content.len() >= 4 || line.starts_with('\t');
        let mark = content.bytes().next().filter(|b| matches!(b, b'`' | b'~'));
        let run = mark.map_or(0, |m| content.bytes().take_while(|b| *b == m).count());
        let in_code = fence.is_some() || indented;
        if !indented && run >= 3 {
            let rest = &content[run..];
            match (fence, mark) {
                (None, Some(m)) if m == b'~' || !rest.contains('`') => fence = Some((m, run)),
                (Some((open, len)), Some(m))
                    if m == open && run >= len && rest.trim().is_empty() =>
                {
                    fence = None
                }
                _ => {}
            }
        } else if !in_code && only_credits_an_agent(line) {
            removed = true;
            continue;
        }
        kept.push((original, in_code || run >= 3));
    }
    if !removed {
        return None;
    }
    let blank = |(line, code): &(&str, bool)| !code && line.trim().is_empty();
    let mut out = String::with_capacity(message.len());
    let mut previous_blank = true;
    for entry in &kept {
        let is_blank = blank(entry);
        if !(is_blank && previous_blank) {
            out.push_str(entry.0);
        }
        previous_blank = is_blank;
    }
    while let Some((before, tail)) = out.rsplit_once('\n') {
        if !tail.trim().is_empty() {
            break;
        }
        out.truncate(before.strip_suffix('\r').unwrap_or(before).len());
    }
    Some(out)
}
const GITHUB:&str="query($owner:String!,$name:String!,$number:Int!,$method:PullRequestMergeMethod!){repository(owner:$owner,name:$name){pullRequest(number:$number){headRefOid isMergeQueueEnabled viewerMergeBodyText(mergeType:$method)}}}";
const GITLAB:&str="query($project:ID!,$iid:String!){project(fullPath:$project){mergeRequest(iid:$iid){diffHeadSha title squashOnMerge defaultMergeCommitMessage defaultSquashCommitMessage}}}";
impl DeliveryService {
    pub(super) async fn clean_merge_message(
        &self,
        path: &Path,
        repo: &ForgeRepository,
        number: u64,
        head: &str,
        method: MergeMethod,
        command: &mut Command,
    ) -> DeliveryResult<()> {
        let invalid = || {
            DeliveryError::Invalid(
                "The forge did not return a merge message for the reviewed pull request.".into(),
            )
        };
        let github = repo.forge == Forge::GitHub;
        let mut args = vec![
            "api".to_owned(),
            "graphql".into(),
            "--hostname".into(),
            repo.host.clone(),
        ];
        if github {
            let (owner, name) = repo.project.split_once('/').ok_or_else(invalid)?;
            let method = if method == MergeMethod::Squash {
                "SQUASH"
            } else {
                "MERGE"
            };
            args.extend([
                "-f".into(),
                format!("query={GITHUB}"),
                "-f".into(),
                format!("owner={owner}"),
                "-f".into(),
                format!("name={name}"),
                "-F".into(),
                format!("number={number}"),
                "-f".into(),
                format!("method={method}"),
            ]);
        } else {
            args.extend([
                "-f".into(),
                format!("query={GITLAB}"),
                "-f".into(),
                format!("project={}", repo.project),
                "-f".into(),
                format!("iid={number}"),
            ]);
        }
        let args: Vec<_> = args.iter().map(String::as_str).collect();
        let output = self
            .read_scoped(path, if github { "gh" } else { "glab" }, &args, Some(repo))
            .await?;
        let json: Value = serde_json::from_str(&output).map_err(|_| invalid())?;
        if json.get("errors").is_some() {
            return Err(invalid());
        }
        if github {
            let pr = &json["data"]["repository"]["pullRequest"];
            if pr["isMergeQueueEnabled"].as_bool().ok_or_else(invalid)? {
                return Ok(());
            }
            if pr["headRefOid"].as_str() != Some(head) {
                return Err(DeliveryError::Conflict(
                    "The pull request head changed. Refresh before preparing the merge.".into(),
                ));
            }
            if let Some(body) = cleaned(pr["viewerMergeBodyText"].as_str().ok_or_else(invalid)?) {
                command.args.extend(["--body-file".into(), "-".into()]);
                command.stdin = Some(body);
            }
        } else {
            let mr = &json["data"]["project"]["mergeRequest"];
            if mr["diffHeadSha"].as_str() != Some(head) {
                return Err(DeliveryError::Conflict(
                    "The merge request head changed. Refresh before preparing the merge.".into(),
                ));
            }
            let mut payload: Value =
                serde_json::from_str(command.stdin.as_deref().ok_or_else(invalid)?)
                    .map_err(|_| invalid())?;
            for (field, target) in [
                ("defaultMergeCommitMessage", "merge_commit_message"),
                ("defaultSquashCommitMessage", "squash_commit_message"),
            ] {
                if target == "squash_commit_message"
                    && !(method == MergeMethod::Squash || mr["squashOnMerge"] == true)
                {
                    continue;
                }
                if let Some(clean) = mr[field].as_str().and_then(cleaned) {
                    payload[target] = if clean.is_empty() {
                        mr["title"].as_str().ok_or_else(invalid)?.into()
                    } else {
                        clean.into()
                    };
                    if target == "squash_commit_message" {
                        payload["squash"] = true.into();
                    }
                }
            }
            command.stdin = Some(payload.to_string());
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn documented_agent_credits_go_and_everything_else_stays() {
        let claude = "Fix parser\n\nCo-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>\nClaude-Session: https://claude.ai/code/session_1\n";
        assert_eq!(cleaned(claude).as_deref(), Some("Fix parser"));
        let codex = "Body\n\nGenerated with [Codex](https://openai.com/codex/).\n\nCo-authored-by: Codex <noreply@openai.com>";
        assert_eq!(cleaned(codex).as_deref(), Some("Body"));
        let squash_crediting_each_author_by_noreply_address = "* Add thing\n\nCo-authored-by: Copilot <198982749+Copilot@users.noreply.github.com>\nCo-authored-by: Dana <123+dana@users.noreply.github.com>";
        assert_eq!(
            cleaned(squash_crediting_each_author_by_noreply_address).as_deref(),
            Some("* Add thing\n\nCo-authored-by: Dana <123+dana@users.noreply.github.com>")
        );
        let others = "Co-authored-by: aider (gpt-5) <aider@aider.chat>\nAmp-Thread-ID: https://ampcode.com/threads/T-1\nCo-authored-by: Amp <amp@ampcode.com>\nMade with Cursor";
        assert_eq!(cleaned(others).as_deref(), Some(""));
        let look_alikes_code_and_crlf_kept_without_doubled_blank_lines = "A\r\n\r\nCo-authored-by: Codex <noreply@openai.com>\r\n\r\nB\r\nCo-authored-by: Copilot <999+copilot@users.noreply.github.com>\r\nGenerated with [Codex](https://evil.example/)\r\n~~~text\r\nCo-authored-by: Codex <noreply@openai.com>\r\n~~~\r\n    Made with Cursor\r\n";
        assert_eq!(
            cleaned(look_alikes_code_and_crlf_kept_without_doubled_blank_lines).as_deref(),
            Some("A\r\n\r\nB\r\nCo-authored-by: Copilot <999+copilot@users.noreply.github.com>\r\nGenerated with [Codex](https://evil.example/)\r\n~~~text\r\nCo-authored-by: Codex <noreply@openai.com>\r\n~~~\r\n    Made with Cursor")
        );
        assert_eq!(cleaned("Co-authored-by: Human <dev@example.org>"), None);
    }
}

#[cfg(all(test, unix))]
#[tokio::test]
async fn forge_messages_are_cleaned_only_for_the_reviewed_head_and_frozen_in_the_plan() {
    use std::os::unix::fs::PermissionsExt;
    let dir = bruhs_os::temp::tempdir().unwrap();
    let repo = crate::delivery::tests::repository();
    let path = repo.path().canonicalize().unwrap();
    let storage = dir.path().join("delivery");
    let mut service = DeliveryService::open(storage).await.unwrap();
    let cli = dir.path().join("forge");
    std::fs::write(
        &cli,
        "#!/bin/sh\nif [ \"$2\" = graphql ]; then exec /bin/cat \"$0.json\"; fi\nexit 1\n",
    )
    .unwrap();
    std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o700)).unwrap();
    service.gh = Arc::new(cli.clone());
    service.glab = Arc::new(cli.clone());
    let head = "a".repeat(40);
    let make = || PrepareRequest {
        path: path.display().to_string(),
        forge: Forge::Auto,
        timeout_seconds: 5,
        action: DeliveryAction::Merge {
            number: 42,
            head_oid: head.clone(),
            method: MergeMethod::Squash,
            auto: true,
        },
    };
    let body = "Release notes\n\nCo-authored-by: Human <dev@example.org>\nGenerated with [Codex](https://openai.com/codex/).";
    let expected = "Release notes\n\nCo-authored-by: Human <dev@example.org>";
    assert!(service.prepare(make()).await.unwrap().commands[0]
        .stdin
        .is_none());
    service
        .set_preference(
            None,
            DeliveryPreferenceChange::RemoveAgentCredits(Some(true)),
        )
        .await
        .unwrap();
    let mut response = serde_json::json!({"data":{"repository":{"pullRequest":{"isMergeQueueEnabled":false,"headRefOid":head,"viewerMergeBodyText":body}}}});
    let response_file = cli.with_extension("json");
    std::fs::write(&response_file, response.to_string()).unwrap();
    let plan = service.prepare(make()).await.unwrap();
    assert_eq!(plan.commands[0].stdin.as_deref(), Some(expected));
    assert!(plan.commands[0].args.contains(&"--auto".into()));
    assert!(plan.commands[0]
        .args
        .ends_with(&["--body-file".into(), "-".into()]));
    response["data"]["repository"]["pullRequest"]["isMergeQueueEnabled"] = true.into();
    std::fs::write(&response_file, response.to_string()).unwrap();
    assert!(service.prepare(make()).await.unwrap().commands[0]
        .stdin
        .is_none());
    response["data"]["repository"]["pullRequest"]["isMergeQueueEnabled"] = false.into();
    response["data"]["repository"]["pullRequest"]["headRefOid"] = "b".repeat(40).into();
    std::fs::write(&response_file, response.to_string()).unwrap();
    assert!(matches!(
        service.prepare(make()).await,
        Err(DeliveryError::Conflict(_))
    ));
    service
        .set_preference(
            Some(&path),
            DeliveryPreferenceChange::RemoveAgentCredits(Some(false)),
        )
        .await
        .unwrap();
    assert!(service.prepare(make()).await.unwrap().commands[0]
        .stdin
        .is_none());
    service
        .set_preference(
            Some(&path),
            DeliveryPreferenceChange::RemoveAgentCredits(None),
        )
        .await
        .unwrap();
    assert!(std::process::Command::new("git")
        .current_dir(&path)
        .args([
            "remote",
            "set-url",
            "origin",
            "https://gitlab.com/fixture/repo.git"
        ])
        .status()
        .unwrap()
        .success());
    std::fs::write(&response_file,serde_json::json!({"data":{"project":{"mergeRequest":{"title":"Title","diffHeadSha":head,"squashOnMerge":true,"defaultMergeCommitMessage":body,"defaultSquashCommitMessage":"Co-authored-by: Codex <noreply@openai.com>"}}}}).to_string()).unwrap();
    let plan = service.prepare(make()).await.unwrap();
    let payload: Value = serde_json::from_str(plan.commands[0].stdin.as_ref().unwrap()).unwrap();
    assert_eq!(payload["merge_commit_message"], expected);
    assert_eq!(payload["squash_commit_message"], "Title");
    assert_eq!(payload["auto_merge"], true);
    assert_eq!(payload["sha"], head);
}
