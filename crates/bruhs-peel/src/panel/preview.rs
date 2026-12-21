#[cfg(target_os = "macos")]
mod display;

use super::{appearance, Action, Backend, Context, Event, Item, Rows, Server};
use crate::icons;
use bruhs_models::logic::preview::{local_server_url, normalize_preview_url};
use peel::{
    button, column, input, label, list_box, row, spacer, ControlStyle, Key, View, WebSession,
};
use std::{
    collections::HashSet,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
};

const ADDRESS: Key = "preview-url";
#[cfg(target_os = "macos")]
const SETTINGS: Key = "preview-settings";
const SCAN: Key = "preview-scan";
const OPEN: Key = "preview-external";

#[derive(Clone)]
pub(crate) enum Change {
    #[cfg(target_os = "macos")]
    Settings(super::preferences::Page),
    #[cfg(target_os = "macos")]
    Display(display::Adjust),
    Edit(String),
    Go,
    Refresh,
    Servers(Vec<Server>),
    Pick(u64),
    Reload,
    External,
    Opened(Arc<()>, bool),
    Clear,
}

fn change(event: Change) -> Action {
    Action::Panel(Event::Preview(event))
}

enum Browser {
    #[cfg(target_os = "macos")]
    Pending(std::path::PathBuf),
    Ready(WebSession),
    Blocked(&'static str),
}

impl Default for Browser {
    fn default() -> Self {
        Self::Ready(WebSession::default())
    }
}

#[derive(Default)]
pub(super) struct State {
    browser: Browser,
    pub(super) open_links_in_app: bool,
    pub(super) prefs: Arc<bruhs_ui::browser::BrowserPreferences>,
    pub(super) edits: Option<serde_json::Value>,
    #[cfg(target_os = "macos")]
    saved_viewport: Option<(u16, u16)>,
    draft: String,
    url: Option<String>,
    revision: u64,
    scanning: bool,
    servers: Rows,
    opening: Option<Arc<()>>,
    error: Option<&'static str>,
}

fn address(input: &str) -> Option<String> {
    let raw = input.trim();
    if raw.is_empty() || raw.starts_with('/') || input.chars().any(char::is_control) {
        return None;
    }
    let first = raw.split(['/', '?', '#']).next()?;
    let url = if first.eq_ignore_ascii_case("http:") || first.eq_ignore_ascii_case("https:") {
        let (scheme, rest) = raw.split_once("://")?;
        normalize_preview_url(&format!("{}://{rest}", scheme.to_ascii_lowercase()))?
    } else {
        if let Some((host, port)) = first.split_once(':') {
            if !first.starts_with('[')
                && (!(host.eq_ignore_ascii_case("localhost") || host.contains('.'))
                    || port.parse::<u16>().ok()? == 0)
            {
                return None;
            }
        }
        normalize_preview_url(raw)?
    };
    let authority = url.split_once("://")?.1.split(['/', '?', '#']).next()?;
    if !authority.ends_with(']') {
        if let Some((_, port)) = authority.rsplit_once(':') {
            if port.parse::<u16>().ok()? == 0 {
                return None;
            }
        }
    }
    super::valid_preview_url(&url).then_some(url)
}

fn servers(items: Vec<Server>) -> Rows {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let mut seen = HashSet::new();
    Rows::new(items.into_iter().filter_map(|server| {
        if server.port == 0 || !seen.insert(server.port) {
            return None;
        }
        let command: String = server
            .command
            .chars()
            .take(96)
            .filter(|c| !c.is_control())
            .collect();
        let row = Item::new(
            NEXT.fetch_add(1, Ordering::Relaxed),
            local_server_url(server.port),
        );
        Some(if command.is_empty() {
            row
        } else {
            row.detail(command)
        })
    }))
    .expect("distinct listener rows")
}

impl State {
    #[cfg(target_os = "macos")]
    pub(super) fn defer(&mut self, source: std::path::PathBuf) {
        self.browser = Browser::Pending(source);
    }

