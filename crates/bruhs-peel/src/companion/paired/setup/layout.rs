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

pub(in crate::companion::paired) struct Style {
    prose: Prose,
    scale: f64,
    width: f64,
}

impl Style {
    pub(in crate::companion::paired) fn new(mode: ThemeMode, bounds: Rect, scale: f64) -> Self {
        Self::for_pane(mode, bounds, scale, 488)
    }

    pub(in crate::companion::paired) fn for_pane(
        mode: ThemeMode,
        bounds: Rect,
        scale: f64,
        pane_width: u16,
    ) -> Self {
        Self {
            prose: appearance::prose_for(mode),
            scale: scale.clamp(1., 3.5),
            width: (bounds.width.min(f64::from(pane_width)) - 32.).max(1.),
        }
    }

    pub(in crate::companion::paired) fn scaled(&self, size: u16) -> u16 {
        (f64::from(size) * self.scale.min(2.2))
            .round()
            .to_u16_saturating()
    }

    fn lines(&self, style: TextStyle, text: &str, width: f64) -> u16 {
        let width = (width - 3.).max(1.);
        style
            .wrapped_lines(text, width, 32)
            .and_then(|n| u16::try_from(n).ok())
            .unwrap_or_else(|| {
                crate::companion::conversation::review_lines(text, width, style.size, 32)
            })
    }

    fn body(&self) -> TextStyle {
        self.text(3, (15. * self.scale).ceil().to_u16_saturating())
    }

    fn body_height(&self, text: &str, width: f64, height: u16) -> u16 {
        if self.scale <= 1. {
            return height;
        }
        let lines = self.lines(self.body(), text, width);
        (f64::from(lines) * 22.5 * self.scale)
            .ceil()
            .to_u16_saturating()
    }

    pub(in crate::companion::paired) fn text(&self, index: usize, size: u16) -> TextStyle {
        TextStyle {
            size,
            foreground: Some(Rgb::from_hex(self.prose.palette.text[index])),
            ..self.prose.body
        }
    }

    pub(in crate::companion::paired) fn title(
        &self,
        key: Key,
        title: &'static str,
        centered: bool,
    ) -> View<Action> {
        let cap = if centered { 53 } else { 36 };
        let text = TextStyle {
            font: self.prose.heading,
            ..self.text(0, self.scaled(24).min(cap))
        };
        let height = if centered && self.scale <= 1. {
            30
        } else {
            self.lines(text, title, self.width) * (text.size * 5 / 4 + 1)
        };
        heading(key, title)
            .height(height)
            .control_style(ControlStyle {
                text,
                centered,
                wrap_label: true,
                ..Default::default()
            })
    }

    pub(in crate::companion::paired) fn note(&self, key: Key, title: &'static str) -> View<Action> {
        let text = self.text(2, self.scaled(15));
        label(key, title)
            .height(self.lines(text, title, self.width) * (text.size + 9))
            .control_style(ControlStyle {
                text,
                wrap_label: true,
                ..Default::default()
            })
    }

    pub(in crate::companion::paired) fn back(&self, key: Key, event: Action) -> View<Action> {
        let size = self.scaled(14);
        button(key, "Back", event)
            .height((size * 2).max(44))
            .control_style(ControlStyle {
                text: self.text(2, size),
                leading: true,
                image: Some(asset!("chevron-left")),
                svg_size: Some(size),
                ..Default::default()
            })
    }

    fn option(&self, key: Key, title: &'static str, event: Action) -> View<Action> {
        self.choice(key, title, event, false)
    }

    pub(in crate::companion::paired) fn choice(
        &self,
        key: Key,
        title: &'static str,
        event: Action,
        primary: bool,
    ) -> View<Action> {
        let mut text = self.text(2, self.scaled(13));
        if primary {
            text.foreground = Some(Rgb::from_hex(self.prose.palette.surface[0]));
        }
        let lines = self.lines(text, title, self.width - 26.);
        button(key, title, event)
            .height((lines * (text.size + 8) + 16).max(44))
            .control_style(ControlStyle {
                text,
                centered: true,
                wrap_label: true,
                fill: primary.then(|| Rgb::from_hex(self.prose.palette.accent[4])),
                radius: if primary { 8 } else { 0 },
                ..Default::default()
            })
    }

