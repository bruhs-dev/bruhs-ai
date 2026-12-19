use serde::Deserialize;
use serde_json::{json, Value};
use std::{path::Path, process::Stdio, time::Duration};
use tokio::{io::AsyncReadExt, process::Command};
use url::Url;

struct Link {
    url: Url,
    endpoint: String,
    github: bool,
}

fn link(candidate: &str) -> Option<Link> {
    let mut url = Url::parse(candidate).ok()?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return None;
    }
    url.set_query(None);
    url.set_fragment(None);
    let parts: Vec<_> = url.path_segments()?.collect();
    let valid = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    };
    let id =
        |s: &str| !s.is_empty() && !s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit());
    let github = url.host_str()? == "github.com";
    let endpoint = match (url.host_str()?, parts.as_slice()) {
        ("github.com", [org, repo, "issues" | "pull", n, ..])
            if valid(org) && valid(repo) && id(n) =>
        {
            format!("repos/{org}/{repo}/issues/{n}")
        }
        ("gitlab.com", _) => {
            let marker = parts.iter().position(|s| *s == "-")?;
            let project = &parts[..marker];
            let [kind @ ("merge_requests" | "issues"), n, ..] = &parts[marker + 1..] else {
                return None;
            };
            if project.is_empty() || project.iter().any(|p| p.is_empty()) || !id(n) {
                return None;
            }
            let project: String =
                url::form_urlencoded::byte_serialize(project.join("/").as_bytes()).collect();
            format!("projects/{project}/{kind}/{n}")
        }
        _ => return None,
    };
    Some(Link {
        url,
        endpoint,
        github,
    })
}

fn links(text: &str) -> Vec<Link> {
    let mut found = Vec::new();
    for (start, _) in text.match_indices("https://") {
        let tail = &text[start..];
        let end = tail
            .find(|ch: char| ch.is_whitespace() || "<>\"')]\x60".contains(ch))
            .unwrap_or(tail.len());
        let candidate = tail[..end].trim_end_matches(['.', ',', ':', ';', '!', '?', '*']);
        if let Some(link) = link(candidate) {
            if found.iter().any(|item: &Link| item.url == link.url) {
                continue;
            }
            found.push(link);
            if found.len() == 2 {
                break;
            }
        }
    }
    found
}

#[derive(Deserialize)]
struct Subject {
    title: String,
    #[serde(alias = "description")]
    body: Option<String>,
}

const MAX_SUBJECT_BYTES: usize = 1_000_000;

/// An environment token also works on installations without the GitHub CLI.
/// Keep it on the fixed API origin, including when a repository has moved.
fn github_request(endpoint: &str, token: &str) -> Option<reqwest::RequestBuilder> {
    let client = crate::http_client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("bruhs/", env!("CARGO_PKG_VERSION")))
        .build()
        .ok()?;
    Some(
        client
            .get(format!("https://api.github.com/{endpoint}"))
            .bearer_auth(token),
    )
}

async fn github_subject(request: reqwest::RequestBuilder) -> Option<Subject> {
    let mut response = request.send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if chunk.len() > MAX_SUBJECT_BYTES - data.len() {
            return None;
        }
        data.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&data).ok()
}

async fn read(link: &Link, cwd: &Path) -> Option<Subject> {
    if link.github {
        let token = ["GH_TOKEN", "GITHUB_TOKEN"]
            .into_iter()
            .filter_map(|key| std::env::var(key).ok())
            .find(|value| !value.trim().is_empty());
        if let Some(token) = token {
            return github_subject(github_request(&link.endpoint, token.trim())?).await;
        }
    }
    let mut cmd = Command::new(if link.github { "gh" } else { "glab" });
    if cwd.is_dir() {
        cmd.current_dir(cwd);
    }
    cmd.args(["api", "--hostname", link.url.host_str()?, &link.endpoint])
        .env("GH_PROMPT_DISABLED", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    crate::connections::protect_command(&mut cmd);
    let mut child = cmd.spawn().ok()?;
    let mut data = Vec::new();
    child
        .stdout
        .take()?
        .take(MAX_SUBJECT_BYTES as u64 + 1)
        .read_to_end(&mut data)
        .await
        .ok()?;
    if data.len() > MAX_SUBJECT_BYTES || !child.wait().await.ok()?.success() {
        return None;
    }
    serde_json::from_slice(&data).ok()
}

pub(super) async fn subjects(text: &str, cwd: &Path) -> Vec<Value> {
    futures_util::future::join_all(links(text).into_iter().map(|link| async move {
        let subject = tokio::time::timeout(Duration::from_secs(3), read(&link, cwd)).await.ok().flatten();
        match subject {
            Some(s) => json!({"url":link.url.as_str(),"title":s.title.chars().take(300).collect::<String>(),"body":s.body.unwrap_or_default().chars().take(1200).collect::<String>()}),
            None => json!({"url":link.url.as_str(),"available":false}),
        }
    })).await
}

#[cfg(test)]
mod tests;
