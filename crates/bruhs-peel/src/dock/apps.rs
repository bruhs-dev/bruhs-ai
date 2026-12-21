use super::*;
use bruhs_models::num::ToFloatLossy;

fn destinations(
    terminal: bool,
    library: bool,
    boards: bool,
    inbox: bool,
    automations: bool,
    workbench: bool,
    crew: bool,
) -> impl Iterator<Item = (u64, &'static str, Page)> {
    [
        (0, "Chat", Page::Chat),
        (1, "Tasks", Page::Tasks),
        (2, "Agenda", Page::Calendar),
        (3, "Meetings", Page::Meetings),
    ]
    .into_iter()
    .chain(inbox.then_some((9, "Inbox", Page::Inbox)))
    .chain(boards.then_some((8, "Whiteboard", Page::Boards)))
    .chain(library.then_some((7, "Life", Page::Life)))
    .chain(library.then_some((5, "Knowledge", Page::Knowledge)))
    .chain(library.then_some((6, "People", Page::People)))
    .chain(terminal.then_some((4, "Terminal", Page::Terminal)))
    .chain([(10, "Search", Page::Search)])
    .chain(crew.then_some((13, "Crew", Page::Crew)))
    .chain(automations.then_some((11, "Agent workflows", Page::Automations)))
    .chain(workbench.then_some((12, "Workbench", Page::Workbench)))
}

impl Sidebar {
    pub(super) fn app_picker(&self, bounds: Rect) -> Dialog<Action> {
        const ROW_HEIGHT: u16 = 30;
        let theme = appearance::theme();
        let terminal = self.terminal.available();
        let active = destinations(
            terminal,
            self.dock.library.available(),
            self.dock.boards.storage.is_some(),
            self.inbox_available(),
            self.automations_available(),
            self.workbench_available(),
            self.crew_available(),
        )
        .find(|(_, _, target)| *target == self.dock.page)
        .expect("current workspace page")
        .0;
        let rows = Rows::new(
            destinations(
                terminal,
                self.dock.library.available(),
                self.dock.boards.storage.is_some(),
                self.inbox_available(),
                self.automations_available(),
                self.workbench_available(),
                self.crew_available(),
            )
            .map(|(id, name, _)| {
                let item = Item::new(id, name);
                if id == active {
                    item.trailing("✓")
                } else {
                    item
                }
            }),
        )
        .expect("distinct workspace views")
        .with_cells(ROW_HEIGHT, |item, theme| {
            let mut text = if item.trailing.is_some() {
                appearance::small_action()
            } else {
                appearance::small_label()
            };
            text.foreground = theme.body.foreground;
            let title = label("app-name", item.label.as_ref()).control_style(ControlStyle {
                text,
                ..Default::default()
            });
            let check = item.trailing.as_deref().map(|mark| {
                label("app-active", mark)
                    .control_style(ControlStyle {
                        text: peel::TextStyle {
                            foreground: theme.checks.map(|c| c.selected).or(text.foreground),
                            ..text
                        },
                        ..Default::default()
                    })
                    .width(14)
            });
            row(std::iter::once(title).chain(check))
                .gap(8)
                .padding_xy(10, 6)
        });
        let height = f64::from(ROW_HEIGHT) * rows.items().len().to_f64_lossy() + 12.;
        let list = list_box("apps-list", "Apps", rows, |id| action(Event::Pick(id)))
            .initial_selection(active)
            .active_row(active)
            .wrap_navigation();
        let width = (bounds.width - 16.).clamp(0., 232.);
        let height = (bounds.height - 60.).clamp(0., height);
        Dialog {
            bounds: Rect {
                x: 8.,
                y: (bounds.height - height - 56.).max(0.),
                width,
                height,
            },
            body: column([list])
                .padding(6)
                .background(theme.surface)
                .corner_radius(8),
            dismiss: action(Event::Close),
        }
    }

