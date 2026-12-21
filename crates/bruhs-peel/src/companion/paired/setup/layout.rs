use super::super::linked::Review;
use super::{Action, Event, Page, Route, Setup, Source};
use crate::appearance;
use bruhs_models::num::ToIntSaturating;
use bruhs_ui::{text::Prose, tokens::ThemeMode};
use peel::*;

const WIFI: &str = "Use the same Wi-Fi network.";
const SHARING: &str = "In Bruhs on your computer, open Settings → Sharing & access.";
const ACCESS: &str = "Click Start phone access, then Show pairing QR.";

fn action(event: Setup) -> Action {
    Action::Connection(Event::Setup(event))
}

fn centered(view: View<Action>) -> View<Action> {
    row([spacer(), view, spacer()]).gap(0)
}

struct Style(Prose);

impl Style {
    fn text(&self, index: usize, size: u16) -> TextStyle {
        TextStyle {
            size,
            foreground: Some(Rgb::from_hex(self.0.palette.text[index])),
            ..self.0.body
        }
    }

    fn title(&self, title: &'static str) -> View<Action> {
        heading("setup-title", title)
            .height(30)
            .control_style(ControlStyle {
                text: TextStyle {
                    font: self.0.heading,
                    ..self.text(0, 24)
                },
                centered: true,
                ..Default::default()
            })
    }

    fn step(&self, number: Key, id: Key, text: &str, strong: &[&str], height: u16) -> View<Action> {
        let marker = label(number, number)
            .width(24)
            .height(24)
            .control_style(ControlStyle {
                text: self.text(0, 13),
                centered: true,
                radius: 12,
                fill: Some(Rgb::from_hex(self.0.palette.surface[2])),
                ..Default::default()
            });
        let mut content = TextBuffer::default();
        let mut rest = text;
        for phrase in strong {
            let (before, after) = rest.split_once(phrase).expect("step contains phrase");
            content.push_styled(before, self.text(3, 15));
            content.push_styled(
                phrase,
                TextStyle {
                    font: self.0.strong,
                    ..self.text(0, 15)
                },
            );
            rest = after;
        }
        content.push_styled(rest, self.text(3, 15));
        let message = rich_label(id, content.snapshot())
            .height(height)
            .control_style(ControlStyle {
                text: self.text(3, 15),
                line_height: Some(22.5),
                ..Default::default()
            });
        row([
            spacer().width(4),
            marker,
            spacer().width(12),
            message,
            spacer().width(5),
        ])
        .gap(0)
        .height(height)
    }

    fn control(
        &self,
        key: Key,
        title: &str,
        event: Setup,
        icon: Raster,
        primary: bool,
    ) -> View<Action> {
        let trailing = key == "advanced";
        let text = if primary {
            TextStyle {
                foreground: Some(Rgb::from_hex(self.0.palette.surface[0])),
                ..self.text(0, 13)
            }
        } else {
            self.text(if trailing { 3 } else { 2 }, 13)
        };
        button(key, title, action(event))
            .height(44)
            .control_style(ControlStyle {
                text,
                image: Some(icon),
                trailing,
                radius: 8,
                fill: primary.then(|| Rgb::from_hex(self.0.palette.accent[4])),
                ..Default::default()
            })
    }

