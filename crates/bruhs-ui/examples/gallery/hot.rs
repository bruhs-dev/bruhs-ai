use super::parts::{Button, Command, Face, Parts};
use super::{Gallery, Rule};

impl Parts {
    pub fn parse(line: &str) -> Option<Self> {
        fn label(text: &str) -> Option<String> {
            (!text.trim().is_empty()
                && text.chars().count() <= 96
                && !text.contains(char::is_control))
            .then(|| text.to_owned())
        }
        let mut fields = line.strip_prefix("parts-v1\t")?.split('\t');
        let mut view = Self {
            selected: fields.next()?.parse().ok().filter(|n| *n < 3)?,
            status_first: fields.next()?.parse().ok()?,
            clear_width: fields
                .next()?
                .parse()
                .ok()
                .filter(|n| (48..=240).contains(n))?,
            status: label(fields.next()?)?,
            modes: [
                label(fields.next()?)?,
                label(fields.next()?)?,
                label(fields.next()?)?,
            ],
            choices: label(fields.next()?)?,
            shortcut: label(fields.next()?)?,
            history: label(fields.next()?)?,
            placeholder: label(fields.next()?)?,
            clear: label(fields.next()?)?,
            buttons: Vec::new(),
        };
        for _ in 0..4 {
            let Some(face) = fields.next() else { break };
            let face = match face {
                "Primary" => Face::Primary,
                "Outline" => Face::Outline,
                "Soft" => Face::Soft,
                "Ghost" => Face::Ghost,
                _ => return None,
            };
            if view.buttons.iter().any(|b| b.face == face) {
                return None;
            }
            view.buttons.push(Button {
                face,
                command: match fields.next()? {
                    "Count" => Command::Count,
                    "Reset" => Command::Reset,
                    _ => return None,
                },
                enabled: fields.next()?.parse().ok()?,
                title: label(fields.next()?)?,
            });
        }
        (!view.buttons.is_empty() && fields.next().is_none()).then_some(view)
    }
}

#[derive(Default)]
pub(super) struct Host {
    active: Option<(u64, Parts)>,
    pending: Option<u64>,
    revision: u64,
}

#[derive(Clone)]
pub(super) struct Frame {
    worker: u64,
    revision: u64,
    view: Option<Parts>,
}

impl Frame {
    pub fn parse(text: &str) -> Option<Self> {
        let mut fields = text.strip_prefix("frame ")?.splitn(3, ' ');
        Some(Self {
            worker: fields.next()?.parse().ok()?,
            revision: fields.next()?.parse().ok()?,
            view: Parts::parse(fields.next()?),
        })
    }
}

impl Host {
    fn accept(&mut self, frame: Frame) -> Option<&'static str> {
        if frame.revision != self.revision {
            return None;
        }
        let installing = self.pending == Some(frame.worker);
        if installing {
            self.pending = None;
        } else if self.active.as_ref().map(|a| a.0) != Some(frame.worker) {
            return None;
        }
        if let Some(view) = frame.view {
            self.active = Some((frame.worker, view));
            installing.then_some("styled")
        } else if installing {
            Some("invalid")
        } else {
            self.active = None;
            eprintln!("Component failed while updating. Resuming the built-in view.");
            None
        }
    }
}

impl Gallery {
    pub(super) fn parts(&self) -> std::borrow::Cow<'_, Parts> {
        match &self.host.active {
            Some((_, view)) => std::borrow::Cow::Borrowed(view),
            None => std::borrow::Cow::Owned(super::component::view(
                self.state.selected,
                self.state.count,
                self.rule(),
            )),
        }
    }

    fn request_view(&self, worker: u64) {
        let Rule { step, reset, limit } = self.rule();
        println!(
            "render {worker} {} {} {} {step} {reset} {limit}",
            self.host.revision, self.state.selected, self.state.count
        );
    }

    pub(super) fn load(&mut self, worker: u64) {
        self.host.pending = Some(worker);
        self.request_view(worker);
    }

    pub(super) fn refresh(&mut self) {
        self.host.revision += 1;
        if let Some((worker, _)) = &self.host.active {
            self.request_view(*worker);
        }
        if let Some(worker) = self.host.pending {
            self.request_view(worker);
        }
    }

    pub(super) fn receive(&mut self, frame: Frame) -> Option<&'static str> {
        self.host.accept(frame)
    }
}
