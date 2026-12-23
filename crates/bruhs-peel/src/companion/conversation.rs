use super::*;
use bruhs_models::mobile::MobileScope;

pub(super) fn review_lines(text: &str, width: f64, size: u16, limit: u16) -> u16 {
    if text.len() > 4_096 {
        return limit;
    }
    let mut lines = 0u16;
    for line in text.split('\n') {
        let n = crate::appearance::wrapped_lines(line, width, f64::from(size) * 0.63);
        lines = lines.saturating_add(n);
        if lines >= limit {
            return limit;
        }
    }
    lines
}

pub(super) fn review_notice(
    key: Key,
    text: &'static str,
    width: f64,
    theme: Theme,
) -> View<Action> {
    let size = phone::display(13);
    let lines = review_lines(text, width - 50., size, 12);
    let icon = match key {
        "answer-error" => "answer-error-icon",
        "answer-on-computer" => "answer-info-icon",
        _ => "approval-info-icon",
    };
    notice(
        theme,
        text,
        key == "answer-error",
        (icon, key),
        size,
        (lines * phone::display(20) + 18).max(40),
    )
}

pub(super) fn notice(
    theme: Theme,
    message: &str,
    error: bool,
    (key, title): (Key, Key),
    size: u16,
    height: u16,
) -> View<Action> {
    use crate::appearance::overlay;
    let (icon, colors) = match (error, theme.dark) {
        (true, dark) => (
            asset!("circle-alert"),
            if dark {
                [0xdf3f37, 0xf06b65, 0xfcc6c4]
            } else {
                [0xa92e37, 0xa03138, 0x742426]
            },
        ),
        (false, dark) => (
            asset!("help-circle"),
            if dark {
                [0x3a7fcb, 0x5b9adf, 0xbfddff]
            } else {
                [0x255b9d, 0x225b96, 0x20385d]
            },
        ),
    };
    let [fill, ink, text] = colors.map(Rgb::from_hex);
    let background = overlay(theme.window, fill, 16);
    let icon = label(key, "").height(16).control_style(ControlStyle {
        image: Some(icon),
        text: TextStyle {
            foreground: Some(ink),
            ..theme.body
        },
        ..Default::default()
    });
    let message = label(title, message)
        .height(height - 18)
        .control_style(ControlStyle {
            text: TextStyle {
                foreground: Some(text),
                size,
                ..theme.body
            },
            wrap_label: true,
            ..Default::default()
        });
    let body = row([
        spacer().width(4),
        column([spacer(), icon, spacer()]).gap(0).width(16),
        spacer().width(8),
        message,
        spacer().width(4),
    ])
    .padding(8)
    .gap(0)
    .background(background)
    .corner_radius(13);
    column([body])
        .padding(1)
        .background(overlay(background, ink, 20))
        .corner_radius(14)
        .height(height)
}

pub(super) const PIN_FAILURE: &str = "Couldn’t update the pin.";

pub(super) fn pin_notice(phone: bool, mode: ThemeMode, bounds: Rect) -> View<Action> {
    if !phone {
        return label("pin-error", PIN_FAILURE).height(32);
    }
    phone_notice(
        mode,
        ("pin-error-icon", "pin-error"),
        PIN_FAILURE,
        true,
        bounds,
    )
}

fn composer_notice(
    phone: bool,
    mode: ThemeMode,
    key: Key,
    message: &'static str,
    error: bool,
    bounds: Rect,
) -> View<Action> {
    if !phone {
        return label(key, message).height(48);
    }
    let icon = if error {
        "draft-error-icon"
    } else {
        "command-info-icon"
    };
    phone_notice(mode, (icon, key), message, error, bounds)
}

