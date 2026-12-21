use super::*;
use bruhs_models::mobile::MobileTextPage;
use bruhs_ui::text::diff::{file_header, Hunk};
use pages::TextSource;

#[derive(Clone)]
pub enum Change {
    Show,
    Message(u64),
    Preview(u64),
    Reload,
    Resume,
    CheckAccess,
    AccessChecked(bool),
    Next,
    Previous,
    Close,
    Copy,
    Loaded(Option<MobileTextPage>),
}

#[derive(Default)]
pub(super) struct Changes {
    source: TextSource,
    page: Option<MobileTextPage>,
    previous: Vec<usize>,
    pending: Option<usize>,
    resume: Option<(usize, String)>,
    copied: bool,
    failed: bool,
}

impl Inbox {
    pub(super) fn changes(&mut self, event: Change, cx: &mut Context<Action>) {
        if matches!(event, Change::Close) {
            cx.cancel("diff");
            self.changes = None;
            self.follow(cx);
            return;
        }
        if !self.foreground {
            return;
        }
        let Some(thread) = self.opened().map(|t| t.id.clone()) else {
            return;
        };
        let source = match event {
            Change::Show => TextSource::Diff,
            Change::Preview(key) => {
                if !self.foreground || self.commands.busy() || self.changes.is_some() {
                    return;
                }
                let Some(History::Ready(history)) = &self.history else {
                    return;
                };
                let Some(source) = history.question_preview(key) else {
                    return;
                };
                source
            }
            Change::Message(index) => {
                let Some(History::Ready(history)) = &self.history else {
                    return;
                };
                let Some(source) = history.full_message(index) else {
                    return;
                };
                source
            }
            _ => {
                let Some(changes) = &self.changes else { return };
                changes.source.clone()
            }
        };
        let Some(connection) = self
            .pages
            .connection
            .as_ref()
            .filter(|c| c.device.scopes.contains(&source.scope()))
        else {
            return;
        };
        let read = connection.read.clone();
        if matches!(
            event,
            Change::Show | Change::Message(_) | Change::Preview(_) | Change::Reload
        ) {
            self.stop_media(cx);
            self.stop_follow(cx);
            cx.cancel("history");
            self.reading = false;
            self.commands.cancel_loading(cx);
            self.changes = Some(Changes {
                source: source.clone(),
                ..Default::default()
            });
        }
        let Some(changes) = &mut self.changes else {
            return;
        };
        let offset = match event {
            Change::Show | Change::Message(_) | Change::Preview(_) | Change::Reload => 0,
            Change::Resume => changes.resume.as_ref().map_or(0, |(offset, _)| *offset),
            Change::CheckAccess => {
                if changes.page.is_some() && changes.pending.is_none() {
                    cx.latest("diff", move || match read(pages::Request::CheckPreview) {
                        Ok(pages::Data::PreviewAllowed) => {
                            Action::Changes(Change::AccessChecked(true))
                        }
                        Err(paired::Failure::Access) => {
                            Action::Connection(paired::Event::Failed(paired::Failure::Access))
                        }
                        _ => Action::Changes(Change::AccessChecked(false)),
                    });
                }
                return;
            }
            Change::AccessChecked(allowed) => {
                if allowed {
                    changes.check_later(cx);
                } else {
                    changes.suspend(cx);
                    changes.failed = true;
                }
                return;
            }
            Change::Next => {
                let Some(next) = changes.page.as_ref().and_then(|p| p.next_offset) else {
                    return;
                };
                next
            }
            Change::Previous => {
                let Some(&offset) = changes.previous.last() else {
                    return;
                };
                offset
            }
            Change::Loaded(page) => {
                let Some(offset) = changes.pending.take() else {
                    return;
                };
                if self.live.watch.is_some() && (page.is_some() || changes.page.is_some()) {
                    changes.check_later(cx);
                }
                let resume = changes.resume.take();
                let Some(page) = page.filter(|p| {
                    p.offset == offset
                        && resume
                            .as_ref()
                            .is_none_or(|(_, revision)| p.revision == *revision)
                        && p.next_offset.is_none_or(|n| n > offset)
                        && changes
                            .page
                            .as_ref()
                            .is_none_or(|old| old.revision == p.revision)
                }) else {
                    changes.failed = true;
                    return;
                };
                if let Some(old) = &changes.page {
                    if old.offset < offset {
                        changes.previous.push(old.offset);
                    } else {
                        changes.previous.pop();
                    }
                }
                changes.copied = false;
                changes.page = Some(page);
                return;
            }
            Change::Copy => {
                #[cfg(target_os = "ios")]
                if let Some(page) = &changes.page {
                    peel::copy_text(&page.text);
                    changes.copied = true;
                }
                return;
            }
            Change::Close => return,
        };
        let revision = changes
            .page
            .as_ref()
            .map(|p| p.revision.clone())
            .or_else(|| {
                changes
                    .resume
                    .as_ref()
                    .map(|(_, revision)| revision.clone())
            });
        changes.pending = Some(offset);
        changes.failed = false;
        cx.latest("diff", move || {
            match read(pages::Request::Text {
                source,
                thread,
                offset,
                revision,
            }) {
                Ok(pages::Data::Text(page)) => Action::Changes(Change::Loaded(Some(page))),
                Err(paired::Failure::Access) => {
                    Action::Connection(paired::Event::Failed(paired::Failure::Access))
                }
                _ => Action::Changes(Change::Loaded(None)),
            }
        });
    }
}

impl Changes {
    fn check_later(&self, cx: &mut Context<Action>) {
        if self.source.scope() == bruhs_models::mobile::MobileScope::Diff {
            cx.after(
                "diff",
                std::time::Duration::from_secs(8),
                Action::Changes(Change::CheckAccess),
            );
        }
    }

