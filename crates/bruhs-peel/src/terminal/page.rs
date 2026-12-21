use super::*;

impl Sidebar {
    pub(crate) fn open_terminal_page(&mut self, new: bool, cx: &mut Context<Action>) {
        if !self.terminal.available() {
            return;
        }
        if self.panel.overlay {
            self.close_panel(cx);
        }
        self.details = None;
        self.dock.agenda.drawer = false;
        self.dock.page = dock::Page::Terminal;
        self.compact_detail = true;
        self.terminal_event(if new { Event::New } else { Event::Show }, cx);
    }

    fn terminal_page_width(&self, bounds: Rect) -> f64 {
        if self.visible && bounds.width >= bruhs_models::logic::layout::SM_BREAKPOINT {
            (bounds.width - f64::from(crate::tokens::SIDEBAR_WIDTH)).max(0.)
        } else {
            bounds.width
        }
    }

    pub(crate) fn prepare_terminal_page(&mut self, bounds: Rect) {
        let width = self.terminal_page_width(bounds);
        self.panel.prepare(bounds, bounds.width - width);
        if self.terminal.fit(bounds, width, true, true) {
            self.phone_terminal_changed();
        }
    }

    pub(crate) fn terminal_page(&self, compact: bool, bounds: Rect) -> View<Action> {
        let width = self.terminal_page_width(bounds);
        let header = row([
            self.dock_back(compact),
            label("terminal-page-title", "Terminal"),
            spacer(),
            button(
                "terminal-chat",
                "Back to chat",
                Action::Dock(dock::Event::Chat),
            )
            .width(108),
        ])
        .gap(8)
        .center_items()
        .height(44);
        let page = column([header, self.terminal.body(bounds, width, true)]).gap(0);
        row((self.visible && !compact)
            .then(|| self.sidebar(false))
            .into_iter()
            .chain([page]))
        .gap(0)
    }
}
