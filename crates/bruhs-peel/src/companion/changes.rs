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
    ExpireCopy,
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
            cx.cancel("diff-copy");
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
            cx.cancel("diff-copy");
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
                cx.cancel("diff-copy");
                changes.copied = false;
                changes.page = Some(page);
                return;
            }
            Change::Copy => {
                if matches!(changes.source, TextSource::Diff)
                    && changes
                        .page
                        .as_ref()
                        .is_some_and(|page| !page.text.is_empty() && cx.copy_text(&page.text))
                {
                    changes.copied = true;
                    cx.after(
                        "diff-copy",
                        std::time::Duration::from_millis(1500),
                        Action::Changes(Change::ExpireCopy),
                    );
                }
                return;
            }
            Change::ExpireCopy => {
                changes.copied = false;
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
        cx.cancel("diff-copy");
        self.copied = false;
        self.pending = None;
        if let Some(page) = self.page.take() {
            self.resume = Some((page.offset, page.revision));
        }
    }

    pub fn view(&self, mode: ThemeMode, bounds: Rect) -> View<Action> {
        self.view_for(
            mode,
            bounds,
            cfg!(target_os = "ios") && matches!(self.source, TextSource::Diff),
        )
    }

    fn view_for(&self, mode: ThemeMode, bounds: Rect, phone: bool) -> View<Action> {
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
        let theme = crate::appearance::theme_for(mode);
        let available = (bounds.width.min(760.) - 32.).max(1.);
        let action = |key, title: &'static str, event| {
            let control = command(key, title, event);
            if !phone {
                return control;
            }
            let mut style = crate::appearance::outline(&theme, theme.window);
            let size = phone::display(14);
            style.text.size = size;
            style.wrap_label = true;
            let lines = conversation::review_lines(title, available - 24., size, 4);
            control
                .height((phone::display(20) * lines + 16).max(44))
                .control_style(style)
        };
        let notice = |keys, message: &'static str, failed| {
            let size = phone::display(13);
            let lines = conversation::review_lines(message, available - 50., size, 12);
            conversation::notice(
                theme,
                message,
                failed,
                keys,
                size,
                (lines * phone::display(20) + 18).max(40),
            )
        };
        let mut views = if phone {
            Vec::new()
        } else {
            vec![row([
                command("back", "Back", Change::Close).width(80),
                heading("changes-title", title),
            ])
            .height(44)]
        };
        if self.failed {
            views.push(if phone {
                notice(("diff-error-icon", error_key), error, true)
            } else {
                label(error_key, error).height(44)
            });
            views.push(action("reload", "Reload", Change::Reload));
        }
        if self.pending.is_some() {
            let indicator = label("diff-loading", loading);
            views.push(if phone {
                indicator
                    .height(phone::display(24))
                    .control_style(ControlStyle {
                        text: TextStyle {
                            size: phone::display(13),
                            ..theme.secondary
                        },
                        ..Default::default()
                    })
            } else {
                indicator.height(32)
            });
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
                let (patch, totals, height) = render(&page.text, mode, bounds.width, phone);
                let mut toolbar = vec![totals];
                if phone {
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
                                svg_size: Some(phone::display(16)),
                                icon_only: true,
                                text: crate::appearance::theme_for(mode).secondary,
                                ..Default::default()
                            }),
                    );
                }
                views.push(row(toolbar).height(height).center_items());
                let packed = if phone
                    && (page.next_offset.is_some()
                        || !self.previous.is_empty()
                        || page.source_truncated)
                {
                    short_patch_height(&patch, available)
                } else {
                    None
                };
                let mut body = document("diff", "Changes", patch);
                if let Some(h) = packed {
                    body = body.height(h);
                }
                views.push(if phone {
                    body.flex_basis(phone::display(96))
                        .control_style(ControlStyle {
                            text_padding: Some(if dense(&page.text) {
                                let padding = phone::display(12);
                                (padding, padding)
                            } else {
                                (5, 4)
                            }),
                            fit_document: true,
                            radius: 12,
                            fill: Some(crate::appearance::theme_for(mode).surface),
                            ..Default::default()
                        })
                } else {
                    body
                });
                if page.source_truncated {
                    views.push(if phone {
                        notice(
                            ("truncated-icon", "truncated"),
                            "Open on your computer to see the rest.",
                            false,
                        )
                    } else {
                        label("truncated", "Diff truncated by the computer.").height(36)
                    });
                }
            }
            let idle = self.pending.is_none();
            if phone {
                if page.next_offset.is_some() {
                    views.push(action("next", "Next page", Change::Next).enabled(idle));
                }
                if !self.previous.is_empty() {
                    views.push(action("previous", "Previous page", Change::Previous).enabled(idle));
                }
            } else if page.next_offset.is_some() || !self.previous.is_empty() {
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
        let content = column(views);
        if !phone {
            return content.padding(16);
        }
        let p = crate::appearance::prose_for(mode);
        let size = phone::display(17);
        let height = (size * 19 / 10).max(44);
        let header = row([
            command("back", "Back", Change::Close)
                .width(44)
                .control_style(ControlStyle {
                    image: Some(asset!("chevron-left")),
                    svg_size: Some(phone::display(16)),
                    icon_only: true,
                    text: p.body,
                    ..Default::default()
                }),
            heading("changes-title", title)
                .height(height)
                .control_style(ControlStyle {
                    text: TextStyle {
                        size,
                        font: p.heading,
                        ..p.body
                    },
                    ..Default::default()
                }),
        ])
        .gap(phone::display(8))
        .center_items()
        .padding_xy(14, 4)
        .height(height + 8);
        let center = |pane: View<Action>| row([spacer(), pane.width(760), spacer()]).gap(0);
        let content = content.gap(12).padding(16);
        let content = if content.natural_height() + f64::from(height + 9) > bounds.height {
            content.scroll_y_fit("changes-scroll").scroll_label(title)
        } else {
            content
        };
        column([
            center(header).height(height + 8),
            spacer()
                .height(1)
                .background(Rgb::from_hex(p.palette.surface[2])),
            center(content),
        ])
        .gap(0)
    }
}