    pub(super) fn suspend(&mut self, cx: &mut Context<Action>) {
        cx.cancel("diff");
        self.pending = None;
        if let Some(page) = self.page.take() {
            self.resume = Some((page.offset, page.revision));
        }
    }

    pub fn view(&self, mode: ThemeMode) -> View<Action> {
        let (title, error_key, error, loading) = match self.source {
            TextSource::QuestionLink { .. } => (
                "Preview",
                "preview-error",
                "Preview unavailable. Reload to try again.",
                "Loading preview…",
            ),
            TextSource::Message { .. } => (
                "Full message",
                "message-error",
                "Message unavailable. Reload to try again.",
                "Loading message…",
            ),
            TextSource::Diff => (
                "Changes",
                "diff-error",
                "Changes unavailable. Reload the current diff.",
                "Loading changes…",
            ),
        };
        let command = |id, title, event| button(id, title, Action::Changes(event)).height(44);
        let mut views = vec![row([
            command("back", "Back", Change::Close).width(80),
            heading("changes-title", title),
        ])
        .height(44)];
        if self.failed {
            views.push(label(error_key, error).height(44));
            views.push(command("reload", "Reload", Change::Reload));
        }
        if self.pending.is_some() {
            views.push(label("diff-loading", loading).height(32));
        }
        if let Some(page) = &self.page {
            if !matches!(self.source, TextSource::Diff) {
                let mut raw = TextBuffer::default();
                raw.push_styled(
                    &page.text,
                    TextStyle {
                        size: 15,
                        ..crate::appearance::theme_for(mode).body
                    },
                );
                views.push(document(
                    "page-text",
                    title,
                    raw.snapshot().start_at_top(true),
                ));
                if page.source_truncated {
                    views.push(
                        label("truncated", "Open on your computer to see the rest.").height(44),
                    );
                }
            } else if page.text.is_empty() {
                views.push(label("empty-diff", "No changes."));
            } else {
                let (patch, totals) = render(&page.text, mode);
                let mut toolbar = vec![totals];
                if cfg!(target_os = "ios") {
                    let (title, icon) = if self.copied {
                        ("Copied diff page", asset!("check"))
                    } else {
                        ("Copy diff page", asset!("copy"))
                    };
                    toolbar.push(
                        command("copy-diff", title, Change::Copy)
                            .width(44)
                            .control_style(ControlStyle {
                                image: Some(icon),
                                icon_only: true,
                                text: crate::appearance::theme_for(mode).secondary,
                                ..Default::default()
                            }),
                    );
                }
                views.push(row(toolbar).height(44).center_items());
                views.push(document("diff", "Changes", patch));
                if page.source_truncated {
                    views.push(label("truncated", "Diff truncated by the computer.").height(36));
                }
            }
            let idle = self.pending.is_none();
            if page.next_offset.is_some() || !self.previous.is_empty() {
                views.push(
                    row([
                        command("previous", "Previous page", Change::Previous)
                            .enabled(idle && !self.previous.is_empty()),
                        command("next", "Next page", Change::Next)
                            .enabled(idle && page.next_offset.is_some()),
                    ])
                    .height(44),
                );
            }
        }
        column(views).padding(16)
    }
}

fn render(text: &str, mode: ThemeMode) -> (TextSnapshot, View<Action>) {
    let mut out = TextBuffer::default();
    let p = crate::appearance::prose_for(mode);
    let body = TextStyle {
        font: p.code,
        ..p.body
    };
    let mut hunk = Hunk::default();
    let mut lines = text.lines();
    let dark = mode == ThemeMode::Dark;
    let green = if dark { 0x7fcc6e } else { 0x245521 };
    let red = if dark { 0xf8a09c } else { 0x8f2930 };
    let (mut added, mut removed) = (0usize, 0usize);
    while let Some(line) = lines.next() {
        let number = hunk.advance(line);
        if let Some(path) = file_header(line, &mut lines) {
            out.push_styled(
                &format!("{path}\n"),
                TextStyle {
                    font: p.strong,
                    ..body
                },
            );
            continue;
        }
        if let Some(n) = number {
            out.push_styled(&format!("{n:>4}  "), body);
        }
        let ink = if number.is_none() && (line.starts_with("+++ ") || line.starts_with("--- ")) {
            p.palette.text[2]
        } else if line.starts_with('+') {
            added += usize::from(!line.starts_with("+++ "));
            green
        } else if line.starts_with('-') {
            removed += usize::from(!line.starts_with("--- "));
            red
        } else if line.starts_with("@@") {
            if dark {
                0xa1cbff
            } else {
                0x214d7c
            }
        } else {
            p.palette.text[1]
        };
        out.push_styled(
            &format!("{line}\n"),
            TextStyle {
                foreground: Some(Rgb::from_hex(ink)),
                ..body
            },
        );
    }
    let mut summary = TextBuffer::default();
    let style = crate::appearance::theme_for(mode).secondary;
    summary.push_styled("On this page", style);
    for (value, color) in [
        (format!("  +{added}"), green),
        (format!("  −{removed}"), red),
    ] {
        summary.push_styled(
            &value,
            TextStyle {
                foreground: Some(Rgb::from_hex(color)),
                ..style
            },
        );
    }
    let totals = rich_label("diff-totals", summary.snapshot()).control_style(ControlStyle {
        accessibility_label: Some(format!("On this page, {added} added, {removed} removed")),
        ..Default::default()
    });
    (out.snapshot().start_at_top(true), totals)
}