pub(super) fn phone_notice(
    mode: ThemeMode,
    keys: (Key, Key),
    message: &str,
    error: bool,
    bounds: Rect,
) -> View<Action> {
    let theme = crate::appearance::theme_for(mode);
    let width = (bounds.width.min(760.) - 82.).max(1.);
    let size = phone::display(13).min(if bounds.height < 380. { 18 } else { 29 });
    let style = TextStyle { size, ..theme.body };
    let lines = style
        .wrapped_lines(message, width, 8)
        .and_then(|n| u16::try_from(n).ok())
        .unwrap_or_else(|| review_lines(message, width, size, 8));
    let height = (lines * (size + 6) + 18).max(40);
    let banner = notice(theme, message, error, keys, size, height);
    row([spacer().width(16), banner, spacer().width(16)])
        .gap(0)
        .height(height)
}

impl Inbox {
    pub(super) fn review_layout(
        &self,
        page: &transcript::Transcript,
        mut detail: Vec<View<Action>>,
        review: std::ops::Range<usize>,
        bounds: Rect,
    ) -> View<Action> {
        use bruhs_models::num::ToIntSaturating;
        let phone = self.phone_layout();
        let gap = if phone { 0 } else { 8 };
        let mut tail = detail.split_off(review.end);
        if phone {
            tail.push(spacer().height(8));
        }
        let mut body = detail.split_off(review.start);
        let history = body.remove(0);
        let fixed = detail
            .iter()
            .chain(&tail)
            .map(View::natural_height)
            .sum::<f64>();
        let padding = if phone { 0. } else { 32. };
        let gaps = u16::try_from(detail.len() + tail.len()).unwrap_or(u16::MAX);
        let room = (bounds.height - fixed - padding - f64::from(gaps.saturating_mul(gap)))
            .to_u16_saturating();
        let short = match page.source().messages.as_slice() {
            [message]
                if phone
                    && message.role == "user"
                    && page.cursor().is_none()
                    && !message.streaming
                    && message.text.len() <= 256 =>
            {
                let lines = review_lines(
                    &message.text,
                    bounds.width.min(760.) - 100.,
                    phone::display(16),
                    6,
                );
                Some(8 + phone::display(40) + phone::display(24) * lines)
            }
            _ => None,
        };
        let label = if page.form.is_some() {
            "Answer question"
        } else {
            "Review request"
        };
        if room < 96 {
            detail.push(history.height(short.unwrap_or(120)));
            detail.extend(body);
        } else if let Some(height) = short {
            body.insert(0, history.height(height));
            detail.push(
                column(body)
                    .gap(gap)
                    .scroll_y_fit("thread-review")
                    .scroll_label(label),
            );
        } else {
            let controls = column(body).gap(gap);
            let reserve = (room / 3).max(44);
            let height = controls
                .natural_height()
                .to_u16_saturating()
                .min(room - reserve - gap);
            detail.push(history);
            detail.push(
                controls
                    .scroll_y_fit("thread-review")
                    .scroll_label(label)
                    .height(height),
            );
        }
        detail.extend(tail);
        let mut screen = column(detail).gap(gap);
        if !phone {
            screen = screen.padding(16);
        }
        if room < 96 {
            screen = screen.scroll_y_fit("thread-review").scroll_label(label);
        }
        if phone {
            row([spacer(), screen.width(760), spacer()]).gap(0)
        } else {
            screen
        }
    }

