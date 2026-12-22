use super::{file::Checkout, Action, Context, Event, Sidebar};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// Local Git identity for grouping checkouts. The repository key must omit credentials.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repository {
    pub repository: String,
    pub relative_path: String,
    pub label: String,
}

pub(crate) type Identities = Arc<[(String, Option<Repository>)]>;

impl Sidebar {
    pub(crate) fn regroup_checkout(&mut self, path: &str, cx: &mut Context<Action>) {
        self.panel.repository_scan = None;
        let checkouts = self.dock.board.checkouts();
        self.folders.update(&checkouts.grouping, path, None);
        self.refresh();
        self.check_repositories(cx);
        cx.keep_selection("threads");
    }
    pub(super) fn check_repositories(&mut self, cx: &mut Context<Action>) {
        if !self.folders.enabled || self.live.is_none() {
            return;
        }
        let (Some(service), Some(trust)) = (self.panel.service.clone(), self.trust.host.clone())
        else {
            return;
        };
        let now = Instant::now();
        if self.panel.repository_scan.is_some_and(|(count, at)| {
            count == self.projects.len() && now.duration_since(at) < Duration::from_secs(30)
        }) {
            return;
        }
        let checkouts = self.dock.board.checkouts();
        let paths: Vec<_> = self
            .projects
            .iter()
            .filter(|p| !p.path.is_empty() && !checkouts.grouping.separate(&p.path))
            .map(|p| p.path.clone())
            .collect();
        self.panel.repository_scan = Some((self.projects.len(), now));
        if paths.is_empty() {
            return;
        }
        cx.latest("sidebar-repositories", move || {
            let results: Identities = paths
                .into_iter()
                .map(|path| {
                    let repo = Checkout::project(&path, Some(trust.clone()));
                    let identity = repo
                        .trusted_root()
                        .ok()
                        .and_then(|root| service.repository(root));
                    (path, identity)
                })
                .collect();
            Action::Panel(Event::Repositories(results))
        });
    }

    pub(super) fn repositories_loaded(&mut self, results: &Identities, cx: &mut Context<Action>) {
        if !self.folders.enabled {
            return;
        }
        let checkouts = self.dock.board.checkouts();
        let mut changed = false;
        for (path, repo) in results.iter() {
            changed |= self
                .folders
                .update(&checkouts.grouping, path, repo.as_ref());
        }
        if changed {
            self.refresh();
            cx.keep_selection("threads");
        }
    }
}

const ICONS: peel::Key = "sidebar-project-icons";
pub(crate) type Icons = Arc<[(String, Arc<[u8]>)]>;

impl Sidebar {
    pub(crate) fn reset_project_icons(&mut self, cx: &mut Context<Action>) {
        cx.cancel(ICONS);
        if self.project_marks.reset_discovery() {
            self.refresh();
            cx.keep_selection("threads");
        }
        self.check_project_icons(cx);
    }

    pub(crate) fn check_project_icons(&mut self, cx: &mut Context<Action>) {
        if !cfg!(target_os = "macos") || self.live.is_none() || self.project_marks.scanning {
            return;
        }
        let (Some(service), Some(trust)) = (self.panel.service.clone(), self.trust.host.clone())
        else {
            return;
        };
        let marks = &mut self.project_marks;
        let mut paths = Vec::new();
        for project in &self.projects[marks.scanned..] {
            marks.scanned += 1;
            if marks.needs_icon(&project.path) {
                paths.push(project.path.clone());
                if paths.len() == 16 {
                    break;
                }
            }
        }
        if paths.is_empty() {
            return;
        }
        marks.scanning = true;
        cx.latest(ICONS, move || {
            let results = paths
                .into_iter()
                .filter_map(|path| {
                    let checkout = Checkout::project(&path, Some(trust.clone()));
                    let bytes = service.project_icon(checkout.trusted_root().ok()?)?;
                    Some((path, Arc::from(bytes)))
                })
                .collect();
            Action::Panel(Event::ProjectIcons(results))
        });
    }

    pub(super) fn project_icons_loaded(&mut self, results: &Icons, cx: &mut Context<Action>) {
        self.project_marks.scanning = false;
        let mut changed = false;
        for (path, bytes) in results.iter() {
            changed |= self.project_marks.discovered(path, bytes);
        }
        if changed {
            self.refresh();
            cx.keep_selection("threads");
        }
        self.check_project_icons(cx);
    }
}
