//! Live Inbox updates: the server's mail event stream says which mailbox
//! changed and its new revision. The first page with no search refetches its
//! rows quietly; any other page offers "New mail" instead. An open thread is
//! kept current either way, and the composer is never touched.
use super::*;
use crate::server_client::SseMessage;
use bruhs_models::num::ToFloatLossy as _;
use bruhs_ui::zoom::window_px;
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

/// What the Email view knows about mailbox changes it has not shown yet.
#[derive(Default)]
pub(super) struct LiveState {
    /// A live refetch is out; at most one runs at a time.
    pub(super) in_flight: bool,
    /// A change arrived while a fetch was out: run exactly one more after it.
    pub(super) queued: bool,
    /// Rows changed that this page or search does not show.
    pub(super) new_mail: bool,
    /// The open thread is gone from this provider's mailbox.
    pub(super) removed_notice: Option<ServiceProvider>,
    /// New threads a live update put above the row the reader kept in
    /// view: the "{n} new" marker.
    pub(super) new_above: usize,
    /// The scroll the rows were last drawn in; `None` while they are hidden.
    pub(super) pane: Option<Pane>,
    /// Where the rows were last drawn.
    pub(super) drawn: Rc<RefCell<DrawnRows>>,
    /// The thread open in the last frame drawn.
    shown_thread: Option<String>,
    /// The account chips' thread counts, read again after hints.
    pub(super) counts: Counts,
    /// The newest revision a hint on this connection announced for the
    /// shown mailbox.
    pub(super) hinted: i64,
    /// A `stream_opened`, which names no revision, still owes one pass.
    pub(super) reconnect_pending: bool,
    /// The next rows read is shown even at a lower revision: the stream
    /// opened again, maybe on a server that started over.
    relaxed: bool,
    /// Connections that failed since the stream last opened.
    failures: u8,
    /// The stream failed to connect too often: live updates are
    /// unavailable until it opens again.
    unreachable: bool,
    /// The stream sent a frame this view can't read: live updates are
    /// unavailable until a Refresh.
    pub(super) undecodable: bool,
    stream: Option<LiveStream>,
    task: Option<Task<()>>,
}

/// The account counts are read at most this often.
const COUNTS_EVERY: Duration = Duration::from_secs(2);

/// Reading the account chips' counts again after hints, at most once per
/// interval and one read at a time.
pub(super) struct Counts {
    /// Mailboxes hinted since the last read began.
    wanted: BTreeSet<String>,
    /// A read is waiting for its interval or out.
    busy: bool,
    /// When the last read began.
    last: Option<Instant>,
    every: Duration,
    task: Option<Task<()>>,
}

impl Default for Counts {
    fn default() -> Self {
        Self {
            wanted: BTreeSet::new(),
            busy: false,
            last: None,
            every: COUNTS_EVERY,
            task: None,
        }
    }
}

impl Counts {
    /// A Refresh reads every count: drop what is pending.
    pub(super) fn cancel(&mut self) {
        self.wanted.clear();
        self.busy = false;
        self.task = None;
    }

    /// No read is waiting or out.
    #[cfg(test)]
    pub(super) const fn idle(&self) -> bool {
        !self.busy
    }

    /// Tests read the counts as soon as a hint asks.
    #[cfg(test)]
    pub(super) fn set_every(&mut self, every: Duration) {
        self.every = every;
    }
}

/// The scroll the rows move with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Pane {
    /// The whole page (`desktop-mail-scroll`).
    Page,
    /// The list column beside the open thread in split view.
    List,
}

/// The height of a live strip: "New mail" above the rows, or the removed
/// notice above the reader. A strip sits outside the scroll it heads, so
/// Tab reaches it first. Its slot is kept, empty, wherever it can show, so
/// filling it moves nothing the reader sees.
pub(super) const LIVE_STRIP_PX: f32 = 44.0;

/// The scrolls a frame keeps a live strip's slot above.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(super) struct Strips {
    /// Above `desktop-mail-scroll`, which holds the rows or the thread.
    pub(super) page: bool,
    /// Above the split view's list column.
    pub(super) list: bool,
    /// Above the split view's reader.
    pub(super) reader: bool,
}