fn short_patch_height(patch: &TextSnapshot, width: f64) -> Option<u16> {
    use bruhs_models::num::ToIntSaturating;
    let scale = phone::text_scale().max(1.);
    let scaled = |n: u16| (f64::from(n) * scale).ceil().to_u16_saturating();
    if patch.byte_len() > 1024 {
        return None;
    }
    let source = patch.text();
    let runs = patch.runs();
    let mut height = 8u16;
    let mut offset = 0;
    for (i, line) in source.split_inclusive('\n').enumerate() {
        if i >= 8 {
            return None;
        }
        let run = runs.get(runs.partition_point(|r| r.bytes.end <= offset))?;
        let paragraph = run.paragraph?;
        offset += line.len();
        let content = if paragraph.marker_gap.is_some() {
            line.split_once('\t')?.1
        } else {
            line
        };
        if !content.is_ascii() || content.contains('\t') {
            return None;
        }
        let advance =
            crate::appearance::small_action_width(content.trim_end(), scaled(run.style.size));
        let insets = paragraph.inset + paragraph.end_inset + 10;
        if f64::from(advance.saturating_add(insets)) > width {
            return None;
        }
        height = height
            .checked_add(scaled(paragraph.line_height))?
            .checked_add(paragraph.before + paragraph.after)?;
    }
    Some(height.max(88))
}

fn dense(text: &str) -> bool {
    text.lines().nth(400).is_some()
}