    pub(super) fn configure(&mut self, settings: super::preferences::Page) {
        if let Ok((_, prefs)) = &settings {
            self.prefs = prefs.clone();
        }
        self.open_links_in_app = settings
            .as_ref()
            .is_ok_and(|(_, prefs)| prefs.open_links_in_app);
        let options = settings.map(|(options, _)| options);
        #[cfg(target_os = "macos")]
        {
            self.saved_viewport = options.as_ref().ok().and_then(|options| options.viewport);
        }
        self.browser = match options.and_then(WebSession::new) {
            Ok(session) => Browser::Ready(session),
            Err(message) => Browser::Blocked(message),
        };
    }

    pub(super) fn options(&self) -> Result<&peel::WebOptions, &'static str> {
        match &self.browser {
            Browser::Ready(session) => Ok(session.options()),
            Browser::Blocked(message) => Err(message),
            #[cfg(target_os = "macos")]
            Browser::Pending(_) => Err("Pending"),
        }
    }

    #[cfg(target_os = "macos")]
    pub(super) fn link_settings(&self) -> Result<Option<&std::path::Path>, &'static str> {
        match &self.browser {
            Browser::Pending(path) => Ok(Some(path)),
            Browser::Ready(_) => Ok(None),
            Browser::Blocked(message) => Err(message),
        }
    }

    #[cfg(target_os = "macos")]
    fn typed_address(&self) -> Option<String> {
        if self.options().is_err() {
            return address(&self.draft);
        }
        let text = self.draft.trim();
        if self.draft.chars().any(char::is_control)
            || text.starts_with('/')
            || text.contains('\\')
            || text.bytes().all(|c| c.is_ascii_digit()) && text.parse::<u16>().is_err()
        {
            return None;
        }
        let url = self.prefs.address(text)?;
        address(&url)
    }

    pub(super) fn apply(&mut self, page: super::preferences::Page) -> Result<(), &'static str> {
        let (next, prefs) = page?;
        let current = self.options()?;
        if next.profile != current.profile {
            let session = WebSession::new(next)?;
            #[cfg(target_os = "macos")]
            if let Browser::Ready(old) = &self.browser {
                old.retire();
            }
            self.reset();
            self.browser = Browser::Ready(session);
        } else if let Browser::Ready(session) = &mut self.browser {
            let old = self.prefs.page_settings();
            let new = prefs.page_settings();
            if old.appearance != new.appearance
                || old.zoom_percent != new.zoom_percent
                || old.viewport != new.viewport
            {
                session.set_display(next.appearance, next.zoom_percent, next.viewport)?;
            }
        }
        #[cfg(target_os = "macos")]
        {
            self.saved_viewport = next.viewport;
        }
        self.open_links_in_app = prefs.open_links_in_app;
        self.prefs = prefs;
        Ok(())
    }

    pub(super) fn reset(&mut self) {
        let browser = match std::mem::take(&mut self.browser) {
            Browser::Ready(session) => Browser::Ready(session.fresh()),
            other => other,
        };
        *self = Self {
            browser,
            #[cfg(target_os = "macos")]
            saved_viewport: self.saved_viewport,
            open_links_in_app: self.open_links_in_app,
            prefs: self.prefs.clone(),
            edits: self.edits.take(),
            ..Default::default()
        };
    }

    pub(super) fn open(&mut self, service: Arc<dyn Backend>, cx: &mut Context<Action>) {
        cx.focus(ADDRESS);
        #[cfg(target_os = "macos")]
        if let Browser::Pending(path) = &self.browser {
            let path = path.clone();
            cx.latest(SETTINGS, move || {
                change(Change::Settings(super::preferences::read(&path)))
            });
        }
        if self.url.is_none() && !self.scanning {
            self.scan(service, cx);
        }
    }

    fn scan(&mut self, service: Arc<dyn Backend>, cx: &mut Context<Action>) {
        self.scanning = true;
        cx.latest(SCAN, move || {
            change(Change::Servers(service.preview_servers()))
        });
    }

    pub(super) fn deactivate(&mut self, cx: &mut Context<Action>) {
        #[cfg(target_os = "macos")]
        cx.cancel(SETTINGS);
        self.stop_scan(cx);
    }

    fn stop_scan(&mut self, cx: &mut Context<Action>) {
        cx.cancel(SCAN);
        self.scanning = false;
        self.opening = None;
    }

    pub(super) fn navigate(&mut self, url: Option<String>, cx: &mut Context<Action>) {
        cx.focus(ADDRESS);
        let Some(url) = url else {
            self.error =
                Some("Enter an HTTP or HTTPS address without credentials, or a local port.");
            return;
        };
        self.stop_scan(cx);
        self.servers = Rows::default();
        self.error = None;
        self.draft.clone_from(&url);
        self.url = Some(url);
        self.revision += 1;
    }

    pub(super) fn update(
        &mut self,
        event: Change,
        service: Arc<dyn Backend>,
        cx: &mut Context<Action>,
    ) {
        match event {
            #[cfg(target_os = "macos")]
            Change::Settings(settings) if matches!(self.browser, Browser::Pending(_)) => {
                self.configure(settings)
            }
            #[cfg(target_os = "macos")]
            Change::Display(adjust) if self.url.is_some() => {
                if let Browser::Ready(session) = &mut self.browser {
                    adjust.apply(session, self.saved_viewport);
                }
            }
            Change::Edit(value) => {
                self.draft = value;
                self.error = None;
            }
            Change::Go => {
                #[cfg(target_os = "macos")]
                let target = self.typed_address();
                #[cfg(not(target_os = "macos"))]
                let target = address(&self.draft);
                self.navigate(target, cx);
            }
            Change::Refresh if self.url.is_none() => self.scan(service, cx),
            Change::Servers(items) if self.scanning && self.url.is_none() => {
                self.scanning = false;
                self.servers = servers(items);
            }
            Change::Pick(id) if self.url.is_none() => {
                if let Some(index) = self.servers.position(id) {
                    self.navigate(address(&self.servers.items()[index].label), cx);
                }
            }
            Change::Reload if self.url.is_some() => {
                self.revision += 1;
                self.error = None;
            }
            Change::External if self.opening.is_none() => {
                let Some(url) = self.url.clone() else { return };
                let ticket = Arc::new(());
                let pending = ticket.clone();
                if cx.submit(OPEN, move || {
                    change(Change::Opened(ticket, service.open_preview(&url).is_ok()))
                }) {
                    self.opening = Some(pending);
                    self.error = None;
                } else {
                    self.error = Some("A browser request is still in progress.");
                }
            }
            Change::Opened(ticket, ok)
                if self
                    .opening
                    .as_ref()
                    .is_some_and(|p| Arc::ptr_eq(p, &ticket)) =>
            {
                self.opening = None;
                if !ok {
                    self.error = Some("Couldn’t open the preview in your browser.");
                }
            }
            Change::Clear if self.url.is_some() => {
                self.deactivate(cx);
                self.reset();
                self.open(service, cx);
            }
            _ => {}
        }
    }

    fn toolbar(&self, width: u16) -> View<Action> {
        let theme = appearance::theme();
        let mut style = appearance::outline(&theme, theme.surface);
        style.text.font = appearance::prose().code;
        style.text.size = 12;
        style.radius = 4;
        style.accessibility_label = Some("Preview URL".into());
        let address = input(ADDRESS, "http://localhost:3000", &self.draft, |s| {
            change(Change::Edit(s))
        })
        .on_submit(change(Change::Go))
        .select_on_focus()
        .control_style(style)
        .height(30);
        let go = button("preview-go", "Go", change(Change::Go))
            .width(44)
            .height(30)
            .control_style(ControlStyle {
                text: appearance::small_action(),
                accessibility_label: Some("Open URL".into()),
                ..Default::default()
            });
        let mut header = vec![address, go];
        let mut rows = vec![];
        if self.url.is_some() {
            let compact = width < if cfg!(target_os = "macos") { 320 } else { 460 };
            let mut actions = Vec::new();
            if cfg!(target_os = "macos") {
                actions.push(
                    button("preview-reload", "Reload preview", change(Change::Reload))
                        .height(30)
                        .icon(appearance::icon(icons::REFRESH, "").bytes),
                );
            }
            actions.push(
                button(OPEN, "Open in browser", change(Change::External))
                    .enabled(self.opening.is_none())
                    .height(30)
                    .width(146)
                    .icon(appearance::icon(icons::EXTERNAL_LINK, "").bytes),
            );
            actions.push(
                button("preview-clear", "Clear", change(Change::Clear))
                    .height(30)
                    .width(64)
                    .icon(appearance::icon(icons::CLOSE, "").bytes),
            );
            if compact {
                rows.push(row(header).gap(6).height(30));
                header = actions;
            } else {
                header.extend(actions);
            }
        }
        rows.push(row(header).gap(6).height(30));
        let height = if rows.len() == 2 { 78 } else { 42 };
        column(rows)
            .gap(6)
            .height(height)
            .padding_xy(8, 6)
            .background(theme.surface)
    }

    fn picker(&self, width: u16) -> View<Action> {
        let theme = appearance::theme();
        let intro = label("preview-intro", "Enter a local URL to preview")
            .height(if width < 248 { 42 } else { 26 })
            .control_style(ControlStyle {
                centered: true,
                wrap_label: true,
                text: theme.body,
                ..Default::default()
            });
        let heading = label("preview-local", "Local servers").control_style(ControlStyle {
            text: appearance::small_action(),
            ..Default::default()
        });
        let refresh = button("preview-refresh", "Refresh", change(Change::Refresh))
            .height(28)
            .width(82)
            .icon(appearance::icon(icons::REFRESH, "").bytes);
        let title = row([heading, refresh]).gap(4).height(30).center_items();
        let body = if self.servers.items().is_empty() {
            let status = if self.scanning {
                "Scanning…"
            } else {
                "Nothing is listening on localhost."
            };
            column([
                label("preview-status", status)
                    .height(42)
                    .background(theme.surface)
                    .corner_radius(5)
                    .control_style(ControlStyle {
                        text: appearance::small_label(),
                        wrap_label: true,
                        centered: true,
                        ..Default::default()
                    }),
                spacer(),
            ])
        } else {
            list_box(
                "preview-servers",
                "Local servers",
                self.servers.clone(),
                |id| change(Change::Pick(id)),
            )
        };
        column([intro, title, body])
            .gap(8)
            .padding_xy(if width < 290 { 8 } else { 16 }, 16)
    }

    pub(super) fn view(&self, width: u16) -> View<Action> {
        let mut body = vec![self.toolbar(width)];
        let mut page = None;
        let mut error = self.error;
        if let Some(url) = &self.url {
            match &self.browser {
                Browser::Ready(session) => {
                    #[cfg(target_os = "macos")]
                    body.push(display::toolbar(session.options(), width));
                    page = Some(super::preview_surface(session, url, self.revision))
                }
                Browser::Blocked(message) => {
                    if cfg!(target_os = "macos") {
                        error = error.or(Some(*message));
                    } else {
                        page = Some(super::preview_surface(
                            &WebSession::default(),
                            url,
                            self.revision,
                        ));
                    }
                }
                #[cfg(target_os = "macos")]
                Browser::Pending(_) => {
                    page = Some(label("preview-wait", "Loading browser settings…"))
                }
            }
        }
        if let Some(error) = error {
            body.push(
                label("preview-error", error)
                    .height(if width < 280 { 62 } else { 44 })
                    .control_style(ControlStyle {
                        text: appearance::theme().body,
                        centered: true,
                        wrap_label: true,
                        ..Default::default()
                    }),
            );
        }
        body.push(if self.url.is_none() {
            self.picker(width)
        } else {
            page.unwrap_or_else(spacer)
        });
        column(body).gap(0)
    }
}