/// The rows as the last frame laid them out, and the row the next frame
/// keeps in place.
#[derive(Default)]
pub(super) struct DrawnRows {
    ids: Rc<[String]>,
    bounds: Vec<Bounds<Pixels>>,
    /// A row the next frame shows at this window top, as near as its pane
    /// allows.
    keep: Option<(String, Pixels)>,
}

/// A row in view, by thread id, and where the last frame drew it.
struct Seen {
    id: String,
    bounds: Bounds<Pixels>,
}

impl DrawnRows {
    /// The first row fully inside `view` that `kept` accepts.
    fn first_in(&self, view: Bounds<Pixels>, kept: impl Fn(&str) -> bool) -> Option<Seen> {
        let slack = window_px(0.5);
        self.ids
            .iter()
            .zip(&self.bounds)
            .find(|(id, row)| {
                row.top() >= view.top() - slack && row.bottom() <= view.bottom() + slack && kept(id)
            })
            .map(|(id, row)| Seen {
                id: id.clone(),
                bounds: *row,
            })
    }

    /// The first row fully in view that `kept` accepts, unless `scroll` is
    /// within one row of its top.
    fn anchor(&self, scroll: &ScrollHandle, kept: impl Fn(&str) -> bool) -> Option<Seen> {
        let height = self.bounds.first()?.size.height;
        if -scroll.offset().y <= height {
            return None;
        }
        self.first_in(scroll.bounds(), kept)
    }

    /// The row to keep in place when the rows move to another pane:
    /// `preferred` if it showed in `view`, else the first row in view.
    fn moving(&self, view: Bounds<Pixels>, preferred: Option<&str>) -> Option<(String, Pixels)> {
        preferred
            .and_then(|preferred| {
                self.ids
                    .iter()
                    .zip(&self.bounds)
                    .find(|(id, row)| {
                        id.as_str() == preferred
                            && row.bottom() > view.top()
                            && row.top() < view.bottom()
                    })
                    .map(|(id, row)| (id.clone(), row.top()))
            })
            .or_else(|| {
                self.first_in(view, |_| true)
                    .map(|seen| (seen.id, seen.bounds.top()))
            })
    }

    /// A frame laid out `ids`' rows at `bounds`, scrolling with `scroll`.
    /// A row to keep that it drew elsewhere scrolls back, and the next
    /// frame draws it there.
    pub(super) fn prepainted(
        &mut self,
        ids: &Rc<[String]>,
        mut bounds: Vec<Bounds<Pixels>>,
        scroll: Option<&ScrollHandle>,
        window: &mut Window,
        cx: &mut App,
    ) {
        bounds.truncate(ids.len());
        self.ids = ids.clone();
        self.bounds = bounds;
        let (Some(scroll), Some((id, top))) = (scroll, self.keep.take()) else {
            return;
        };
        let Some(row) = ids
            .iter()
            .position(|row| *row == id)
            .and_then(|index| self.bounds.get(index))
        else {
            return;
        };
        // In view, below the pane's top and above its bottom.
        let view = scroll.bounds();
        let lowest = (view.bottom() - row.size.height).max(view.top());
        let shift = top.max(view.top()).min(lowest) - row.top();
        if shift.abs() > window_px(0.5) {
            let scroll = scroll.clone();
            window.defer(cx, move |window, _| {
                let (offset, max) = (scroll.offset(), scroll.max_offset().y);
                scroll.set_offset(point(
                    offset.x,
                    (offset.y + shift).clamp(-max, Pixels::ZERO),
                ));
                window.refresh();
            });
        }
    }

    fn clear(&mut self) {
        self.ids = Rc::from([]);
        self.bounds.clear();
        self.keep = None;
    }
}

/// The stream reader and the task that applies its messages. Dropping it
/// (with the view) ends both.
struct LiveStream {
    _worker: StreamWorker,
    _reader: Task<()>,
}

struct StreamWorker(tokio::task::JoinHandle<()>);