fn render(
    text: &str,
    mode: ThemeMode,
    width: f64,
    phone: bool,
) -> (TextSnapshot, View<Action>, u16) {
    let mut out = TextBuffer::default();
    let p = crate::appearance::prose_for(mode);
    let raw = phone && dense(text);
    let decorated = phone && !raw;
    if raw {
        out.set_paragraph(Some(Paragraph {
            line_height: 20,
            ..Default::default()
        }));
    }
    let theme = crate::appearance::theme_for(mode);
    let body = TextStyle {
        size: if phone { 13 } else { p.body.size },
        font: p.code,
        ..p.body
    };
    let gutter = phone::display(8);
    let edge = gutter - 5;
    let mut hunk = Hunk::default();
    let mut lines = text.lines();
    let dark = mode == ThemeMode::Dark;
    let green = if dark { 0x7fcc6e } else { 0x245521 };
    let red = if dark { 0xf8a09c } else { 0x8f2930 };
    let (mut added, mut removed) = (0usize, 0usize);
    let mut original = text.split_inclusive('\n');
    while let Some(line) = if raw { original.next() } else { lines.next() } {
        let (number, header) = if raw {
            (None, None)
        } else {
            (hunk.advance(line), file_header(line, &mut lines))
        };
        if let Some(path) = header {
            #[cfg(target_os = "ios")]
            if decorated {
                out.set_paragraph(Some(Paragraph {
                    inset: edge + 16 + gutter,
                    end_inset: edge,
                    line_height: 20,
                    before: gutter,
                    after: gutter + (gutter - 8) / 2,
                    decoration: Some(TextDecoration::RasterIcon(
                        asset!("file-diff").png,
                        16,
                        gutter,
                        Rgb::from_hex(p.palette.text[3]),
                    )),
                    ..Default::default()
                }));
            }
            out.push_styled(
                &format!("{path}\n"),
                TextStyle {
                    font: if phone { p.code } else { p.strong },
                    ..body
                },
            );
            continue;
        }
        let file = (raw && line.starts_with("diff --git "))
            || (number.is_none() && (line.starts_with("+++ ") || line.starts_with("--- ")));
        let ink = if file {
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
        let style = TextStyle {
            foreground: Some(Rgb::from_hex(ink)),
            ..body
        };
        if raw {
            out.push_styled(line, style);
            continue;
        }
        if decorated {
            let indent = number.map_or(edge, |n| {
                edge + gutter
                    + crate::appearance::small_action_width(&n.to_string(), phone::display(13))
                        .max(28)
            });
            let backdrop =
                (!file && line.starts_with(['+', '-', '@'])).then(|| TextDecoration::Background {
                    color: crate::appearance::overlay(theme.surface, Rgb::from_hex(ink), 10),
                    radius: 0,
                    padding_x: indent + 5,
                    padding_y: phone::display(4).max(5),
                    border: None,
                });
            out.set_paragraph(Some(Paragraph {
                inset: indent,
                first_line_inset: number.map(|_| edge),
                marker_gap: number.map(|_| gutter),
                end_inset: edge,
                line_height: 20,
                before: 2,
                after: 2,
                decoration: backdrop,
                ..Default::default()
            }));
        }
        if let Some(n) = number {
            if decorated {
                out.push_styled(
                    &format!("{n}\t"),
                    TextStyle {
                        foreground: theme.secondary.foreground,
                        ..body
                    },
                );
            } else {
                out.push_styled(&format!("{n:>4}  "), body);
            }
        }
        out.push_styled(
            &format!(
                "{line}{}",
                if phone && lines.clone().next().is_none() {
                    ""
                } else {
                    "\n"
                }
            ),
            style,
        );
    }
    if phone {
        let size = phone::display(13);
        let plus = format!("+{added}");
        let minus = format!("−{removed}");
        let caption = "On this page";
        let measure = |value: &str| crate::appearance::small_action_width(value, size);
        let available =
            (width.min(760.) - 84. - f64::from(2 * gutter + measure(&plus) + measure(&minus)))
                .max(0.);
        let stacked = available < f64::from(measure("On this"));
        let wrapped = !stacked && available < f64::from(measure(caption) + size);
        let line = size * 15 / 8;
        let height = if stacked {
            line
        } else if wrapped {
            line * 2
        } else {
            line.max(44)
        };
        let count = |key, value: &str, color, spoken| {
            label(key, value.to_owned())
                .width(measure(value))
                .height(height)
                .control_style(ControlStyle {
                    text: TextStyle {
                        size,
                        foreground: Some(Rgb::from_hex(color)),
                        ..theme.secondary
                    },
                    accessibility_label: Some(spoken),
                    ..Default::default()
                })
        };
        let heading = label(
            "diff-totals",
            if wrapped { "On this\npage" } else { caption },
        )
        .height(height)
        .control_style(ControlStyle {
            accessibility_label: Some(caption.to_owned()),
            text: TextStyle {
                size,
                ..theme.secondary
            },
            ..Default::default()
        });
        let plus = count("diff-added", &plus, green, format!("{added} added"));
        let minus = count("diff-removed", &minus, red, format!("{removed} removed"));
        let totals = if stacked {
            column([heading, row([plus, minus, spacer()]).height(height).gap(8)])
                .height(height * 2)
                .gap(0)
        } else {
            row([heading, plus, minus]).height(height).gap(gutter)
        };
        return (
            out.snapshot().start_at_top(true),
            totals,
            if stacked { height * 2 } else { height },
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
    (out.snapshot().start_at_top(true), totals, 44)
}

#[cfg(test)]
mod tests;
