use super::{shown_error, Card, Choice, Command, Slot};
use crate::{appearance, Action, Sidebar};
use bruhs_models::{
    connections::{ConnectionState, ServiceConnection},
    num::ToIntSaturating,
    secrets::{forget_offered, review_text, saved_source_label, SECRET_FORM_FOOTER},
};
use bruhs_ui::{
    controls::{ButtonStyle, Controls},
    icons, tokens,
};
use peel::{
    button, column, document, label, row, secure_input, spacer, ControlStyle, Font, Rgb,
    TextBuffer, TextStyle, View,
};

const LINE: u16 = 19;
const ADVANCE: f64 = 7.75;
const GAP: u16 = 8;
const PADDING: u16 = 12;
const CONTROL: u16 = 32;
const REVEAL: u16 = 24;
const REVEAL_ICON: u16 = 14;
const REVIEW_HEIGHT: u16 = 160;
const SUBMITTING: &str = "Submitting privately…";
const CREDENTIAL_NOTE: &str =
    "This command can access the credential. Only its exit status returns to the AI.";
const STORAGE: &str =
    "Saved credentials could not be checked. Unlock your OS keychain or use a credential once.";
const ACCOUNT_NOTE: &str = "This command can access the account token. Only its exit status returns to the AI. Connecting an account does not approve this command.";

struct Paint {
    width: f64,
    fill: Rgb,
    body: Rgb,
    muted: Rgb,
    regular: TextStyle,
    medium: Font,
}

impl Paint {
    fn text(&self, key: peel::Key, text: String, ink: Rgb, font: Font) -> (View<Action>, u16) {
        self.review(key, text, ink, font, u16::MAX)
    }

    fn review(
        &self,
        key: peel::Key,
        text: String,
        ink: Rgb,
        font: Font,
        limit: u16,
    ) -> (View<Action>, u16) {
        let style = TextStyle {
            font,
            size: 12,
            foreground: Some(ink),
            ..self.regular
        };
        let count = lines(&text, self.width);
        if count > limit / LINE {
            let name = match key {
                "secret-title" => "Credential needed",
                "secret-reason" => "Reason",
                "secret-operation" if limit == REVIEW_HEIGHT => "Credential operation",
                "secret-operation" => "Account operation",
                "secret-account" => "Account",
                "secret-scopes" => "Permissions",
                "secret-error" => "Error",
                _ => "Request details",
            };
            let mut buffer = TextBuffer::default();
            buffer.push_styled(&text, style);
            let view = document(key, name, buffer.snapshot().start_at_top(true))
                .control_style(ControlStyle {
                    fill: Some(self.fill),
                    text_padding: Some((0, 0)),
                    ..Default::default()
                })
                .height(REVIEW_HEIGHT);
            return (view, REVIEW_HEIGHT);
        }
        let height = LINE * count;
        let view = label(key, text)
            .control_style(ControlStyle {
                wrap_label: true,
                line_height: Some(f64::from(LINE)),
                text: style,
                ..Default::default()
            })
            .height(height);
        (view, height)
    }

    fn plain(&self, key: peel::Key, text: impl Into<String>, ink: Rgb) -> (View<Action>, u16) {
        self.text(key, text.into(), ink, self.regular.font)
    }

    fn alert(&self, text: String, ink: Rgb) -> (View<Action>, u16) {
        let (view, height) = self.plain("secret-error", text.clone(), ink);
        (
            column([view]).alert("secret-alert", text).height(height),
            height,
        )
    }

    fn field(&self, slot: &Slot, card: &Card) -> (View<Action>, u16) {
        let style = appearance::field_style(false, Some(self.fill));
        let fill = style.fill.unwrap_or(self.fill);
        let border = style.border.unwrap_or(fill);
        let radius = style.radius;
        let field = secure_input("secret-value", "Enter privately", slot.clear, |value| {
            Action::Secret(Command::Value(value))
        })
        .show_secret(card.shown)
        .enabled(!card.busy)
        .on_submit(Action::Secret(Command::Choose(Choice::Once)))
        .control_style(ControlStyle {
            accessibility_label: Some("Credential".into()),
            text_padding: Some((appearance::FIELD_TEXT_INSET, CONTROL / 2 - 1)),
            border: None,
            radius: 0,
            ..style
        })
        .height(CONTROL - 2);
        let (title, icon) = if card.shown {
            ("Hide", icons::IconName::EyeOff.path())
        } else {
            ("Show", icons::EYE)
        };
        let reveal = button("secret-reveal", title, Action::Secret(Command::Reveal))
            .enabled(!card.busy)
            .control_style(ControlStyle {
                svg: Some(appearance::tinted_icon(icon, self.muted)),
                preserve_svg_color: true,
                svg_size: Some(REVEAL_ICON),
                icon_only: true,
                radius: 4,
                accessibility_label: Some(title.into()),
                ..Default::default()
            })
            .width(REVEAL)
            .height(REVEAL);
        let view = column([row([field, reveal, column([]).width(4)])
            .gap(4)
            .center_items()
            .background(fill)
            .corner_radius(radius.saturating_sub(1))
            .height(CONTROL - 2)])
        .padding(1)
        .background(border)
        .corner_radius(radius)
        .height(CONTROL);
        (view, CONTROL)
    }