    fn intro(&self, bounds: Rect, review: Option<&Review>) -> View<Action> {
        let caption_text = if review.is_some() {
            "Connect the computer for this linked draft."
        } else {
            "Follow threads and reply from your phone."
        };
        let read = |source| {
            review.map_or(Setup::Read(source), |review| {
                Setup::ReadLinked(review.key(), source)
            })
        };
        let narrow = bounds.width < 365.;
        let extra: f64 = if narrow { 67. } else { 0. };
        let compact = bounds.height < (651. + extra).max(692_f64);
        let gap = if compact { 20 } else { 36 };
        let step_gap = if compact { 12 } else { 18 };
        let scroll = bounds.height < 439. + extra || bounds.width < 320.;
        let mut views = Vec::new();
        if scroll {
            let mut guide = TextBuffer::default();
            guide.push_styled(
                "Connect to Bruhs\n",
                TextStyle {
                    font: self.0.heading,
                    ..self.text(0, 20)
                },
            );
            guide.push_styled(
                &format!("{caption_text}\n\n1. {WIFI}\n\n2. {SHARING}\n\n3. {ACCESS}"),
                self.text(3, 15),
            );
            views.push(document(
                "pairing-guide",
                "Setup instructions",
                guide.snapshot().start_at_top(true),
            ));
        } else {
            views.push(spacer());
            if bounds.height >= 547. + extra {
                let (width, height) = if compact { (168, 96) } else { (252, 144) };
                let art = label("pairing-art", "Computer showing a QR code beside a phone")
                    .width(width)
                    .height(height)
                    .control_style(ControlStyle {
                        image: Some(asset!("pairing")),
                        ..Default::default()
                    });
                views.push(centered(art).height(height));
                views.push(spacer().height(if compact { 12 } else { 24 }));
            }
            views.push(self.title("Connect to Bruhs"));
            {
                let mut caption = TextBuffer::default();
                caption.push_styled(
                    if review.is_some() {
                        caption_text
                    } else {
                        "Follow threads and reply\nfrom your phone."
                    },
                    self.text(3, 15),
                );
                let caption = rich_label("setup-caption", caption.snapshot())
                    .width(276)
                    .height(45)
                    .control_style(ControlStyle {
                        text: self.text(3, 15),
                        centered: true,
                        line_height: Some(22.5),
                        ..Default::default()
                    });
                views.extend([spacer().height(10), centered(caption).height(45)]);
            }
            {
                views.extend([
                    spacer().height(gap),
                    self.step(
                        "1",
                        "wifi",
                        WIFI,
                        &["same Wi-Fi"],
                        if narrow { 45 } else { 24 },
                    ),
                    spacer().height(step_gap),
                    self.step(
                        "2",
                        "sharing",
                        SHARING,
                        &["Settings", "Sharing & access"],
                        if narrow { 68 } else { 45 },
                    ),
                    spacer().height(step_gap),
                    self.step(
                        "3",
                        "access",
                        ACCESS,
                        &["Start phone access", "Show pairing QR"],
                        if narrow { 68 } else { 45 },
                    ),
                ]);
            }
        }
        views.extend([
            spacer().height(if scroll { 8 } else { gap }),
            self.control(
                "scan",
                "Scan QR code",
                read(Source::Scan),
                asset!("camera"),
                true,
            ),
            spacer().height(6),
            self.control(
                "paste",
                "Paste pairing link",
                read(Source::Paste),
                asset!("copy"),
                false,
            ),
            spacer().height(6),
            if let Some(review) = review {
                button(
                    "dismiss-link",
                    "Cancel",
                    Action::Connection(review.dismiss()),
                )
                .height(44)
            } else {
                self.control(
                    "advanced",
                    "Advanced",
                    Setup::Advanced,
                    asset!("chevron-right"),
                    false,
                )
            },
        ]);
        if !scroll {
            views.push(spacer());
        }
        column(views).gap(0)
    }
}