impl Drop for StreamWorker {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Set by a test whose executor allows parking: the views it builds start
/// their event stream in the constructor, as the app's do.
#[cfg(test)]
pub(super) struct StreamInTests;

#[cfg(test)]
impl gpui::Global for StreamInTests {}

const LIVE_UNAVAILABLE: &str = "Live updates are unavailable; press Refresh to see new mail.";

/// Connections in a row that fail before the view says live updates are
/// unavailable.
const STREAM_FAILURES: u8 = 3;

impl ConnectedInbox {
    /// Subscribes to the server's mail event stream, replacing any earlier
    /// subscription.
    pub(super) fn start_live_updates(&mut self, cx: &mut Context<'_, Self>) {
        let Some(runtime) = cx
            .try_global::<DesktopState>()
            .map(|state| state.runtime.clone())
        else {
            return;
        };
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<SseMessage<MailStreamEvent>>();
        let client = Arc::new(self.client.clone());
        let worker =
            runtime.spawn(client.run_sse::<MailStreamEvent>(MAIL_EVENTS_STREAM.to_string(), tx));
        let reader = cx.spawn(async move |this, cx| {
            while let Some(message) = rx.recv().await {
                let applied = this.update(cx, |this, cx| this.on_stream_message(message, cx));
                if applied.is_err() {
                    break;
                }
            }
        });
        self.live.stream = Some(LiveStream {
            _worker: StreamWorker(worker),
            _reader: reader,
        });
    }

    pub(super) fn on_stream_message(
        &mut self,
        message: SseMessage<MailStreamEvent>,
        cx: &mut Context<'_, Self>,
    ) {
        match message {
            SseMessage::Event(event) => self.on_mail_event(event, cx),
            SseMessage::Undecodable => {
                self.live.undecodable = true;
                cx.notify();
            }
            // The stream reconnects on its own; its `stream_opened` then
            // catches up.
            SseMessage::Disconnected => {
                self.live.failures = self.live.failures.saturating_add(1);
                if self.live.failures == STREAM_FAILURES {
                    self.live.unreachable = true;
                    cx.notify();
                }
            }
        }
    }

    pub(super) fn on_mail_event(&mut self, event: MailStreamEvent, cx: &mut Context<'_, Self>) {
        match event {
            MailStreamEvent::StreamOpened => {
                self.live.failures = 0;
                // An unreadable frame still waits for a Refresh.
                if std::mem::take(&mut self.live.unreachable) {
                    cx.notify();
                }
                // Changes may have come before the stream first opened, while
                // it reconnected or while it fell behind, and the server may
                // have started over at lower revisions: read again, and
                // count hints from this connection only.
                self.live.reconnect_pending = true;
                self.live.relaxed = true;
                self.live.hinted = 0;
                self.live_change(cx);
                self.recount(cx);
            }
            MailStreamEvent::MailboxChanged(changed) => {
                self.count_changed(&changed, cx);
                if self.mailbox.as_deref() != Some(changed.mailbox_id.as_str()) {
                    return;
                }
                if changed.revision <= self.shown_revision() {
                    return;
                }
                self.live.hinted = changed.revision;
                self.live_change(cx);
            }
        }
    }

    /// `changed`'s chip count may be out of date, unless the snapshot
    /// already has that revision. A mailbox the snapshot doesn't list waits
    /// for a Refresh.
    fn count_changed(&mut self, changed: &MailboxRevision, cx: &mut Context<'_, Self>) {
        let listed = self
            .snapshot
            .iter()
            .flat_map(|snapshot| &snapshot.mailboxes)
            .find(|row| row.mailbox_id == changed.mailbox_id);
        if listed.is_none_or(|row| changed.revision <= row.revision) {
            return;
        }
        self.live.counts.wanted.insert(changed.mailbox_id.clone());
        self.read_counts(cx);
    }

    /// Every listed mailbox's chip count may be out of date, whatever its
    /// revision: the server may have started over at lower ones. The read
    /// stores its revisions, so later hints count from them.
    fn recount(&mut self, cx: &mut Context<'_, Self>) {
        let listed = self
            .snapshot
            .iter()
            .flat_map(|snapshot| &snapshot.mailboxes)
            .map(|row| row.mailbox_id.clone());
        self.live.counts.wanted.extend(listed);
        self.read_counts(cx);
    }

