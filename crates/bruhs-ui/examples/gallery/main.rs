use bruhs_ui::controls::{ButtonStyle, Controls};
use peel::*;
use std::io::{self, Write};

mod component;
mod design;
mod hot;
mod inspect;
mod layout;
mod logic;
mod parts;
mod rules;
mod state;
mod style;
#[cfg(test)]
mod tests;
#[cfg(feature = "gallery-capture")]
mod verify;
use parts::{Command, Face};
use rules::Rule;
use state::State;
use style::Style;

const WIDTH: u16 = 760;
const HEIGHT: u16 = 610;

#[derive(Clone)]
enum Action {
    Page(bool),
    Edit(String),
    Select(usize),
    Scroll(f64),
    Count,
    Reset,
    Load(u64),
    Frame(Box<hot::Frame>),
    Style(Style),
    Rules(rules::Rules),
    Inspect,
    Step(bool),
    Layout(design::Design),
    Exit,
    Invalid,
}

#[derive(Default)]
struct Gallery {
    state: State,
    host: hot::Host,
    style: Style,
    rules: rules::Rules,
    design: design::Design,
    inspector: Option<inspect::Inspector>,
    connected: bool,
    scrollbar: ButtonBinding,
}

fn listen(cx: &mut Context<Action>) {
    cx.latest("gallery", || {
        let mut line = String::new();
        match io::stdin().read_line(&mut line) {
            Ok(0) | Err(_) => Action::Exit,
            Ok(_) => match line.trim_end_matches(['\r', '\n']) {
                text if text.starts_with("load ") => {
                    text[5..].parse().map_or(Action::Invalid, Action::Load)
                }
                text if text.starts_with("frame ") => {
                    hot::Frame::parse(text).map_or(Action::Invalid, |f| Action::Frame(Box::new(f)))
                }
                "snapshot" => Action::Inspect,
                "exit" => Action::Exit,
                text if text.starts_with("rules-v1 ") => {
                    rules::Rules::parse(text).map_or(Action::Invalid, Action::Rules)
                }
                text if text.starts_with("layout ") => {
                    design::Design::parse(text).map_or(Action::Invalid, Action::Layout)
                }
                text => Style::parse(text).map_or(Action::Invalid, Action::Style),
            },
        }
    });
}

impl App for Gallery {
    type Action = Action;
    fn start(&mut self, cx: &mut Context<Action>) {
        if let Some(key) = self.state.focus {
            cx.focus(key);
        }
        if self.connected {
            listen(cx);
        }
    }
    fn theme(&self) -> Option<Theme> {
        Some(self.style.controls().theme)
    }
    fn view(&self) -> View<Action> {
        self.body()
    }

    fn view_for(&self, mut bounds: Rect) -> View<Action> {
        if let Some(inspector) = &self.inspector {
            bounds.height = (bounds.height - 44.).max(0.);
            inspector.show(
                bounds,
                || self.body(),
                Action::Step(false),
                Action::Step(true),
            )
        } else {
            self.body()
        }
    }

    fn update(&mut self, action: Action, cx: &mut Context<Action>) {
        let previous = (self.state.selected, self.state.count, self.rules);
        match action {
            Action::Page(page) => {
                self.state.compose = page;
                cx.focus(if page { "draft" } else { "controls" });
            }
            Action::Edit(draft) => self.state.draft = draft,
            Action::Select(index) => self.state.selected = index,
            Action::Scroll(offset) => self.state.offset = offset,
            Action::Count => self.state.count = self.rule().next(self.state.count),
            Action::Reset => self.state.count = self.rule().reset,
            Action::Step(next) => {
                if let Some(inspector) = &mut self.inspector {
                    inspector.step(next);
                }
            }
            Action::Exit => std::process::exit(0),
            event => {
                match event {
                    Action::Load(worker) => self.load(worker),
                    Action::Frame(frame) => {
                        if let Some(reply) = self.receive(*frame) {
                            println!("{reply}");
                        }
                    }
                    Action::Rules(rules) => {
                        self.rules = rules;
                        println!("styled");
                    }
                    Action::Layout(layout) => {
                        self.design = layout;
                        println!("styled");
                    }
                    Action::Style(style) => {
                        self.style = style;
                        println!("styled");
                    }
                    Action::Inspect => println!("snapshot {}", self.state.encode(cx.focused())),
                    Action::Invalid => println!("invalid"),
                    _ => unreachable!(),
                }
                if self.connected {
                    let _ = io::stdout().flush();
                    listen(cx);
                }
            }
        }
        if previous != (self.state.selected, self.state.count, self.rules) {
            self.refresh();
        }
    }
}

impl Gallery {
    fn rule(&self) -> rules::Rule {
        self.rules.0[self.state.selected]
    }

    fn body(&self) -> View<Action> {
        let c = self.style.controls();
        let compose = self.state.compose;
        let tabs = c
            .segmented(
                "pages",
                c.theme.window,
                [
                    ("controls", "Controls", Action::Page(false), !compose),
                    ("composer", "Composer", Action::Page(true), compose),
                ],
            )
            .width(264)
            .height(self.style.height);
        column([
            row([
                heading("title", self.design.title.clone()).control_style(ControlStyle {
                    text: c.theme.heading,
                    ..Default::default()
                }),
                tabs,
            ])
            .height(self.style.height.max(36)),
            if compose {
                self.composer(c)
            } else {
                self.controls(c)
            },
        ])
        .padding(self.design.padding)
        .gap(self.design.gap)
        .background(c.theme.window)
    }