pub(super) fn screen(
    page: &Page,
    mode: ThemeMode,
    bounds: Rect,
    tasks: bool,
    relay: bool,
    review: Option<&Review>,
    scale: f64,
) -> View<Action> {
    let style = Style(appearance::prose_for(mode));
    let back = || button("back", "Back", action(Setup::Back)).height(44);
    let pane = match page {
        Page::Intro => {
            if let Some(back) = review.and_then(Review::back) {
                let size = (14. * scale.clamp(1., 2.2)).round().to_u16_saturating();
                let height = (size * 2).max(44);
                let area = Rect {
                    height: (bounds.height - f64::from(height)).max(0.),
                    ..bounds
                };
                column([
                    button("choose-another", "Back", back)
                        .height(height)
                        .control_style(ControlStyle {
                            text: style.text(2, size),
                            image: Some(asset!("chevron-left")),
                            svg_size: Some(size),
                            ..Default::default()
                        }),
                    style.intro(area, review),
                ])
                .gap(0)
            } else {
                style.intro(bounds, review)
            }
        }
        Page::Reading => column([back(), heading("reading", "Reading pairing link…")]),
        Page::TaskAddress(address) => column([
            back(),
            style.title("Connect to tasks"),
            label("task-address-label", "Host address"),
            input("task-address", "https://", address, |s| {
                action(Setup::Address(s))
            })
            .height(44),
            button(
                "task-enter-token",
                "Enter access token",
                action(Setup::EnterToken),
            )
            .height(44)
            .enabled(!address.trim().is_empty()),
        ]),
        Page::Advanced => {
            let mut options = vec![
                back(),
                style.title("Advanced"),
                style.control(
                    "manual",
                    "Enter pairing link",
                    Setup::Read(Source::Paste),
                    asset!("copy"),
                    false,
                ),
                button(
                    "computers",
                    "Show saved computers",
                    Action::Connection(Event::List),
                )
                .height(44),
            ];
            if tasks {
                options
                    .push(button("task-host", "Add task host", action(Setup::TaskHost)).height(44));
            }
            if relay {
                options.push(
                    button(
                        "private-relay",
                        "Private relay",
                        Action::Connection(Event::OpenRelay),
                    )
                    .height(44),
                );
            }
            column(options)
        }
        Page::Review(offer) | Page::Incoming(offer) => {
            let mut content = TextBuffer::default();
            let note = style.text(3, 15);
            let task_host = matches!(offer.route, Route::Tasks);
            content.push_styled(
                "Check that this address matches the one in Bruhs on your computer.\n\n",
                note,
            );
            content.push_styled(&offer.origin, style.text(0, 16));
            match offer.route {
                Route::Remote => content.push_styled(
                    "\n\nPair on the same Wi-Fi first. This saves relay access in Keychain. \
                     When you connect, relay.bruhs.ai can see network addresses and timing. \
                     Your session stays encrypted.",
                    note,
                ),
                Route::Local => content.push_styled(
                    "\n\nThis desktop offers a private QUIC route with pinned HTTPS fallback.",
                    note,
                ),
                Route::Tasks => content.push_styled(
                    "\n\nOnly continue if you trust this host. Bruhs will send your token to this address and store it in Keychain after verifying access.",
                    note,
                ),
                Route::Direct => {}
            }
            if offer.pinned {
                content.push_styled("\n\nThis phone will trust only this computer’s key.", note);
            }
            column([
                back(),
                heading(
                    "setup-title",
                    if task_host {
                        "Connect to this task host?"
                    } else {
                        "Pair with this computer?"
                    },
                ),
                document(
                    "pair-origin",
                    "Pairing details",
                    content.snapshot().start_at_top(true),
                ),
                style
                    .control(
                        "pair",
                        if task_host {
                            "Connect to tasks"
                        } else {
                            "Pair"
                        },
                        Setup::ConfirmLink(offer.key.clone()),
                        asset!("shield-check"),
                        true,
                    )
                    .button_binding(&offer.key),
            ])
        }
        Page::Pairing => column([heading("pairing", "Pairing…")]),
        Page::Saved => column([
            back(),
            heading("pair-saved", "Computer paired"),
            label(
                "pair-next",
                "Choose this computer from your saved computers when you want to connect.",
            )
            .height(76),
        ]),
        Page::Error(issue) => {
            let mut content = TextBuffer::default();
            content.push_styled(issue.message(), style.text(2, 15));
            column([
                back(),
                heading("problem", "Couldn’t pair"),
                document(
                    "reason",
                    "Pairing issue",
                    content.snapshot().start_at_top(true),
                ),
            ])
        }
    };
    centered(pane.width(488).padding(16))
}
