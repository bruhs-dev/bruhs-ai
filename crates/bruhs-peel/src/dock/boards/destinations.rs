use super::{board::BoardLink, edit, Action, Command, Context, Page, Sidebar};

fn web_target(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    !host.is_empty()
        && !host.contains('@')
        && !host.starts_with(':')
        && !url
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
}

pub(super) fn open(
    sidebar: &mut Sidebar,
    link: &BoardLink,
    cx: &mut Context<Action>,
) -> Result<(), String> {
    let boards = &sidebar.dock.boards;
    let project = boards.project.as_str();
    if sidebar.dock.page != Page::Boards || boards.busy || boards.blocked || sidebar.dock.open() {
        return Err("Open this board again to follow its links.".into());
    }
    link.validate().map_err(|e| e.to_string())?;
    let current = &sidebar.threads[&sidebar.current];
    let root = current.project.map_or(Some(""), |i| {
        sidebar.projects.get(i).map(|p| p.path.as_str())
    });
    if root != Some(project) || current.reply.project_path() != project {
        return Err("The project changed. Reopen the board.".into());
    }
    match link {
        BoardLink::Thread { id } => {
            let thread = sidebar
                .threads
                .get(id)
                .filter(|thread| {
                    thread.project == current.project
                        && thread.reply.project_path() == project
                        && usize::try_from(thread.key)
                            .ok()
                            .and_then(|i| sidebar.ids.get(i))
                            == Some(id)
                })
                .ok_or("That thread is unavailable in this project.")?;
            let key = thread.key;
            sidebar.activate_thread(key, cx);
            sidebar.schedule_checkpoint(cx, false);
        }
        BoardLink::File {
            path,
            start_line,
            end_line,
        } => {
            if project.is_empty() || !sidebar.panel.available() {
                return Err("Project file previews are unavailable.".into());
            }
            sidebar.dock.page = Page::Chat;
            sidebar.compact_detail = true;
            sidebar.preview_file(path, *start_line, *end_line, cx);
        }
        BoardLink::PullRequest { url } => {
            if !web_target(url) {
                return Err("Use an HTTPS pull request URL without credentials.".into());
            }
            let service = sidebar
                .dock
                .about
                .as_ref()
                .ok_or("Opening web links is unavailable.")?;
            let open = service.open.clone();
            let url = url.clone();
            cx.latest("board-open-pr", move || {
                edit(Command::WebOpened(open(&url)))
            });
        }
        _ => return Err("That link is unavailable.".into()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panel::{Backend, Read, Snapshot};
    use peel::{App, Control, Rect, Session, View};
    use std::{
        future::Future,
        pin::Pin,
        sync::{Arc, Mutex},
    };

    const ROOT: &str = "/fixture/project";

    struct Probe {
        sidebar: Sidebar,
        link: BoardLink,
        result: Option<Result<(), String>>,
    }

    impl App for Probe {
        type Action = Action;
        fn prepare_view(&mut self, bounds: Rect) {
            self.sidebar.prepare_view(bounds);
        }
        fn view(&self) -> View<Action> {
            self.sidebar.view()
        }
        fn update(&mut self, action: Action, cx: &mut Context<Action>) {
            if matches!(action, Action::ToggleSidebar) {
                self.result = Some(open(&mut self.sidebar, &self.link, cx));
            } else {
                self.sidebar.update(action, cx);
            }
        }
    }

    fn fixture() -> Sidebar {
        let mut sidebar = Sidebar::fixture();
        sidebar.dock.page = Page::Boards;
        sidebar.dock.boards.project = ROOT.into();
        let index = sidebar.projects.len();
        sidebar.projects.push(crate::projects::Project {
            name: "Fixture".into(),
            path: ROOT.into(),
        });
        for id in ["thread-0", "thread-4"] {
            let thread = sidebar.threads.get_mut(id).unwrap();
            thread.project = Some(index);
            thread.reply.set_project_path(Some(ROOT.into()));
        }
        sidebar
    }

    fn activate(sidebar: Sidebar, link: BoardLink, success: bool) -> Session<Probe> {
        let mut ui = Session::new(
            Probe {
                sidebar,
                link,
                result: None,
            },
            1280.,
            640.,
        );
        ui.dispatch(Action::ToggleSidebar);
        assert_eq!(ui.model().result.as_ref().unwrap().is_ok(), success);
        ui
    }

    #[test]
    fn whiteboard_thread_links_require_a_visible_board_and_exact_project_identity() {
        for id in ["thread-4x", "thread-8"] {
            let mut ui = activate(fixture(), BoardLink::Thread { id: id.into() }, false);
            assert_eq!(ui.model().sidebar.current, "thread-0");
            assert_eq!(ui.take_focus(), None);
        }
        let target = BoardLink::Thread {
            id: "thread-4".into(),
        };
        let mut hidden = fixture();
        hidden.dock.page = Page::Chat;
        let mut ui = activate(hidden, target.clone(), false);
        assert!(ui.take_focus().is_none());
        let mut ui = activate(fixture(), target, true);
        assert_eq!(ui.model().sidebar.current, "thread-4");
        assert_eq!(ui.take_focus(), Some("draft"));
    }

    struct Files;
    impl Backend for Files {
        fn read(&self, root: &str, request: Read) -> Result<crate::panel::Page, String> {
            assert_eq!(root, ROOT);
            assert!(matches!(request, Read::File(path) if path == "src/main.rs"));
            Ok(crate::panel::Page::Source {
                body: "🍊\n東京\n".into(),
                note: String::new(),
            })
        }
        fn tasks(&self, _: Option<u64>) -> Pin<Box<dyn Future<Output = Snapshot>>> {
            panic!()
        }
        fn stop(&self, _: &str) -> Result<(), String> {
            panic!()
        }
        fn dismiss(&self, _: &str) -> Result<(), String> {
            panic!()
        }
    }

    #[test]
    fn whiteboard_file_links_open_only_inside_the_project_and_reveal_the_requested_lines() {
        let file = |path: &str| BoardLink::File {
            path: path.into(),
            start_line: 2,
            end_line: 2,
        };
        let mut sidebar = fixture();
        sidebar.panel.service = Some(Arc::new(Files));
        let mut ui = activate(sidebar, file("../outside"), false);
        assert!(ui.take_requests().is_empty());
        let mut stale = fixture();
        stale.panel.service = Some(Arc::new(Files));
        stale.dock.boards.project = "/fixture/other".into();
        let mut rejected = activate(stale, file("src/main.rs"), false);
        assert!(rejected.take_requests().is_empty());
        let mut sidebar = fixture();
        sidebar.panel.service = Some(Arc::new(Files));
        let mut ui = activate(sidebar, file("src/main.rs"), true);
        assert_eq!(ui.take_focus(), Some("panel-close"));
        let result = ui.take_requests().pop().unwrap().run().unwrap();
        assert!(ui.complete(result));
        let Control::Document {
            style: Some(style), ..
        } = &ui.node("panel-content").unwrap().control
        else {
            panic!()
        };
        assert_eq!(style.search_match, Some(2..4));
        assert_eq!(ui.take_focus(), None);
    }

    #[test]
    fn whiteboard_pr_links_require_explicit_activation_and_a_web_service() {
        let pr = |url: &str| BoardLink::PullRequest { url: url.into() };
        let url = "https://example.test/owner/repo/pull/7";
        let mut unavailable = activate(fixture(), pr(url), false);
        assert!(unavailable.take_requests().is_empty());
        let opened = Arc::new(Mutex::new(Vec::new()));
        let model = || {
            let mut sidebar = fixture();
            let recorded = opened.clone();
            sidebar.dock.about = Some(crate::chat::About {
                version: "test",
                load: || panic!(),
                open: Arc::new(move |url| {
                    recorded.lock().unwrap().push(url.to_owned());
                    true
                }),
            });
            sidebar
        };
        for bad in [
            "file:///etc/passwd",
            "https:///path",
            "https://user@example.test/",
            "https://bad host/",
            "https://a\\b",
        ] {
            let mut ui = activate(model(), pr(bad), false);
            assert!(ui.take_requests().is_empty());
        }
        let mut ui = activate(model(), pr(url), true);
        assert!(opened.lock().unwrap().is_empty());
        let result = ui.take_requests().pop().unwrap().run().unwrap();
        ui.dispatch(Action::Dock(crate::dock::Event::Chat));
        assert_eq!(ui.take_focus(), Some("draft"));
        ui.complete(result);
        assert_eq!(*opened.lock().unwrap(), [url]);
        assert_eq!(ui.take_focus(), None);
    }
}