    fn panel(&self, title: Key, caption: &str, body: View<Action>) -> View<Action> {
        column([
            heading(title, caption).control_style(ControlStyle {
                text: self.style.controls().theme.heading,
                ..Default::default()
            }),
            body,
        ])
        .padding(self.style.inset + 4)
        .gap(self.style.gap)
        .background(Rgb::from_hex(self.style.palette.surface[1]))
        .corner_radius(self.style.radius)
    }

    fn controls(&self, c: Controls) -> View<Action> {
        let s = self.style;
        let parts = self.parts();
        let group = row(parts.buttons.iter().map(|button| {
            let (key, style) = match button.face {
                Face::Primary => ("add", ButtonStyle::Primary),
                Face::Outline => ("reset", ButtonStyle::Outline),
                Face::Soft => ("soft", ButtonStyle::Soft),
                Face::Ghost => ("disabled", ButtonStyle::Ghost),
            };
            let action = match button.command {
                Command::Count => Action::Count,
                Command::Reset => Action::Reset,
            };
            c.button(key, &button.title, action, style, c.theme.surface)
                .enabled(button.enabled)
                .fill_height()
        }))
        .gap(s.gap)
        .height(s.height);
        let status = label("count", parts.status.clone()).control_style(ControlStyle {
            text: c.theme.body,
            ..Default::default()
        });
        let buttons = column(if parts.status_first {
            [status, group]
        } else {
            [group, status]
        })
        .gap(s.gap);
        let choices = row(["draft-mode", "review-mode", "published-mode"]
            .into_iter()
            .enumerate()
            .map(|(i, key)| {
                c.choice(
                    ("mode", "Stage"),
                    key,
                    &parts.modes[i],
                    Action::Select(i),
                    parts.selected == i,
                )
                .fill_height()
            }))
        .gap(s.gap)
        .height(s.height);
        let keys = row([
            label("shortcut", parts.shortcut.clone()).control_style(ControlStyle {
                text: c.theme.body,
                ..Default::default()
            }),
            c.keycap("modifier", "Ctrl"),
            c.keycap("letter", "K"),
        ])
        .height(30)
        .gap(s.gap);
        let mut panels = vec![
            self.panel("actions", &self.design.buttons, buttons),
            self.panel("choices", &parts.choices, choices),
        ];
        if self.design.choices_first {
            panels.swap(0, 1);
        }
        if self.design.show_keys {
            panels.push(self.panel("keys", "Keyboard shortcuts", keys));
        }
        column(panels).gap(s.gap + 4)
    }

    fn composer(&self, c: Controls) -> View<Action> {
        let s = self.style;
        let parts = self.parts();
        let history = vertical_viewport(1200., self.state.offset, Action::Scroll, move |r| {
            HISTORY
                .iter()
                .enumerate()
                .map(|(index, &key)| {
                    let y = f64::from(u16::try_from(index).expect("row index")) * 60.;
                    let item = label(
                        key,
                        format!("{:02}    {}", index + 1, SAMPLE[index % SAMPLE.len()]),
                    )
                    .control_style(ControlStyle {
                        text: c.theme.body,
                        ..Default::default()
                    });
                    (
                        Rect {
                            x: 0.,
                            y,
                            width: r.width,
                            height: 56.,
                        },
                        item,
                    )
                })
                .collect()
        })
        .vertical_scrollbar(
            "scroll",
            "History",
            &self.scrollbar,
            Rgb::from_hex(s.palette.surface[4]),
            c.theme.selection,
        );
        let draft = input("draft", &parts.placeholder, &self.state.draft, Action::Edit)
            .control_style(ControlStyle {
                text: c.theme.body,
                fill: Some(c.theme.window),
                border: Some(Rgb::from_hex(s.palette.surface[3])),
                radius: s.radius,
                text_padding: Some((s.inset, 4)),
                ..Default::default()
            })
            .height(s.height + 10);
        let clear = c
            .button(
                "clear",
                &parts.clear,
                Action::Edit(String::new()),
                ButtonStyle::Outline,
                c.theme.surface,
            )
            .width(parts.clear_width)
            .height(s.height + 10)
            .enabled(!self.state.draft.is_empty());
        column([
            self.panel("history", &parts.history, history),
            row([draft, clear])
                .padding(s.inset)
                .gap(s.gap)
                .height(s.height + 10 + 2 * s.inset)
                .background(c.theme.surface)
                .corner_radius(s.radius),
        ])
        .gap(s.gap + 4)
    }
}

const HISTORY: [&str; 20] = [
    "r01", "r02", "r03", "r04", "r05", "r06", "r07", "r08", "r09", "r10", "r11", "r12", "r13",
    "r14", "r15", "r16", "r17", "r18", "r19", "r20",
];
const SAMPLE: [&str; 4] = [
    "Can we move the review to Thursday?",
    "Yes, the design team is free at two.",
    "I will bring the latest desktop build.",
    "Let's check keyboard navigation first.",
];

fn main() -> io::Result<()> {
    let mut args = std::env::args().skip(1);
    let mut gallery = Gallery {
        inspector: std::env::var_os("PEEL_INSPECT").map(|_| inspect::Inspector::default()),
        ..Gallery::default()
    };
    match args.next().as_deref() {
        #[cfg(feature = "gallery-capture")]
        Some("--check") => return verify::check(args),
        #[cfg(not(feature = "gallery-capture"))]
        Some("--check") => return Err(io::Error::other("Run ./peel check for headless captures")),
        Some("--live") => {
            let mut initial = String::new();
            io::stdin().read_line(&mut initial)?;
            gallery.state = State::decode(initial.trim_end_matches(['\r', '\n']))
                .ok_or_else(|| io::Error::other("Invalid gallery snapshot"))?;
            gallery.connected = true;
        }
        None => {}
        _ => return Err(io::Error::other("Expected --check or --live")),
    }
    run("Peel gallery", WIDTH, HEIGHT, gallery)
}
