//! Live Inbox updates: the server's mail event stream says which mailbox
//! changed and its new revision. The first page with no search refetches its
//! rows quietly; any other page offers "New mail" instead. An open thread is
//! kept current either way, and the composer is never touched.
use super::*;
use crate::server_client::SseMessage;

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
    #[expect(dead_code, reason = "the new-rows marker above the list reads it")]
    pub(super) new_above: usize,
    /// Another mailbox changed: the account chips' thread counts are out of
    /// date until the next Refresh reads the mailboxes again.
    pub(super) snapshot_stale: bool,
    /// The newest revision a hint announced for the shown mailbox.
    pub(super) hinted: i64,
    /// The stream's first `stream_opened` arrived; a later one is a reconnect.
    pub(super) opened: bool,
    /// A reconnect, which names no revision, still owes one pass.
    pub(super) reconnect_pending: bool,
    stream: Option<LiveStream>,
    task: Option<Task<()>>,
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

const LIVE_UNAVAILABLE: &str = "Live updates are unavailable; press Refresh to see new mail.";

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
                let applied = this.update(cx, |this, cx| match message {
                    SseMessage::Event(event) => this.on_mail_event(event, cx),
                    SseMessage::Undecodable => {
                        this.notice = Some(LIVE_UNAVAILABLE.into());
                        cx.notify();
                    }
                    // The stream reconnects on its own; its `stream_opened`
                    // then catches up.
                    SseMessage::Disconnected => {}
                });
                if applied.is_err() {
                    break;
                }
            }
        });
        self.live.opened = false;
        self.live.stream = Some(LiveStream {
            _worker: StreamWorker(worker),
            _reader: reader,
        });
    }

    pub(super) fn on_mail_event(&mut self, event: MailStreamEvent, cx: &mut Context<'_, Self>) {
        match event {
            MailStreamEvent::StreamOpened => {
                // A reconnect or a lagged stream may have missed changes.
                if std::mem::replace(&mut self.live.opened, true) {
                    self.live.reconnect_pending = true;
                    self.live_change(cx);
                }
            }
            MailStreamEvent::MailboxChanged(changed) => {
                if self.mailbox.as_deref() != Some(changed.mailbox_id.as_str()) {
                    // No request per hint: the next Refresh reads the counts.
                    self.live.snapshot_stale = true;
                    cx.notify();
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
    /// wait: its read returns the latest, and a live read skips it.
    fn live_change(&mut self, cx: &mut Context<'_, Self>) {
        if self.live.in_flight || self.rows_loading {
            self.live.queued = true;
            return;
        }
        self.live.reconnect_pending = false;
        if !self.live_list_mode() {
            self.live.new_mail = true;
            cx.notify();
        }
        self.live_refetch(cx);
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

    /// Reads the first page's rows (in live list mode) and the open thread
    /// again, without a loading state. A newer reload, a page or a mailbox
    /// change drops what it reads.
    pub(super) fn live_refetch(&mut self, cx: &mut Context<'_, Self>) {
        self.live_fetch(self.live_list_mode(), cx);
    }

    /// `rows`: read the first page too, not only the open thread.
    fn live_fetch(&mut self, rows: bool, cx: &mut Context<'_, Self>) {
        let (Some(snapshot), Some(mailbox)) = (&self.snapshot, &self.mailbox) else {
            return;
        };
        let browse = rows.then(|| MailBrowseQuery {
            host_id: snapshot.host_id.clone(),
            query: String::new(),
            filter: self.filter,
            page: 0,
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
                        this.apply_live_rows(page, cx);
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
    pub(super) fn apply_live_rows(&mut self, page: MailThreadsPage, cx: &mut Context<'_, Self>) {
        if self.mailbox.as_deref() != Some(page.mailbox_id.as_str())
            || !self.live_list_mode()
            || self
                .rows
                .as_ref()
                .is_some_and(|rows| page.revision <= rows.revision)
        {
            return;
        }
        self.rows = Some(page);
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
                .self_start()
                .child("New mail"),
                cx,
                |this, window, cx| this.show_new_mail(window, cx),
            )
        })
    }

    pub(super) fn render_removed_notice(&self) -> Option<impl IntoElement> {
        self.live.removed_notice.map(|provider| {
            div()
                .debug_selector(|| "desktop-mail-thread-removed".into())
                .child(status(removed_notice(provider)))
        })
    }
}

/// The reader's notice for an open thread its provider no longer has.
pub(super) const fn removed_notice(provider: ServiceProvider) -> &'static str {
    match provider {
        ServiceProvider::Outlook => "This conversation was removed from Outlook.",
        _ => "This conversation was removed from Gmail.",
    }
}