    pub(super) fn thread_header(&self, thread: &MobileThread, bounds: Rect) -> Vec<View<Action>> {
        if self.phone_layout() {
            return self.phone_header(thread, bounds);
        }
        let connected = self.pages.connection.is_some();
        let mut actions = vec![button(
            "back",
            if connected { "Back" } else { "Threads" },
            Action::Back,
        )
        .height(44)
        .enabled(!self.commands.busy())];
        if self.reader.is_some() {
            actions.push(
                button(
                    "refresh",
                    if self.reading {
                        "Loading…"
                    } else {
                        "Refresh"
                    },
                    Action::Refresh,
                )
                .height(44)
                .enabled(!self.reading && !self.commands.busy()),
            );
        }
        if self.pages.allowed(MobileScope::Diff) {
            actions.push(
                button(
                    "view-diff",
                    "View diff",
                    Action::Changes(changes::Change::Show),
                )
                .height(44)
                .enabled(!self.commands.busy()),
            );
        }
        let mut detail = vec![
            row(actions).height(44),
            heading("title", &thread.title).height(32),
        ];
        if self.offers_terminal() && !self.terminal_in_options() {
            detail.push(self.terminal_button());
        }
        if connected {
            let parts = [
                thread.project.as_str(),
                thread.branch.as_str(),
                thread.model.as_str(),
                Status::of(thread).label(),
            ];
            let summary = parts
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(", ");
            detail.push(label("status", summary).height(32));
        } else {
            detail.extend([
                label("status", Status::of(thread).label()),
                label("project", &thread.project),
                label("branch", &thread.branch),
                label("model", &thread.model),
            ]);
        }
        if !self.read_only
            || self
                .pages
                .connection
                .as_ref()
                .is_some_and(|c| c.save_pin.is_some())
        {
            let pinned = self.pinned.contains(&thread.id);
            detail
                .push(button("pin", if pinned { "Unpin" } else { "Pin" }, Action::Pin).height(44));
        }
        let project = button("project-only", "Project threads", Action::OnlyProject)
            .height(44)
            .enabled(!self.commands.busy());
        if self.pages.allowed(MobileScope::Prompt)
            && self
                .pages
                .connection
                .as_ref()
                .is_some_and(|c| c.saved.is_some())
            && matches!(self.history, Some(History::Ready(_)))
        {
            let options = button(
                "thread-options",
                "Thread options",
                Action::Prompts(prompts::Edit::Options),
            )
            .height(44)
            .enabled(!self.commands.busy());
            detail.push(row([project, options]).height(44));
        } else {
            detail.push(project);
        }
        detail
    }

    pub(super) fn composer(
        &self,
        thread: &MobileThread,
        detail: &mut Vec<View<Action>>,
        bounds: Rect,
    ) {
        if !self.pages.allowed(MobileScope::Prompt) {
            if let Some(notice) = self.commands.notice {
                detail.push(composer_notice(
                    self.phone_layout(),
                    self.mode,
                    "command-notice",
                    notice,
                    false,
                    bounds,
                ));
            }
            if let Some(key) = self.opened.filter(|_| self.has_read_only_footer()) {
                detail.push(self.access_footer(key, bounds));
            }
            return;
        }
        let Some(drafts) = self
            .pages
            .connection
            .as_ref()
            .and_then(|c| c.drafts.as_ref())
        else {
            return;
        };
        if !matches!(self.history, Some(History::Ready(_))) {
            return;
        }
        let value = drafts.values.get(&thread.id).map_or("", String::as_str);
        let enabled = self
            .pages
            .connection
            .as_ref()
            .is_some_and(|c| c.submit.is_some());
        let draft_failure = self.draft_errors.get(&thread.id).copied();
        let status = if enabled {
            self.commands.notice
        } else {
            Some("Draft only. Sending is unavailable in the reader.")
        };
        let notice = draft_failure.or(self.media_error).or(status);
        if let Some(notice) = notice {
            detail.push(composer_notice(
                self.phone_layout(),
                self.mode,
                "draft-mode",
                notice,
                draft_failure.is_some() || self.media_error.is_some(),
                bounds,
            ));
        }
        if self.phone_layout() {
            detail.push(self.phone_composer(thread, value, enabled, bounds));
            return;
        }
        if enabled {
            detail.push(self.command_controls(thread, value));
        }
        detail.push(
            editor(
                "message",
                "Message Bruhs",
                self.keys[&thread.id],
                value,
                Action::Draft,
            )
            .height(76),
        );
    }
}

#[cfg(test)]
mod tests;