    /// Reads the mailboxes again for the hinted counts, an interval after
    /// the last read began, unless a read is already waiting or out.
    fn read_counts(&mut self, cx: &mut Context<'_, Self>) {
        let counts = &mut self.live.counts;
        if counts.busy || counts.wanted.is_empty() {
            return;
        }
        counts.busy = true;
        let wait = counts.last.map_or(Duration::ZERO, |last| {
            (last + counts.every).saturating_duration_since(Instant::now())
        });
        let interval = mail_request(cx, async move {
            tokio::time::sleep(wait).await;
            Ok(())
        });
        counts.task = Some(cx.spawn(async move |this, cx| {
            let _ = interval.await;
            let Ok((reading, read)) = this.update(cx, |this, cx| {
                this.live.counts.last = Some(Instant::now());
                let client = this.client.clone();
                (
                    std::mem::take(&mut this.live.counts.wanted),
                    mail_request(cx, async move { client.mailboxes().await }),
                )
            }) else {
                return;
            };
            let result = read.await;
            let _ = this.update(cx, |this, cx| {
                this.live.counts.busy = false;
                // A failed read waits for the next hint or Refresh.
                if let Ok(fresh) = result {
                    this.apply_counts(&reading, &fresh, cx);
                }
                this.read_counts(cx);
            });
        }));
    }

    /// The counts `fresh` has for the mailboxes in `reading`, the ones
    /// hinted before it began. Rows and selection stay; the view redraws only
    /// when a count changed.
    fn apply_counts(
        &mut self,
        reading: &BTreeSet<String>,
        fresh: &MailboxesSnapshot,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(snapshot) = self
            .snapshot
            .as_mut()
            .filter(|snapshot| snapshot.host_id == fresh.host_id)
        else {
            return;
        };
        let mut changed = false;
        for row in snapshot
            .mailboxes
            .iter_mut()
            .filter(|row| reading.contains(&row.mailbox_id))
        {
            let Some(new) = fresh
                .mailboxes
                .iter()
                .find(|new| new.mailbox_id == row.mailbox_id)
            else {
                continue;
            };
            changed |= (row.threads, row.drafts) != (new.threads, new.drafts);
            row.threads = new.threads;
            row.drafts = new.drafts;
            row.revision = new.revision;
        }
        if changed {
            cx.notify();
        }
    }

    /// The newest revision of the shown mailbox this view has shown or acted on.
    fn shown_revision(&self) -> i64 {
        self.rows
            .as_ref()
            .filter(|rows| self.mailbox.as_deref() == Some(rows.mailbox_id.as_str()))
            .map_or(0, |rows| rows.revision)
            .max(self.live.hinted)
    }

    /// Rows update in place on the first page with no search, for any filter.
    pub(super) fn live_list_mode(&self) -> bool {
        self.page == 0 && self.applied_query.is_empty()
    }

    /// The shown mailbox changed. A thread that is still opening needs no
    /// wait: its read returns the latest, and a live read skips it. Rows or
    /// accounts that are still loading are read again after they arrive.
    fn live_change(&mut self, cx: &mut Context<'_, Self>) {
        if self.live.in_flight || self.rows_loading || self.accounts_loading {
            self.live.queued = true;
            return;
        }
        self.live.reconnect_pending = false;
        self.live_fetch(true, cx);
    }

    /// A fetch finished: run the one queued behind it, unless the rows it
    /// returned already have the hinted revision. Then only an open thread
    /// is read again.
    pub(super) fn live_settled(&mut self, cx: &mut Context<'_, Self>) {
        if !std::mem::take(&mut self.live.queued) {
            return;
        }
        let shown = self
            .rows
            .as_ref()
            .filter(|rows| self.mailbox.as_deref() == Some(rows.mailbox_id.as_str()))
            .map_or(0, |rows| rows.revision);
        if self.live.reconnect_pending || self.live.hinted > shown {
            self.live_change(cx);
        } else {
            self.live_fetch(false, cx);
        }
    }

