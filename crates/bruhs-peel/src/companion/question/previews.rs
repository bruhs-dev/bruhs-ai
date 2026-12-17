use super::*;
use bruhs_models::mobile::{MobileMarkdown, MobileMarkdownLink, MobileMarkdownNode};

#[derive(Default)]
pub(super) struct Links {
    project: Vec<(Item, String)>,
    web: Vec<(Item, String)>,
}

fn web_url(url: &str) -> bool {
    let Some(authority) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    else {
        return false;
    };
    let host = authority.split(['/', '?', '#']).next().unwrap_or_default();
    !host.is_empty()
        && !host.contains('@')
        && url.len() <= 2048
        && !url
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
}

fn collect(nodes: &MobileMarkdown, entries: &mut Links) {
    for node in nodes {
        let MobileMarkdownNode::Element {
            target, children, ..
        } = node
        else {
            continue;
        };
        let (rows, value) = match target {
            Some(MobileMarkdownLink::Project { id }) => (&mut entries.project, id),
            Some(MobileMarkdownLink::Web { url }) if web_url(url) => (&mut entries.web, url),
            Some(MobileMarkdownLink::Web { .. }) => continue,
            None => {
                collect(children, entries);
                continue;
            }
        };
        let label: String = children
            .iter()
            .filter_map(|node| match node {
                MobileMarkdownNode::Text(label) => Some(label.as_str()),
                _ => None,
            })
            .collect();
        let title = if label.is_empty() {
            "Open link".into()
        } else {
            label
        };
        rows.push((Item::new(next_page_id(), title), value.clone()));
    }
}

impl Form {
    pub(super) fn previews(
        &self,
        q: &MobileQuestion,
        theme: &Theme,
        connection: &pages::Connection,
        parts: &mut Vec<View<Action>>,
    ) -> u16 {
        let entries = self.links.get_or_init(|| {
            let mut links = Links::default();
            if let Some(md) = q.markdown.get(self.index) {
                for doc in md.question.iter().chain(md.previews.iter().flatten()) {
                    collect(doc, &mut links);
                }
            }
            links
        });
        let rows = |items: &[(Item, String)]| {
            Rows::new(items.iter().map(|(item, _)| item.clone())).expect("unique link keys")
        };
        let mut height = 0;
        if connection.device.scopes.contains(&MobileScope::Diff) && !entries.project.is_empty() {
            height += self.action_rows(
                theme,
                "question-links",
                "Project files",
                rows(&entries.project),
                |key| Action::Changes(changes::Change::Preview(key)),
                parts,
            );
        }
        if connection.open_web.is_some() && !entries.web.is_empty() {
            height += self.action_rows(
                theme,
                "question-web",
                "Web links",
                rows(&entries.web),
                |key| Action::Question(Edit(Change::OpenWeb(key))),
                parts,
            );
        }
        height
    }
}

impl Transcript {
    pub(in crate::companion) fn question_preview(&self, key: u64) -> Option<pages::TextSource> {
        let form = self.form.as_ref()?;
        let (_, link) = form
            .links
            .get()?
            .project
            .iter()
            .find(|(item, _)| item.id == key)?;
        let review = self.source().question.as_ref()?;
        Some(pages::TextSource::QuestionLink {
            link: link.clone(),
            review: Arc::new(review.clone()),
        })
    }
}

impl Inbox {
    pub(super) fn open_question_web_link(&mut self, key: u64) {
        if !self.foreground || self.reading || self.commands.busy() || self.changes.is_some() {
            return;
        }
        let Some(connection) = &self.pages.connection else {
            return;
        };
        let device = &connection.device;
        if device.revoked
            || !device.scopes.contains(&MobileScope::Read)
            || device.expires_at_ms <= bruhs_models::EpochMs::now().as_millis()
        {
            return;
        }
        let Some(open) = &connection.open_web else {
            return;
        };
        let Some(History::Ready(history)) = &mut self.history else {
            return;
        };
        let Some(form) = history.form.as_mut() else {
            return;
        };
        let Some((_, url)) = form
            .links
            .get()
            .and_then(|links| links.web.iter().find(|(item, _)| item.id == key))
        else {
            return;
        };
        if !open(url) {
            form.error = Some("Couldn’t open this link.");
        }
    }
}

#[test]
fn question_web_links_require_a_plain_http_or_https_destination() {
    for invalid in [
        "file:///tmp/a",
        "mailto:mail",
        "data:text/plain,hello",
        "https://",
        "https:///path",
        "http://x@y",
        "http://ex ample.org",
        "https://example.invalid\n",
    ] {
        assert!(!web_url(invalid), "{invalid:?}");
    }
    assert!(web_url("http://localhost:8080/path"));
    assert!(web_url("https://example.invalid/?page=1#review"));
}