    fn operation(&self, card: &Card) -> (View<Action>, u16) {
        let request = &card.request;
        let command = serde_json::to_string(&request.operation.command).unwrap_or_default();
        let text = format!(
            "Command: {command}\nFolder: {}\nVariable: {}",
            review_text(&request.cwd),
            request.operation.env_var
        );
        if request.connection.is_some() {
            self.plain("secret-operation", text, self.body)
        } else {
            self.review(
                "secret-operation",
                text,
                self.body,
                self.regular.font,
                REVIEW_HEIGHT,
            )
        }
    }

    fn buttons(&self, items: Vec<(View<Action>, u16)>) -> (View<Action>, u16) {
        let mut rows: Vec<Vec<View<Action>>> = Vec::new();
        let mut used = 0.;
        for (view, width) in items {
            let width = f64::from(width);
            match rows.last_mut() {
                Some(current) if used + f64::from(GAP) + width <= self.width => {
                    used += f64::from(GAP) + width;
                    current.push(view);
                }
                _ => {
                    used = width;
                    rows.push(vec![view]);
                }
            }
        }
        let count = u16::try_from(rows.len()).unwrap_or(u16::MAX);
        let height = count * CONTROL + count.saturating_sub(1) * GAP;
        let rows = rows.into_iter().map(|items| {
            row(items.into_iter().chain([spacer()]))
                .gap(GAP)
                .center_items()
                .height(CONTROL)
        });
        (column(rows).gap(GAP).height(height), height)
    }
}

fn most_height(window: f64) -> u16 {
    (window * 0.6).floor().to_u16_saturating()
}

fn lines(text: &str, width: f64) -> u16 {
    text.split(['\n', '\u{2028}', '\u{2029}'])
        .map(|line| appearance::wrapped_lines(line, width, ADVANCE))
        .fold(0u16, u16::saturating_add)
}

fn choice(paint: &Paint, busy: bool, choice: Choice, title: &str) -> (View<Action>, u16) {
    let controls = appearance::controls();
    let action = Action::Secret(Command::Choose(choice));
    let key = match choice {
        Choice::Once => "secret-once",
        Choice::Save => "secret-save",
        Choice::Saved => "secret-saved",
        Choice::Forget => "secret-forget",
        Choice::Connection => "secret-connection",
        Choice::Decline => "secret-decline",
    };
    let view = if busy {
        controls.small_button_disabled(key, title, action, ButtonStyle::Outline, paint.fill)
    } else {
        controls.small_button(key, title, None, action, ButtonStyle::Outline, paint.fill)
    };
    (
        view.height(CONTROL).accessibility(title),
        Controls::small_width(title, false),
    )
}

fn connection_status(connection: &ServiceConnection) -> &'static str {
    if !connection.configured {
        return "This service is not set up on this device.";
    }
    match connection.state {
        ConnectionState::Connected => "Connected",
        ConnectionState::Disconnected => "Not connected",
        ConnectionState::NeedsSignIn => "Needs login",
        ConnectionState::Unavailable => "Keychain needs attention",
    }
}

fn credential(paint: &Paint, slot: &Slot, card: &Card) -> Vec<(View<Action>, u16)> {
    let request = &card.request;
    let danger = appearance::danger_text();
    let mut items = vec![
        paint.text(
            "secret-title",
            format!("Credential needed: {}", request.operation.name),
            paint.body,
            paint.medium,
        ),
        paint.plain(
            "secret-reason",
            request.operation.reason.clone(),
            paint.body,
        ),
    ];
    if request.storage_unavailable {
        items.push(paint.plain(
            "secret-storage",
            STORAGE,
            appearance::fruit(tokens::DURIAN_300_DARK, 0x705009),
        ));
    }
    items.push(paint.operation(card));
    items.push(paint.plain("secret-note", CREDENTIAL_NOTE, paint.muted));
    items.push(paint.field(slot, card));
    if let Some(error) = &card.error {
        items.push(paint.alert(shown_error(request, error), danger));
    }
    let mut buttons = vec![
        choice(paint, card.busy, Choice::Once, "Use once"),
        choice(paint, card.busy, Choice::Save, "Save securely and use"),
    ];
    if request.saved_available {
        buttons.push(choice(paint, card.busy, Choice::Saved, "Use saved"));
        if let Some(source) = request.saved_source {
            let text = saved_source_label(source);
            let width = Controls::small_width(text, false).saturating_sub(16);
            let view = label("secret-source", text)
                .control_style(ControlStyle {
                    line_height: Some(f64::from(CONTROL)),
                    text: TextStyle {
                        size: 12,
                        foreground: Some(paint.muted),
                        ..paint.regular
                    },
                    ..Default::default()
                })
                .width(width)
                .height(CONTROL);
            buttons.push((view, width));
        }
    }
    if forget_offered(request) {
        buttons.push(choice(paint, card.busy, Choice::Forget, "Forget saved"));
    }
    buttons.push(choice(paint, card.busy, Choice::Decline, "Decline"));
    items.push(paint.buttons(buttons));
    items.push(paint.plain(
        "secret-footer",
        if card.busy {
            SUBMITTING
        } else {
            SECRET_FORM_FOOTER
        },
        paint.muted,
    ));
    items
}