    pub(super) fn pick_app(&mut self, id: u64, cx: &mut Context<Action>) {
        if !self.dock.apps() {
            return;
        }
        let Some((_, _, destination)) = destinations(
            self.terminal.available(),
            self.dock.library.available(),
            self.dock.boards.storage.is_some(),
            self.inbox_available(),
            self.automations_available(),
            self.workbench_available(),
            self.crew_available(),
        )
        .find(|(key, _, _)| *key == id) else {
            return;
        };
        self.dock.overlay = Overlay::Closed;
        match destination {
            page @ (Page::Knowledge | Page::People) => self.open_library(page, cx),
            Page::Workbench => self.open_workbench(cx),
            Page::Crew => self.open_crew(cx),
            Page::Automations => self.open_automations(false, cx),
            Page::Search => self.open_search(cx),
            Page::Boards => self.open_boards(cx),
            Page::Inbox => self.open_inbox(cx),
            Page::Life => self.open_life(cx),
            Page::Tasks => self.show_tasks(cx),
            Page::Calendar => self.show_agenda(false, false, cx),
            Page::Meetings => self.show_agenda(true, false, cx),
            Page::Terminal => self.open_terminal_page(false, cx),
            Page::Chat => {
                if self.panel.overlay {
                    self.close_panel(cx);
                }
                cx.emit(action(Event::Chat));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use peel::{Control, Input, Session};

    #[test]
    fn apps_picker_keeps_the_active_page_and_switches_at_compact_width() {
        let mut ui = Session::new(Sidebar::fixture(), 390., 720.);
        assert!(ui.input("apps", Input::Activate));
        let picker = ui.node("apps-list").unwrap();
        assert_eq!(picker.selected, Some(0));
        let Control::List { rows, .. } = &picker.control else {
            panic!()
        };
        assert_eq!(rows.cell_height(), Some(30), "Use desktop menu row height");
        assert!(ui.input("apps-list", Input::Up));
        assert_eq!(ui.node("apps-list").unwrap().selected, Some(10));
        assert!(ui.input("apps-list", Input::Up));
        assert!(ui.input("apps-list", Input::Activate));
        assert_eq!(ui.take_focus(), Some("agenda-new"));
        assert_eq!(ui.node("agenda-new").unwrap().control.name(), "New note");
        ui.resize(1280., 720.);
        assert!(ui.input("apps", Input::Activate));
        let picker = ui.node("apps-list").unwrap();
        assert_eq!(picker.selected, Some(3));
        let Control::List { rows, .. } = &picker.control else {
            panic!()
        };
        assert_eq!(rows.items()[3].trailing.as_deref(), Some("✓"));
        assert!(rows.items()[2].trailing.is_none());
        assert!(ui.input("apps-list", Input::Cancel));
        assert_eq!(ui.take_focus(), Some("apps"));
        assert!(ui.input("apps", Input::Activate));
        ui.resize(390., 720.);
        assert!(ui.input("apps-list", Input::Down));
        assert_eq!(ui.node("apps-list").unwrap().selected, Some(10));
        assert!(ui.input("apps-list", Input::Down));
        assert!(ui.input("apps-list", Input::Activate));
        assert_eq!(ui.take_focus(), Some("draft"));
        assert!(ui.node("draft").is_some());
    }

    #[test]
    fn apps_picker_opens_meetings_directly_and_returns_to_calendar_without_creating_a_note() {
        let mut ui = Session::new(Sidebar::fixture(), 1280., 720.);
        assert!(ui.input("draft", Input::Edit("keep draft".into())));
        assert!(ui.input("apps", Input::Activate));
        let Control::List { rows, .. } = &ui.node("apps-list").unwrap().control else {
            panic!()
        };
        assert_eq!(
            rows.items()
                .iter()
                .map(|i| i.label.as_ref())
                .collect::<Vec<_>>(),
            ["Chat", "Tasks", "Agenda", "Meetings", "Search"]
        );
        ui.dispatch(action(Event::Pick(4)));
        assert!(ui.node("apps-list").is_some());
        assert!(ui.input("apps-list", Input::Open(3)));
        assert_eq!(ui.take_focus(), Some("agenda-new"));
        assert_eq!(ui.node("agenda-new").unwrap().control.name(), "New note");
        assert!(ui.dialog_bounds().is_none());
        ui.dispatch(action(Event::Pick(1)));
        assert!(ui.node("agenda-new").is_some());
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Up));
        assert!(ui.input("apps-list", Input::Activate));
        assert_eq!(ui.take_focus(), Some("agenda-new"));
        assert_eq!(ui.node("agenda-new").unwrap().control.name(), "New event");
        assert!(ui.input("apps", Input::Activate));
        assert_eq!(ui.node("apps-list").unwrap().selected, Some(2));
        assert!(ui.input("apps-list", Input::Open(0)));
        assert_eq!(ui.take_focus(), Some("draft"));
        assert_eq!(ui.model().threads[&ui.model().current].draft, "keep draft");
    }

    #[test]
    fn apps_picker_compact_return_to_chat_keeps_the_draft_accessible_after_a_resize() {
        let mut model = Sidebar::fixture();
        model.panel.service = Some(std::sync::Arc::new(crate::panel::tests::TestPanel));
        let mut ui = Session::new(model, 1280., 720.);
        assert!(ui.input("panel-toggle", Input::Activate));
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(1)));
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(0)));
        assert!(ui.node("panel-diff").is_some());
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(1)));
        assert!(ui.input("apps", Input::Activate));
        ui.resize(390., 720.);
        assert!(ui.input("apps-list", Input::Open(0)));
        assert!(ui.dialog_bounds().is_none(), "right panel covers the draft");
        assert_eq!(ui.take_focus(), Some("draft"));
        assert!(ui.input("draft", Input::Edit("continue".into())));
    }

    #[test]
    fn apps_picker_cancel_after_resize_returns_focus_to_a_visible_control() {
        let mut ui = Session::new(Sidebar::fixture(), 1280., 720.);
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(1)));
        assert!(ui.input("apps", Input::Activate));
        ui.resize(390., 720.);
        assert!(ui.input("apps-list", Input::Cancel));
        assert!(ui.node("apps").is_none());
        assert_eq!(ui.take_focus(), Some("task-new"));
        assert!(ui.node("task-new").is_some());

        let mut model = Sidebar::fixture();
        model.panel.service = Some(std::sync::Arc::new(crate::panel::tests::TestPanel));
        let mut ui = Session::new(model, 1280., 720.);
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(0)));
        assert!(ui.input("panel-toggle", Input::Activate));
        assert!(ui.input("apps", Input::Activate));
        ui.resize(390., 720.);
        assert!(ui.dismiss_dialog());
        assert_eq!(ui.take_focus(), Some("panel-close"));
        assert!(ui.input("panel-close", Input::Activate));
        assert_eq!(ui.take_focus(), Some("draft"));
        assert!(ui.node("draft").is_some());
    }

    #[test]
    fn apps_picker_terminal_shortcut_reuses_the_open_shell_and_focuses_it() {
        use crate::terminal::{Shell, Status};
        use std::{cell::Cell, rc::Rc, task::Poll};
        struct Pending;
        impl Shell for Pending {
            fn poll(&mut self, _: &mut std::task::Context<'_>) -> Poll<Result<Status, String>> {
                Poll::Pending
            }
            fn input(&mut self, _: peel::DocumentKey) -> Result<(), String> {
                panic!()
            }
            fn resize(&mut self, _: u16, _: u16) -> Result<(), String> {
                Ok(())
            }
            fn screen(&self) -> peel::TextSnapshot {
                peel::TextBuffer::default().snapshot()
            }
            fn title(&self) -> String {
                "Local shell".into()
            }
        }
        let mut model = Sidebar::fixture();
        model.panel.service = Some(std::sync::Arc::new(crate::panel::tests::TestPanel));
        let started = Rc::new(Cell::new(false));
        let count = started.clone();
        model.terminal.launch = Some(Box::new(move |_| {
            assert!(!count.replace(true), "unexpected second shell");
            Box::new(Pending)
        }));
        let mut ui = Session::new(model, 1280., 720.);
        assert!(ui.input("panel-toggle", Input::Activate));
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(1)));
        assert!(ui.input("apps", Input::Activate));
        ui.resize(390., 720.);
        assert!(!started.get());
        assert!(ui.input("apps-list", Input::Open(4)));
        assert!(started.get());
        assert_eq!(ui.take_focus(), Some("terminal"));
        assert!(ui.node("terminal").is_some());
        assert!(ui.dialog_bounds().is_none());
        ui.resize(1280., 720.);
        assert!(ui.input("apps", Input::Activate));
        assert_eq!(ui.node("apps-list").unwrap().selected, Some(4));
        assert!(ui.input("apps-list", Input::Activate));
        assert_eq!(ui.take_focus(), Some("terminal"));
        assert!(ui.node("terminal").is_some());
    }
}