    /// Reads the shown page (`rows`) and the open thread again, without a
    /// loading state. In live list mode the page replaces the shown rows;
    /// elsewhere it is only compared with them, until they differ. A newer
    /// reload, a page or a mailbox change drops what it reads.
    fn live_fetch(&mut self, rows: bool, cx: &mut Context<'_, Self>) {
        let (Some(snapshot), Some(mailbox)) = (&self.snapshot, &self.mailbox) else {
            return;
        };
        // A page that already offers New mail is not read again until the
        // user loads one.
        let rows = rows && (self.live_list_mode() || !self.live.new_mail);
        let browse = rows.then(|| MailBrowseQuery {
            host_id: snapshot.host_id.clone(),
            query: self.applied_query.clone(),
            filter: self.filter,
            page: self.page,
            expected_revision: None,
        });
        let open = self
            .selected_thread
            .clone()
            .filter(|_| self.thread.is_some());
        if browse.is_none() && open.is_none() {
            return;
        }
        let (client, host, mailbox) = (
            self.client.clone(),
            snapshot.host_id.clone(),
            mailbox.clone(),
        );
        let (generation, detail_generation) = (self.generation, self.detail_generation);
        let relaxed = browse.is_some() && std::mem::take(&mut self.live.relaxed);
        self.live.in_flight = true;
        let operation = mail_request(cx, async move {
            let rows = async {
                match &browse {
                    Some(query) => Some(client.browse_mailbox(&mailbox, query).await),
                    None => None,
                }
            };
            let thread = async {
                match &open {
                    Some(external) => Some(client.mail_thread(&host, &mailbox, external).await),
                    None => None,
                }
            };
            Ok(tokio::join!(rows, thread))
        });
        self.live.task = Some(cx.spawn(async move |this, cx| {
            let result = operation.await;
            let _ = this.update(cx, |this, cx| {
                this.live.in_flight = false;
                // Live reads stay quiet: a failure waits for the next change.
                if let Ok((rows, thread)) = result {
                    if let Some(Ok(page)) = rows.filter(|_| this.generation == generation) {
                        if this.live_list_mode() {
                            this.apply_live_rows(page, relaxed, cx);
                        } else {
                            this.compare_live_rows(&page, relaxed, cx);
                        }
                    }
                    match thread.filter(|_| this.detail_generation == detail_generation) {
                        Some(Ok(thread)) => this.apply_live_thread(Some(thread), cx),
                        Some(Err(ServerError::Status { code, .. })) if code.as_u16() == 404 => {
                            this.apply_live_thread(None, cx);
                        }
                        _ => {}
                    }
                }
                this.live_settled(cx);
                cx.notify();
            });
        }));
    }

    /// Shows a newer first page in place, keeping the open thread selected.
    /// A reader scrolled down keeps the first row in view where it is, and
    /// the threads added above it are counted for the "{n} new" marker.
    /// `relaxed` (a read after the stream opened) and a page from another
    /// host show even at a lower revision: the server started over.
    pub(super) fn apply_live_rows(
        &mut self,
        page: MailThreadsPage,
        relaxed: bool,
        cx: &mut Context<'_, Self>,
    ) {
        if self.mailbox.as_deref() != Some(page.mailbox_id.as_str())
            || !self.live_list_mode()
            || self.rows.as_ref().is_some_and(|rows| {
                !relaxed && rows.host_id == page.host_id && page.revision <= rows.revision
            })
        {
            return;
        }
        if let Some(rows) = self
            .rows
            .as_mut()
            .filter(|rows| rows.rows == page.rows && rows.total_matches == page.total_matches)
        {
            // Nothing to draw: only remember that this revision is shown.
            rows.revision = page.revision;
            return;
        }
        if let (Some(pane), Some(shown)) = (self.live.pane, &self.rows) {
            let old = |id: &str| shown.rows.iter().position(|row| row.external_id == id);
            let new = |id: &str| page.rows.iter().position(|row| row.external_id == id);
            let scroll = self.pane_scroll(pane).clone();
            let mut drawn = self.live.drawn.borrow_mut();
            // The last frame may predate the shown rows (updates while the
            // view is hidden), so indexes come from the rows, not the frame.
            if let Some((from, to, seen)) = drawn
                .anchor(&scroll, |id| old(id).is_some() && new(id).is_some())
                .and_then(|seen| Some((old(&seen.id)?, new(&seen.id)?, seen)))
            {
                self.live.new_above += page.rows[..to]
                    .iter()
                    .filter(|row| old(&row.external_id).is_none())
                    .count();
                // Rows are one height (three single lines), so the offset is
                // known before the next layout; that frame corrects a miss.
                let moved = seen.bounds.size.height * (to.to_f32_lossy() - from.to_f32_lossy());
                let offset = scroll.offset();
                scroll.set_offset(point(offset.x, (offset.y - moved).min(Pixels::ZERO)));
                drawn.keep = Some((seen.id, seen.bounds.top()));
            }
        }
        self.rows = Some(page);
        cx.notify();
    }

