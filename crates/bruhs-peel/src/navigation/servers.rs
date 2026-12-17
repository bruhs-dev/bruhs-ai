use super::*;
use bruhs_models::logic::preview;
use std::{
    collections::HashSet,
    sync::atomic::{AtomicU64, Ordering},
};

pub(super) const SCAN: Key = "palette-server-scan";

pub(super) struct Picker {
    previous: String,
    selected: u64,
    entries: Option<Vec<(u16, Item)>>,
    opening: Option<u64>,
    error: Option<&'static str>,
}

impl Picker {
    pub(super) fn empty(&self) -> &'static str {
        match &self.entries {
            None => preview::LOCAL_SERVERS_SCANNING,
            Some(entries) if entries.is_empty() => preview::LOCAL_SERVERS_NONE,
            _ => "No results",
        }
    }

    pub(super) fn hint(&self) -> &'static str {
        if let Some(error) = self.error {
            error
        } else if self.opening.is_some() {
            "Opening in your browser…"
        } else if self.entries.is_none() {
            preview::LOCAL_SERVERS_SCANNING_HINT
        } else {
            preview::LOCAL_SERVERS_OPEN_HINT
        }
    }
}

impl Menu {
    pub(super) fn scan_results(&mut self, entries: Vec<(u16, Item)>, cx: &mut Context<Action>) {
        if let Some(picker) = &mut self.servers {
            picker.entries = Some(entries);
            self.filter_servers(cx);
        }
    }

    pub(super) fn filter_servers(&mut self, cx: &mut Context<Action>) {
        let Some(picker) = &mut self.servers else {
            return;
        };
        picker.error = None;
        let Some(entries) = &picker.entries else {
            return;
        };
        self.targets.clear();
        let query = self.query.trim();
        let rows = entries.iter().filter_map(|(port, item)| {
            if !query.is_empty()
                && !preview::local_server_matches(
                    *port,
                    item.detail.as_deref().unwrap_or_default(),
                    query,
                )
            {
                return None;
            }
            self.targets.push(Target::Server(*port));
            Some(item.clone())
        });
        self.rows = Rows::new(rows).expect("distinct server rows");
        if let Some(first) = self.rows.items().first() {
            cx.select(self.list(), first.id);
        }
    }
}

impl Sidebar {
    pub(super) fn show_servers(&mut self, mut menu: Menu, selected: u64, cx: &mut Context<Action>) {
        let Some(service) = self.panel.service.clone() else {
            cx.focus(menu.restore);
            return;
        };
        menu.servers = Some(Box::new(Picker {
            previous: std::mem::take(&mut menu.query),
            selected,
            entries: None,
            opening: None,
            error: None,
        }));
        menu.rows = Rows::default();
        menu.targets.clear();
        cx.focus(menu.input());
        self.menu = Some(menu);
        cx.latest(SCAN, move || {
            static NEXT: AtomicU64 = AtomicU64::new(11);
            let mut seen = HashSet::new();
            let entries = service
                .preview_servers()
                .into_iter()
                .filter_map(|server| {
                    let port = server.port;
                    if port == 0 || !seen.insert(port) {
                        return None;
                    }
                    let id = NEXT.fetch_add(4, Ordering::Relaxed);
                    let mut row = Item::new(id, preview::local_server_label(port));
                    let command: String = server
                        .command
                        .chars()
                        .take(96)
                        .filter(|c| !c.is_control())
                        .collect();
                    if !command.is_empty() {
                        row = row.detail(command);
                    }
                    Some((port, row))
                })
                .collect();
            Action::Navigate(Event::Scanned(entries))
        });
    }

    pub(super) fn back_from_servers(&mut self, cx: &mut Context<Action>) {
        let Some(menu) = &mut self.menu else { return };
        let Some(picker) = menu.servers.take() else {
            return;
        };
        let (restore, list, input) = (menu.restore, menu.list(), menu.input());
        cx.cancel(SCAN);
        self.present(Page::Commands, restore, picker.previous, cx);
        cx.select(list, picker.selected);
        cx.focus(input);
    }

    pub(super) fn open_server(&mut self, key: u64, port: u16, cx: &mut Context<Action>) {
        let Some(picker) = self.menu.as_mut().and_then(|menu| menu.servers.as_mut()) else {
            return;
        };
        if picker.opening.is_some() {
            return;
        }
        let Some(service) = self.panel.service.clone() else {
            picker.error = Some("Local servers unavailable.");
            return;
        };
        if cx.submit("palette-browser", move || {
            let opened = service
                .open_preview(&preview::local_server_url(port))
                .is_ok();
            Action::Navigate(Event::Browser(key, opened))
        }) {
            picker.error = None;
            picker.opening = Some(key);
        } else {
            picker.error = Some("Another browser request is still opening.");
        }
    }

    pub(super) fn browser_result(&mut self, key: u64, ok: bool, cx: &mut Context<Action>) {
        let Some(picker) = self.menu.as_mut().and_then(|menu| menu.servers.as_mut()) else {
            return;
        };
        if picker.opening != Some(key) {
            return;
        }
        if ok {
            self.navigate(Event::Close, cx);
        } else {
            picker.opening = None;
            picker.error = Some("Could not open your browser.");
        }
    }
}

#[cfg(test)]
mod tests;