    fn step(&self, number: Key, id: Key, text: &str, strong: &[&str], height: u16) -> View<Action> {
        let side = self.scaled(24);
        let height = self
            .body_height(text, self.width - f64::from(side) - 21., height)
            .max(side);
        let marker = label(number, number)
            .width(side)
            .height(side)
            .control_style(ControlStyle {
                text: self.text(0, self.scaled(13)),
                centered: true,
                radius: side / 2,
                fill: Some(Rgb::from_hex(self.prose.palette.surface[2])),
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
                    font: self.prose.strong,
                    ..self.text(0, 15)
                },
            );
            rest = after;
        }
        content.push_styled(rest, self.text(3, 15));
        let message = rich_label(id, content.snapshot())
            .height(height)
            .control_style(ControlStyle {
                text: self.body(),
                line_height: Some(22.5 * self.scale),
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
        let mut size = self.scaled(13);
        while size > 13
            && f64::from(appearance::small_action_width(title, size) + size + 24) > self.width
        {
            size -= 1;
        }
        let text = if primary {
            TextStyle {
                foreground: Some(Rgb::from_hex(self.prose.palette.surface[0])),
                ..self.text(0, size)
            }
        } else {
            self.text(if trailing { 3 } else { 2 }, size)
        };
        button(key, title, action(event))
            .height((size * 2 + 8).max(44))
            .control_style(ControlStyle {
                text,
                image: Some(icon),
                svg_size: (self.scale > 1.).then_some(size),
                trailing,
                radius: 8,
                fill: primary.then(|| Rgb::from_hex(self.prose.palette.accent[4])),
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
        let compact = self.scale > 1. || bounds.height < (651. + extra).max(692_f64);
        let gap = if compact { 20 } else { 36 };
        let step_gap = if compact { 12 } else { 18 };
        let scroll = self.scale <= 1. && (bounds.height < 439. + extra || bounds.width < 320.);
        let mut views = Vec::new();
        if scroll {
            let mut guide = TextBuffer::default();
            guide.push_styled(
                "Connect to Bruhs\n",
                TextStyle {
                    font: self.prose.heading,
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
            views.push(self.title("setup-title", "Connect to Bruhs", true));
            {
                let mut caption = TextBuffer::default();
                caption.push_styled(
                    if review.is_some() || self.scale > 1. {
                        caption_text
                    } else {
                        "Follow threads and reply\nfrom your phone."
                    },
                    self.text(3, 15),
                );
                let width = self.width.min(276.);
                let height = self.body_height(caption_text, width, 45);
                let caption = rich_label("setup-caption", caption.snapshot())
                    .width(width.to_u16_saturating())
                    .height(height)
                    .control_style(ControlStyle {
                        text: self.body(),
                        centered: true,
                        line_height: Some(22.5 * self.scale),
                        ..Default::default()
                    });
                views.extend([spacer().height(10), centered(caption).height(height)]);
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
                .height((self.scaled(13) * 2 + 8).max(44))
                .control_style(ControlStyle {
                    text: self.text(3, self.scaled(13)),
                    ..Default::default()
                })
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
        let guide = column(views).gap(0);
        if self.scale > 1. {
            guide
                .scroll_y_fit("pairing-setup")
                .scroll_label("Connect to Bruhs")
        } else {
            guide
        }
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
    let style = Style::new(mode, bounds, scale);
    let back = || style.back("back", action(Setup::Back));
    let pane = match page {
        Page::Intro => {
            if let Some(back) = review.and_then(Review::back) {
                let size = style.scaled(14);
                let height = (size * 2).max(44);
                let area = Rect {
                    height: (bounds.height - f64::from(height)).max(0.),
                    ..bounds
                };
                column([
                    style.back("choose-another", back),
                    style.intro(area, review),
                ])
                .gap(0)
            } else {
                column([style.intro(bounds, review)]).gap(0)
            }
        }
        Page::Reading | Page::TaskToken(_) => {
            let title = if matches!(page, Page::Reading) {
                "Reading pairing link…"
            } else {
                "Waiting for access token…"
            };
            column([back(), style.title("reading", title, false)])
        }
        Page::TaskAddress(address) => {
            let ready = !address.trim().is_empty();
            let size = style.scaled(16).min(27);
            let mut field = input("task-address", "https://", address, |s| {
                action(Setup::Address(s))
            })
            .height((size * 2 + 8).max(44))
            .control_style(ControlStyle {
                text: style.text(0, size),
                accessibility_label: Some("Task host address".into()),
                ..Default::default()
            })
            .on_cancel(action(Setup::Back));
            if ready {
                field = field.on_submit(action(Setup::EnterToken));
            }
            column([
                back(),
                style.title("setup-title", "Add task host", false),
                style.note("task-address-label", "Server address"),
                field,
                style
                    .control(
                        "task-enter-token",
                        "Enter access token",
                        Setup::EnterToken,
                        asset!("shield-check"),
                        true,
                    )
                    .enabled(ready),
            ])
        }
        Page::Advanced => {
            let mut options = vec![
                back(),
                style.title("setup-title", "Advanced", false),
                style.control(
                    "manual",
                    "Enter pairing link",
                    Setup::Read(Source::Paste),
                    asset!("copy"),
                    false,
                ),
                style.option(
                    "computers",
                    "Show saved computers",
                    Action::Connection(Event::List),
                ),
            ];
            if tasks {
                options.push(style.option("task-host", "Add task host", action(Setup::TaskHost)));
            }
            if relay {
                options.push(style.option(
                    "private-relay",
                    "Private relay",
                    Action::Connection(Event::OpenRelay),
                ));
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
                style.title(
                    "setup-title",
                    if task_host {
                        "Connect to this task host?"
                    } else {
                        "Pair with this computer?"
                    },
                    false,
                ),
                document(
                    "pair-origin",
                    "Pairing details",
                    content.snapshot().start_at_top(true),
                )
                .flex_basis(164),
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
        Page::Pairing => column([style.title("pairing", "Pairing…", false)]),
        Page::Saved => column([
            back(),
            style.title("pair-saved", "Computer paired", false),
            style.note(
                "pair-next",
                "Choose this computer from your saved computers when you want to connect.",
            ),
        ]),
        Page::Error(issue) => {
            let mut content = TextBuffer::default();
            content.push_styled(issue.message(), style.text(2, 15));
            column([
                back(),
                style.title("problem", "Couldn’t pair", false),
                document(
                    "reason",
                    "Pairing issue",
                    content.snapshot().start_at_top(true),
                )
                .flex_basis(164),
            ])
        }
    };
    let pane = if matches!(page, Page::Intro) {
        pane
    } else {
        column([pane
            .gap(16)
            .scroll_y_fit("pairing-page")
            .scroll_label("Connection setup")])
    };
    centered(pane.width(488).padding(16))
}