    /// Outside live list mode the shown rows stay put. A page read again
    /// that differs from them, in its rows or its total, offers "New mail";
    /// the same page only records that its revision is shown.
    fn compare_live_rows(
        &mut self,
        page: &MailThreadsPage,
        relaxed: bool,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(rows) = self
            .rows
            .as_mut()
            .filter(|rows| rows.mailbox_id == page.mailbox_id)
        else {
            return;
        };
        if !relaxed && rows.host_id == page.host_id && page.revision <= rows.revision {
            return;
        }
        if rows.rows == page.rows && rows.total_matches == page.total_matches {
            rows.revision = page.revision;
        } else if !self.live.new_mail {
            self.live.new_mail = true;
            cx.notify();
        }
    }

    pub(super) fn pane_scroll(&self, pane: Pane) -> &ScrollHandle {
        match pane {
            Pane::Page => &self.page_scroll,
            Pane::List => &self.list_scroll,
        }
    }

    /// The frame about to be drawn shows the rows in `pane`, or hides them.
    /// Its top ends the marker, and so does hiding the rows.
    pub(super) fn show_rows_in(&mut self, pane: Option<Pane>) {
        let open = self.selected_thread.clone();
        let was_open = std::mem::replace(&mut self.live.shown_thread, open.clone());
        let old = std::mem::replace(&mut self.live.pane, pane);
        match (old, pane) {
            (old, new) if old == new => {
                if new.is_some_and(|new| self.pane_scroll(new).offset().y >= -window_px(0.5)) {
                    self.live.new_above = 0;
                }
            }
            // Opening a thread in split view or going Back: the opened (or
            // last open) row stays where it was on screen.
            (Some(old), Some(_)) => {
                let view = self.pane_scroll(old).bounds();
                let mut drawn = self.live.drawn.borrow_mut();
                drawn.keep = drawn.moving(view, open.or(was_open).as_deref());
            }
            (_, None) => {
                self.live.new_above = 0;
                self.live.drawn.borrow_mut().clear();
            }
            (None, Some(_)) => self.live.new_above = 0,
        }
    }

    /// Forgets the focus of rows no longer shown. If one of them had focus,
    /// the row now at its place takes it (the last row past the end, the
    /// list once it is empty), so the keyboard keeps working.
    pub(super) fn keep_row_focus(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let ids: Vec<&str> = self
            .rows
            .iter()
            .flat_map(|page| &page.rows)
            .map(|row| row.external_id.as_str())
            .collect();
        let mut focus = self.row_focus.borrow_mut();
        let lost = focus
            .iter()
            .find(|(id, handle)| !ids.contains(&id.as_str()) && handle.is_focused(window))
            .map(|(id, _)| id.clone());
        if let Some(lost) = lost {
            let drawn = self.live.drawn.borrow();
            let at = drawn.ids.iter().position(|id| *id == lost);
            let next = at.and_then(|at| ids.get(at)).or(ids.last());
            let handle = match next {
                Some(id) => focus
                    .entry((*id).to_owned())
                    .or_insert_with(|| cx.focus_handle().tab_stop(true))
                    .clone(),
                None => self.list_focus.clone(),
            };
            handle.focus(window, cx);
        }
        focus.retain(|id, _| ids.contains(&id.as_str()));
    }

    /// The slots the frame about to be drawn keeps for live strips, in
    /// split view when `split`. Only the user's own steps change them: "New
    /// mail" can show on a later page or a search, the removed notice
    /// whenever a thread is open.
    pub(super) fn strips(&self, split: bool) -> Strips {
        let new_mail = !self.live_list_mode();
        let notice = self.selected_thread.is_some();
        // In single view the page shows the rows or the open thread.
        Strips {
            page: !split && (notice || new_mail),
            list: split && new_mail,
            reader: split && notice,
        }
    }

    /// The header says live updates are unavailable.
    pub(super) const fn live_unavailable(&self) -> bool {
        self.live.unreachable || self.live.undecodable
    }