fn account(paint: &Paint, card: &Card, connection: &ServiceConnection) -> Vec<(View<Action>, u16)> {
    let request = &card.request;
    let provider = connection.provider;
    let mut items = vec![
        paint.text(
            "secret-title",
            "Account access needed".into(),
            paint.body,
            paint.medium,
        ),
        paint.plain(
            "secret-reason",
            request.operation.reason.clone(),
            paint.body,
        ),
        paint.operation(card),
        paint.text(
            "secret-provider",
            provider.name().into(),
            paint.body,
            paint.medium,
        ),
        paint.plain(
            "secret-access",
            format!("Requested access: {}", provider.access_summary()),
            paint.muted,
        ),
        paint.plain(
            "secret-account",
            connection
                .account
                .clone()
                .unwrap_or_else(|| "No account connected".into()),
            paint.muted,
        ),
        paint.plain(
            "secret-account-status",
            connection_status(connection),
            paint.muted,
        ),
    ];
    if !connection.scopes.is_empty() {
        items.push(paint.plain(
            "secret-scopes",
            format!("Permissions: {}", connection.scopes.join(", ")),
            paint.muted,
        ));
    }
    items.push(paint.plain("secret-note", ACCOUNT_NOTE, paint.muted));
    if let Some(error) = &card.error {
        items.push(paint.alert(shown_error(request, error), appearance::danger_text()));
    }
    let mut buttons = Vec::new();
    if connection.state == ConnectionState::Connected && connection.configured {
        buttons.push(choice(
            paint,
            card.busy,
            Choice::Connection,
            "Approve operation",
        ));
    }
    buttons.push(choice(paint, card.busy, Choice::Decline, "Decline"));
    items.push(paint.buttons(buttons));
    items
}

impl super::Live {
    fn secret_card(&self, key: u64, width: f64, window: f64) -> Option<View<Action>> {
        let slot = &self.conversations.get(&key)?.secret;
        let card = slot.card.as_ref()?;
        let prose = appearance::prose();
        let fill = Rgb::from_hex(prose.palette.surface[1]);
        let regular = appearance::small_label();
        let paint = Paint {
            width: width - f64::from(2 + 2 * PADDING),
            fill,
            body: Rgb::from_hex(prose.palette.text[1]),
            muted: Rgb::from_hex(prose.palette.text[3]),
            regular,
            medium: appearance::small_action().font,
        };
        let name = if card.request.connection.is_some() {
            "Service connection request"
        } else {
            "Private credential request"
        };
        let items = match card.request.connection.as_deref() {
            Some(connection) => account(&paint, card, connection),
            None => credential(&paint, slot, card),
        };
        let count = u16::try_from(items.len()).unwrap_or(u16::MAX);
        let height = items
            .iter()
            .fold(0u16, |sum, (_, height)| sum.saturating_add(*height))
            .saturating_add(count.saturating_sub(1) * GAP)
            .saturating_add(2 * PADDING + 2);
        let border = appearance::overlay(fill, appearance::fruit(0x5b9adf, 0x225b96), 30);
        let card = column([column(items.into_iter().map(|(view, _)| view))
            .gap(GAP)
            .padding(PADDING)
            .background(fill)
            .corner_radius(7)])
        .padding(1)
        .background(border)
        .corner_radius(8)
        .accessibility_group("secret-card", name);
        let most = most_height(window);
        if height <= most {
            return Some(card.height(height));
        }
        Some(column([card.scroll_y_fit("secret-scroll")]).height(most))
    }
}

impl Sidebar {
    pub(crate) fn secret_card(
        &self,
        content_width: f64,
        window_height: f64,
    ) -> Option<View<Action>> {
        let current = &self.threads[&self.current];
        let width = self
            .layout
            .width
            .limit()
            .map_or(content_width - 24., |limit| {
                (content_width - 24.).min(f64::from(limit))
            });
        self.live
            .as_ref()?
            .secret_card(current.key, width, window_height)
    }
}