    /// The header's second line: `about` the view, or that live updates are
    /// unavailable. Either way it is one line as wide as the header gives
    /// it, so the page below never moves when the stream drops or returns.
    pub(super) fn render_subtitle(&self, about: &'static str) -> Div {
        div()
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .map(|el| {
                if self.live_unavailable() {
                    el.child(
                        status(LIVE_UNAVAILABLE)
                            .debug_selector(|| "desktop-mail-live-unavailable".into()),
                    )
                } else {
                    el.child(meta(about))
                }
            })
    }

    /// The marker's click: back to the top, where the new threads are.
    fn show_new_above(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(pane) = self.live.pane {
            self.pane_scroll(pane).set_offset(Point::default());
        }
        self.live.new_above = 0;
        cx.notify();
    }

    /// Keeps the open thread current: new messages appear and the message
    /// being read stays chosen. `None`: the thread was removed upstream, so
    /// it stays open with a notice.
    pub(super) fn apply_live_thread(
        &mut self,
        thread: Option<ConnectedMailThread>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(current) = &self.thread else {
            return;
        };
        let Some(thread) = thread else {
            self.live.removed_notice = Some(current.connected_mail.provider);
            cx.notify();
            return;
        };
        if self.selected_thread.as_deref()
            != Some(thread.connected_mail.external_thread_id.as_str())
        {
            return;
        }
        self.live.removed_notice = None;
        if *current == thread {
            return;
        }
        let reading = current
            .conversation
            .messages
            .get(self.message)
            .map(|message| message.id.clone());
        self.message = reading
            .and_then(|id| {
                thread
                    .conversation
                    .messages
                    .iter()
                    .position(|message| message.id == id)
            })
            .unwrap_or_else(|| {
                self.message
                    .min(thread.conversation.messages.len().saturating_sub(1))
            });
        self.thread = Some(thread);
        cx.notify();
    }

    /// "New mail": the first page of the current filter, without the search.
    pub(super) fn show_new_mail(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.query
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.applied_query.clear();
        self.page = 0;
        self.load_page(cx);
        cx.notify();
    }

    pub(super) fn render_new_mail(&self, cx: &Context<'_, Self>) -> Option<impl IntoElement> {
        self.live.new_mail.then(|| {
            on_press_view(
                web_button(
                    "desktop-mail-new-mail",
                    WebButtonVariant::Soft,
                    WebButtonSize::Default,
                    ButtonState::Enabled,
                )
                .aria_label("New mail")
                .debug_selector(|| "desktop-mail-new-mail".into())
                .child("New mail"),
                cx,
                |this, window, cx| this.show_new_mail(window, cx),
            )
        })
    }

    pub(super) fn new_marker_label(&self) -> Option<SharedString> {
        (self.live.new_above > 0).then(|| format!("{} new", self.live.new_above).into())
    }

    /// "{n} new", floating at the top of the pane the rows scroll in.
    pub(super) fn render_new_marker(&self, cx: &Context<'_, Self>) -> Option<impl IntoElement> {
        let label = self.new_marker_label()?;
        Some(
            div()
                .absolute()
                .top_2()
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .rounded(px(8.0))
                        .bg(theme::longan_950())
                        .child(on_press_view(
                            web_button(
                                "desktop-mail-new-marker",
                                WebButtonVariant::Soft,
                                WebButtonSize::Small,
                                ButtonState::Enabled,
                            )
                            .aria_label(label.clone())
                            .debug_selector(|| "desktop-mail-new-marker".into())
                            .child(label),
                            cx,
                            |this, _window, cx| this.show_new_above(cx),
                        )),
                ),
        )
    }

    pub(super) fn render_removed_notice(&self) -> Option<impl IntoElement> {
        let shown = self.thread.is_some() && !self.thread_loading;
        self.live.removed_notice.filter(|_| shown).map(|provider| {
            div()
                .debug_selector(|| "desktop-mail-thread-removed".into())
                .child(status(removed_notice(provider)))
        })
    }
}

/// The fixed row a live strip's button or notice sits in, empty space of
/// the same height while it has neither.
pub(super) fn live_strip() -> Div {
    div()
        .flex_shrink_0()
        .h(px(LIVE_STRIP_PX))
        .flex()
        .items_center()
}

/// The reader's notice for an open thread its provider no longer has.
pub(super) const fn removed_notice(provider: ServiceProvider) -> &'static str {
    match provider {
        ServiceProvider::Outlook => "This conversation was removed from Outlook.",
        _ => "This conversation was removed from Gmail.",
    }
}
