mod diff;
mod lifetime;
mod mode;
mod qr;
mod review;
mod scratch;
use super::*;
use crate::phone::{Command, Lifetime, Status};
use bruhs_models::{
    mobile::{MobileDevice, MobileScope},
    EpochMs, Uuid,
};
use peel::ButtonBinding;
use review::{approvals, terminal};

pub(super) const LINK: Key = "settings-sharing";
pub(super) const TITLE: &str = "Sharing & access";
const DEVICES: Key = "sharing-devices";
const DEVICE_ROW: u16 = 52;
const DEVICE_ROWS: usize = 5;
const KEEP: Key = "sharing-keep";
const TERMINAL: Key = "sharing-pair-terminal";
const APPROVALS: Key = "sharing-pair-approvals";
const PROMPTS: Key = "sharing-pair-prompts";
const BACK: Key = "sharing-prompts-back";
const PROJECTS: Key = "sharing-projects-toggle";
const CONFIRM: Key = "sharing-prompts-confirm";
const READ_ONLY: &str = "Read only";
const WITH_PROMPTS: &str = "Read + prompts";
const WITH_PROJECTS: &str = "Read + prompts + new threads";
const WITH_DIFFS: &str = "Read + diffs";

fn grant(prompts: bool, approvals: bool) -> &'static str {
    match (prompts, approvals) {
        (false, false) => READ_ONLY,
        (true, false) => WITH_PROMPTS,
        (false, true) => "Read + approvals",
        (true, true) => "Read + prompts + approvals",
    }
}

fn terminal_grant(input: bool) -> &'static str {
    if input {
        "Read + terminal input"
    } else {
        "Read + terminal view"
    }
}

fn offer_title(status: &Status) -> View<Action> {
    let access = match status.offering_terminal {
        Some(input) => terminal_grant(input),
        None if status.offering_diff => WITH_DIFFS,
        None if status.offering_projects => WITH_PROJECTS,
        None => grant(status.offering_prompts, status.offering_approvals),
    };
    let title = heading("sharing-title", access);
    if status.offering_terminal.is_some()
        || status.offering_projects
        || (status.offering_prompts && status.offering_approvals)
    {
        title.control_style(ControlStyle {
            text: appearance::small_action(),
            wrap_label: status.offering_projects,
            ..Default::default()
        })
    } else {
        title
    }
}

fn access(device: &MobileDevice) -> String {
    use MobileScope::*;
    let scopes = &device.scopes;
    if scopes.is_empty() {
        return "No permissions".into();
    }
    if scopes.len() == 3
        && [Read, Prompt, LinkedDrafts]
            .iter()
            .all(|scope| scopes.contains(scope))
    {
        return WITH_PROJECTS.into();
    }
    if scopes.len() == 2 && scopes.contains(&Read) && scopes.contains(&Diff) {
        return WITH_DIFFS.into();
    }
    if scopes.contains(&Read)
        && scopes.contains(&Terminal)
        && scopes
            .iter()
            .all(|s| matches!(s, Read | Terminal | TerminalInput))
    {
        return terminal_grant(scopes.contains(&TerminalInput)).into();
    }
    if scopes.contains(&Read)
        && scopes
            .iter()
            .all(|scope| matches!(scope, Read | Prompt | Approve))
    {
        return grant(scopes.contains(&Prompt), scopes.contains(&Approve)).into();
    }
    scopes
        .iter()
        .map(|scope| match scope {
            Read => "Read",
            Prompt => "Prompts",
            Approve => "Approvals",
            Terminal => "Terminal",
            TerminalInput => "Terminal input",
            Diff => "Changes",
            LinkedDrafts => "Linked drafts",
            Usage => "Usage",
        })
        .collect::<Vec<_>>()
        .join(", ")
}

#[derive(Clone)]
pub(crate) enum Change {
    Device(u64),
    ReviewSwitch,
    ReviewLifetime,
    SetLifetime(ButtonBinding, Lifetime),
    Read(ButtonBinding, Lifetime),
    Start(ButtonBinding, bool),
    ConfirmSwitch(ButtonBinding),
    ReviewTerminal,
    ReviewApprovals,
    ReviewDiff(ButtonBinding, Lifetime),
    ConfirmDiff(ButtonBinding),
    ToggleExtra(ButtonBinding),
    ConfirmReview(ButtonBinding),
    ReviewPrompts(ButtonBinding, Lifetime),
    BackReview(ButtonBinding),
    Keep,
    Send(Command),
}

enum Review {
    Switch(mode::Switch),
    Lifetime(lifetime::Picker),
    Diff(diff::Panel),
    Options(review::Panel),
}

#[derive(Default)]
struct PairButtons {
    read: ButtonBinding,
    prompts: ButtonBinding,
    diff: ButtonBinding,
}

#[derive(Default)]
pub(super) struct Page {
    start: ButtonBinding,
    pair: PairButtons,
    revoke: Option<Uuid>,
    review: Option<Review>,
    code: Option<qr::PairingQr>,
}

impl Sidebar {
    pub(crate) fn set_pairing_qr(&mut self, link: Option<&str>) {
        if let Some(page) = &mut self.dock.settings.sharing {
            page.review = None;
            page.pair = PairButtons::default();
            page.code = link.and_then(qr::PairingQr::encode);
        }
    }

    pub(crate) fn sharing_open(&self) -> bool {
        self.dock.phone.available
            && matches!(self.dock.overlay, Overlay::Settings(_))
            && self.dock.settings.sharing.is_some()
            && !self.dock.settings.expanded
    }
}

fn active(status: &Status) -> impl Iterator<Item = (u64, &MobileDevice)> {
    let now = EpochMs::now().as_millis();
    status
        .devices
        .iter()
        .zip(1u64..)
        .filter_map(move |(device, row)| {
            (status.running && !device.revoked && device.expires_at_ms > now)
                .then_some((row, device))
        })
}

fn change(event: Change) -> Action {
    edit(Edit::Sharing(event))
}

impl Page {
    fn selected<'a>(&self, status: &'a Status) -> Option<&'a MobileDevice> {
        let id = self.revoke?;
        active(status)
            .map(|(_, device)| device)
            .find(|device| device.id == id)
    }

    pub(super) fn confirming(&self, status: &Status) -> bool {
        self.selected(status).is_some()
            || matches!(self.review, Some(Review::Switch(_)))
            || (self.review.is_some() && status.running && !status.offering)
    }

    pub(super) fn panel_open(&self, status: &Status) -> bool {
        self.confirming(status) || (status.running && status.offering && self.code.is_some())
    }

    pub(super) fn update(&mut self, event: Change, status: &Status, cx: &mut Context<Action>) {
        match event {
            Change::Keep | Change::BackReview(_) => {
                if let Change::BackReview(binding) = event {
                    let current = match &self.review {
                        Some(Review::Options(panel)) => &panel.binding,
                        Some(Review::Diff(panel)) => &panel.binding,
                        _ => return,
                    };
                    if *current != binding {
                        return;
                    }
                }
                self.revoke = None;
                cx.focus(match self.review.take() {
                    Some(Review::Switch(_)) if status.busy || status.offering => LINK,
                    Some(Review::Switch(_)) => mode::SWITCH,
                    Some(Review::Lifetime(_)) if status.busy => LINK,
                    Some(Review::Lifetime(_)) => lifetime::LINK,
                    Some(Review::Diff(_)) => diff::LINK,
                    Some(Review::Options(panel)) => panel.origin(),
                    None => DEVICES,
                });
            }
            _ if status.busy => {}
            Change::ReviewSwitch => {
                if !status.offering && !self.confirming(status) {
                    self.start = ButtonBinding::default();
                    self.pair = PairButtons::default();
                    self.review = Some(Review::Switch(mode::Switch::new(status)));
                    cx.focus(mode::BACK);
                }
            }
            Change::ConfirmSwitch(binding) => {
                let Some(Review::Switch(panel)) = &self.review else {
                    return;
                };
                let Some(command) = panel.command(status, binding) else {
                    return;
                };
                self.review = None;
                self.code = None;
                self.start = ButtonBinding::default();
                self.revoke = None;
                cx.focus(LINK);
                cx.emit(Action::Phone(command));
            }
            _ if matches!(self.review, Some(Review::Switch(_))) => {}
            Change::Start(binding, remote) => {
                if binding != self.start
                    || status.running
                    || status.offering
                    || status.remote != remote
                {
                    return;
                }
                self.start = ButtonBinding::default();
                cx.focus(LINK);
                cx.emit(Action::Phone(if remote {
                    Command::StartRemote
                } else {
                    Command::Start
                }));
            }
            Change::SetLifetime(binding, period) => {
                let Some(Review::Lifetime(picker)) = &self.review else {
                    return;
                };
                if !status.running
                    || status.offering
                    || picker.binding != binding
                    || picker.current != status.lifetime
                {
                    return;
                }
                self.review = None;
                cx.focus(lifetime::LINK);
                cx.emit(Action::Phone(Command::SetLifetime(period)));
            }
            Change::Read(binding, period) => {
                if !status.running
                    || status.offering
                    || self.confirming(status)
                    || self.pair.read != binding
                    || period != status.lifetime
                {
                    return;
                }
                self.pair = PairButtons::default();
                cx.focus(LINK);
                cx.emit(Action::Phone(Command::Pair));
            }
            Change::ReviewLifetime
            | Change::ReviewDiff(..)
            | Change::ReviewApprovals
            | Change::ReviewPrompts(..)
            | Change::ReviewTerminal => {
                if !status.running || status.offering || self.confirming(status) {
                    return;
                }
                let (page, back) = match event {
                    Change::ReviewDiff(binding, period) => {
                        if self.pair.diff != binding || period != status.lifetime {
                            return;
                        }
                        (Review::Diff(diff::Panel::new(status)), diff::BACK)
                    }
                    Change::ReviewLifetime => (
                        Review::Lifetime(lifetime::Picker::new(status.lifetime)),
                        lifetime::BACK,
                    ),
                    Change::ReviewPrompts(binding, period) => {
                        if self.pair.prompts != binding || period != status.lifetime {
                            return;
                        }
                        (
                            Review::Options(review::Panel::new(review::Grant::Prompts, status)),
                            BACK,
                        )
                    }
                    Change::ReviewTerminal => (
                        Review::Options(review::Panel::new(review::Grant::Terminal, status)),
                        terminal::BACK,
                    ),
                    _ => (
                        Review::Options(review::Panel::new(review::Grant::Approvals, status)),
                        approvals::BACK,
                    ),
                };
                self.pair = PairButtons::default();
                self.review = Some(page);
                cx.focus(back);
            }
            Change::ToggleExtra(_) | Change::ConfirmReview(_) | Change::ConfirmDiff(_) => {
                if !status.running || status.offering {
                    return;
                }
                let command = match (event, &mut self.review) {
                    (Change::ConfirmDiff(binding), Some(Review::Diff(panel)))
                        if panel.binding == binding && panel.current(status) =>
                    {
                        Command::PairDiff
                    }
                    (Change::ToggleExtra(binding), Some(Review::Options(panel)))
                        if panel.binding == binding && panel.current(status) =>
                    {
                        cx.focus(panel.toggle());
                        return;
                    }
                    (Change::ConfirmReview(binding), Some(Review::Options(panel)))
                        if panel.binding == binding && panel.current(status) =>
                    {
                        panel.command()
                    }
                    _ => return,
                };
                self.review = None;
                cx.focus(LINK);
                cx.emit(Action::Phone(command));
            }
            _ if self.review.is_some() && status.running && !status.offering => {}
            Change::Device(key) => {
                if let Some((_, device)) = active(status).find(|(row, _)| *row == key) {
                    self.pair = PairButtons::default();
                    self.revoke = Some(device.id);
                    cx.focus(KEEP);
                }
            }
            Change::Send(command) => {
                let allowed = match command {
                    Command::Refresh
                    | Command::SetLifetime(_)
                    | Command::Pair
                    | Command::Switch { .. }
                    | Command::Start
                    | Command::StartRemote
                    | Command::PairPrompts
                    | Command::PairProjects
                    | Command::PairApprovals
                    | Command::PairReviews
                    | Command::PairDiff
                    | Command::PairTerminal { .. } => false,
                    Command::Stop => status.running,
                    Command::Copy | Command::Cancel => status.running && status.offering,
                    Command::Scratch { device, enabled } => {
                        self.selected(status).is_some_and(|row| {
                            row.id == device && scratch::enabled(status, row) == Some(!enabled)
                        })
                    }
                    Command::Revoke(id) => {
                        self.selected(status).is_some_and(|device| device.id == id)
                    }
                };
                if allowed {
                    self.pair = PairButtons::default();
                    if matches!(command, Command::Scratch { .. }) {
                        cx.focus(DEVICES);
                    } else if !matches!(command, Command::Copy) {
                        cx.focus(LINK);
                    }
                    self.revoke = None;
                    self.review = None;
                    cx.emit(Action::Phone(command));
                }
            }
        }
    }

    pub(super) fn view(&self, status: &Status, width: f64, height: f64) -> View<Action> {
        self.view_sized(status, (width, height), false)
    }

    pub(super) fn view_sized(
        &self,
        status: &Status,
        (width, height): (f64, f64),
        sized_devices: bool,
    ) -> View<Action> {
        let action = |key, name: &'static str, command| {
            button(key, name, change(Change::Send(command))).enabled(!status.busy)
        };
        let offering = status.running && status.offering;
        if let Some(review) = self
            .review
            .as_ref()
            .filter(|review| matches!(review, Review::Switch(_)) || (status.running && !offering))
        {
            return match review {
                Review::Switch(panel) => panel.view(status, width),
                Review::Lifetime(picker) => picker.view(status, width),
                Review::Diff(panel) => panel.view(status, width),
                Review::Options(panel) => panel.view(status, width),
            };
        }
        let tight = status.running
            && !offering
            && width < 380.
            && height < 520.
            && self.selected(status).is_none();
        let brief = tight || (status.running && !offering && width < 520. && height < 370.);
        let stop = || action("sharing-stop", "Stop phone access", Command::Stop);
        let choose_period =
            status.running && !status.offering && !status.busy && self.selected(status).is_none();
        let title = if offering {
            offer_title(status).height(28)
        } else if tight && choose_period {
            let stop_name = if width < 260. {
                "Stop"
            } else if status.remote {
                "Stop remote"
            } else {
                "Stop local"
            };
            row([
                lifetime::button_for(status.lifetime, width),
                action("sharing-stop", stop_name, Command::Stop).width(if width < 260. {
                    56
                } else {
                    100
                }),
            ])
            .gap(4)
            .height(32)
        } else if tight {
            row([
                heading(
                    "sharing-title",
                    if status.remote {
                        "Remote"
                    } else if width < 304. {
                        "Local"
                    } else {
                        "Same network"
                    },
                )
                .control_style(ControlStyle {
                    text: appearance::small_action(),
                    ..Default::default()
                }),
                stop().width(152).height(32),
            ])
            .gap(4)
            .height(32)
        } else {
            let heading = heading(
                "sharing-title",
                if status.running && status.remote {
                    "Remote: On"
                } else if status.running {
                    "Same network: On"
                } else if status.remote {
                    "Remote: Off"
                } else {
                    "Same network: Off"
                },
            )
            .height(28);
            if choose_period && width >= 380. {
                row([
                    heading,
                    lifetime::button_for(status.lifetime, width).width(174),
                ])
                .height(32)
            } else {
                heading
            }
        };
        let mut content = vec![title];
        if status.busy {
            content.push(label("sharing-busy", "Updating phone access…").height(28));
        } else if let Some(notice) = status.notice {
            content.push(inbox::message("sharing-notice", notice).height(if tight {
                36
            } else {
                44
            }));
        }
        if let Some(device) = self.selected(status) {
            if let Some(enabled) = scratch::enabled(status, device) {
                return scratch::panel(device, enabled, status.busy, width);
            }
            content.push(
                inbox::message(
                    "sharing-warning",
                    format!(
                        "Revoke access for {}? This device will need to pair again.",
                        device.name
                    ),
                )
                .height(88),
            );
            content.push(
                row([
                    button(KEEP, "Keep access", change(Change::Keep)),
                    action(
                        "sharing-revoke",
                        "Revoke access",
                        Command::Revoke(device.id),
                    ),
                ])
                .gap(8)
                .height(34),
            );
            return column(content).gap(8);
        }
        let description = if offering {
            if let Some(view) = self
                .code
                .as_ref()
                .and_then(|code| code.view(status, width, height))
            {
                return view;
            }
            inbox::message(
                "sharing-offer",
                format!(
                    "Keep this one-time link private. Each use renews access for {}.",
                    status.lifetime.label()
                ),
            )
        } else {
            inbox::message(
                "sharing-description",
                if brief {
                    format!(
                        "Read only. Each use renews access for {}.",
                        status.lifetime.label()
                    )
                } else if status.running {
                    format!(
                        "Show a pairing QR for read-only access to project chats. Each use renews access for {}.",
                        status.lifetime.label()
                    )
                } else if status.remote {
                    "Pair on the same Wi-Fi first. Remote uses saved relay access. Sessions stay encrypted. relay.bruhs.ai sees network addresses and timing.".into()
                } else {
                    "Pair a phone on the same Wi-Fi to read project chats. Each use renews access."
                        .into()
                },
            )
        };
        let description_height = if brief {
            36
        } else if status.remote && !status.running {
            if width < 340. {
                142
            } else if width < 500. {
                94
            } else {
                70
            }
        } else if width < 240. {
            80
        } else {
            64
        };
        let notice_replaces_hint =
            tight && width < 340. && height < 370. && status.notice.is_some();
        if !notice_replaces_hint {
            content.push(description.height(description_height));
        }
        if choose_period && !tight && width < 380. {
            content.push(lifetime::button_for(status.lifetime, width).height(32));
        }
        let switch = !status.busy && !status.offering;
        if switch && (!status.running || width < 380.) {
            content.push(mode::button_for(status).height(if tight { 32 } else { 34 }));
        }
        if !status.running {
            content.push(
                button(
                    "sharing-start",
                    if status.remote {
                        "Start remote access"
                    } else {
                        "Start phone access"
                    },
                    change(Change::Start(self.start.clone(), status.remote)),
                )
                .button_binding(&self.start)
                .enabled(!status.busy && !status.offering)
                .height(34),
            );
        } else {
            if offering {
                content.push(stop().height(34));
            } else {
                let read = button(
                    "sharing-pair",
                    "Show pairing QR",
                    change(Change::Read(self.pair.read.clone(), status.lifetime)),
                )
                .button_binding(&self.pair.read)
                .enabled(!status.busy);
                let prompts = button(
                    PROMPTS,
                    "Pair with prompts…",
                    change(Change::ReviewPrompts(
                        self.pair.prompts.clone(),
                        status.lifetime,
                    )),
                )
                .button_binding(&self.pair.prompts)
                .enabled(!status.busy);
                let approvals = button(
                    APPROVALS,
                    "Pair with approvals…",
                    change(Change::ReviewApprovals),
                )
                .enabled(!status.busy);
                let terminal = button(
                    TERMINAL,
                    "Pair with terminal…",
                    change(Change::ReviewTerminal),
                )
                .enabled(!status.busy);
                let diffs = button(
                    diff::LINK,
                    "Pair with diffs…",
                    change(Change::ReviewDiff(self.pair.diff.clone(), status.lifetime)),
                )
                .button_binding(&self.pair.diff)
                .enabled(!status.busy);
                if width >= 520. {
                    content.push(row([read, prompts, approvals]).gap(8).height(34));
                    content.push(row([terminal, diffs]).gap(8).height(34));
                } else if width >= 340. {
                    content.push(row([read, prompts]).gap(8).height(34));
                    content.push(row([approvals, terminal]).gap(8).height(34));
                    content.push(diffs.height(34));
                } else {
                    content.extend(
                        [read, prompts, approvals, terminal, diffs]
                            .map(|button| button.height(if tight { 30 } else { 32 })),
                    );
                }
                if switch && width >= 380. {
                    content.push(row([mode::button_for(status), stop()]).gap(8).height(34));
                } else if !tight {
                    content.push(stop().height(34));
                }
            }
        }
        if offering {
            content.push(
                row([
                    action("sharing-copy", "Copy link", Command::Copy),
                    action("sharing-cancel", "Cancel link", Command::Cancel),
                ])
                .gap(8)
                .height(34),
            );
        }
        if status.running {
            content.push(
                heading("sharing-devices-title", "Paired devices").height(if tight {
                    20
                } else {
                    26
                }),
            );
            let rows = Rows::new(active(status).map(|(id, device)| {
                Item::new(id, device.name.as_str())
                    .detail(access(device))
                    .trailing(match scratch::enabled(status, device) {
                        Some(true) => "Scratch on…",
                        Some(false) => "Manage…",
                        None => "Revoke…",
                    })
            }))
            .expect("one row per device");
            if rows.items().is_empty() {
                content.push(label("sharing-empty", "No paired devices").height(30));
            } else {
                let count = u16::try_from(rows.items().len().min(DEVICE_ROWS)).unwrap_or(1);
                let list = list_box(
                    DEVICES,
                    "Paired devices, select to manage access",
                    rows,
                    |key| change(Change::Device(key)),
                );
                content.push(if sized_devices {
                    list.height(DEVICE_ROW * count)
                } else {
                    list
                });
            }
        }
        column(content).gap(if brief {
            2
        } else if height < 400. {
            4
        } else {
            8
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use peel::{Control, Input, Session, Shortcut};

    fn open(status: Status, width: f64) -> Session<Sidebar> {
        let mut app = Sidebar::fixture();
        app.dock.phone = status;
        let mut ui = Session::new(app, width, 800.);
        assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
        ui
    }

    #[test]
    fn sharing_requires_a_service_and_supports_compact_keyboard_search() {
        let mut offline = open(Status::default(), 1100.);
        assert!(offline.node("settings-sharing").is_none());
        assert!(offline.input("settings-search", Input::Edit("phone pairing".into())));
        assert!(offline.node("settings-empty").is_some());
        for width in [1100., 650.] {
            let mut ui = open(
                Status {
                    available: true,
                    ..Status::default()
                },
                width,
            );
            assert!(
                ui.node("settings-sharing").is_some(),
                "missing sharing page with available service"
            );
            assert!(ui.input("settings-inbox", Input::Down));
            if cfg!(target_os = "macos") {
                assert_eq!(ui.take_focus(), Some("settings-environments"));
                assert!(ui.input("settings-environments", Input::Down));
            }
            assert_eq!(ui.take_focus(), Some("settings-sharing"));
            assert!(ui.shortcut(
                Shortcut::character('f', false, false),
                Some("settings-sharing")
            ));
            assert!(ui.input("settings-search", Input::Edit("phone pairing".into())));
            assert!(ui.input("settings-search", Input::Activate));
            assert_eq!(ui.take_focus(), Some("settings-sharing"));
            assert_eq!(
                ui.node("dock-title").unwrap().control.name(),
                "Sharing & access"
            );
            assert!(ui.model().sharing_open());
            assert!(ui.node("sharing-start").is_some());
            assert!(ui.node("sharing-pair").is_none());
            assert!(ui.node("sharing-copy").is_none());
            assert!(ui.shortcut(Shortcut::character('f', false, false), Some(LINK)));
            assert!(!ui.model().sharing_open());
            assert!(ui.dismiss_dialog());
            assert!(!ui.model().sharing_open());
            assert_eq!(ui.take_focus(), Some("draft"));
        }
    }

    pub(super) struct Host {
        app: Sidebar,
        pub(super) sent: Vec<Command>,
    }

    impl peel::App for Host {
        type Action = Action;
        fn view(&self) -> View<Action> {
            self.app.view()
        }
        fn dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
            self.app.dialog(bounds)
        }
        fn update(&mut self, action: Action, cx: &mut Context<Action>) {
            if let Action::Phone(command) = action {
                if let Command::SetLifetime(period) = command {
                    self.app.dock.phone.lifetime = period;
                }
                self.sent.push(command);
            } else {
                self.app.update(action, cx);
            }
        }
    }

    pub(super) fn page(status: Status) -> Session<Host> {
        let mut app = Sidebar::fixture();
        app.dock.phone = status;
        let mut ui = Session::new(Host { app, sent: vec![] }, 1100., 800.);
        assert!(ui.input("settings", Input::Activate));
        assert!(ui.input(LINK, Input::Activate));
        assert!(ui.model().sent.is_empty());
        ui
    }

    pub(super) fn callback(ui: &Session<Host>, key: Key) -> Action {
        let Control::Button {
            action,
            binding: Some(_),
            ..
        } = &ui.node(key).unwrap().control
        else {
            panic!("expected a bound button for {key}")
        };
        action.clone()
    }

    #[test]
    fn phone_sharing_and_copy_are_explicit_and_busy_controls_are_inert() {
        let mut ui = page(Status {
            available: true,
            ..Status::default()
        });
        assert!(ui.input("sharing-start", Input::Activate));
        assert!(matches!(ui.model().sent.as_slice(), [Command::Start]));
        let running = || Status {
            available: true,
            running: true,
            ..Status::default()
        };
        let mut ui = page(running());
        assert!(ui.input("sharing-pair", Input::Activate));
        assert!(matches!(ui.model().sent.as_slice(), [Command::Pair]));
        assert!(ui.node("sharing-copy").is_none());
        let mut ui = page(Status {
            offering: true,
            notice: Some("Link ready"),
            ..running()
        });
        assert!(ui.node("sharing-pair").is_none());
        assert_eq!(
            ui.node("sharing-notice").unwrap().control.name(),
            "Link ready"
        );
        assert!(ui.input("sharing-copy", Input::Activate));
        assert!(ui.input("sharing-cancel", Input::Activate));
        assert!(ui.input("sharing-stop", Input::Activate));
        assert!(matches!(
            ui.model().sent.as_slice(),
            [Command::Copy, Command::Cancel, Command::Stop]
        ));
        assert!(ui.input("settings-inbox", Input::Activate));
        assert!(!ui.model().app.sharing_open());
        let mut ui = page(Status {
            busy: true,
            offering: true,
            ..running()
        });
        for key in ["sharing-copy", "sharing-cancel", "sharing-stop"] {
            assert!(!ui.input(key, Input::Activate));
        }
        ui.dispatch(change(Change::Send(Command::Copy)));
        assert!(ui.model().sent.is_empty());
    }

    #[test]
    fn revoke_requires_the_confirmed_device_and_escape_keeps_access() {
        let device = |name: &str| MobileDevice {
            id: Uuid::new_v4(),
            name: name.into(),
            scopes: Default::default(),
            expires_at_ms: i64::MAX,
            last_seen_ms: None,
            revoked: false,
        };
        let first = device("Work phone");
        let second = device("Home phone");
        let (a, b) = (first.id, second.id);
        let mut ui = page(Status {
            available: true,
            running: true,
            offering: true,
            notice: Some("Ready to pair"),
            devices: vec![
                MobileDevice {
                    revoked: true,
                    ..device("Former")
                },
                first,
                MobileDevice {
                    expires_at_ms: 0,
                    ..device("Expired")
                },
                second,
            ],
            ..Status::default()
        });
        ui.resize(650., 480.);
        assert!(ui.node(DEVICES).unwrap().bounds.height >= 36.);
        assert!(!ui.input(DEVICES, Input::Open(1)));
        assert!(!ui.input(DEVICES, Input::Open(3)));
        assert!(ui.input(DEVICES, Input::Open(2)));
        assert_eq!(ui.take_focus(), Some(KEEP));
        let revoke = ui.node("sharing-revoke").unwrap().bounds;
        let bounds = ui.dialog_bounds().unwrap();
        assert!(revoke.height >= 30. && revoke.y + revoke.height <= bounds.y + bounds.height);
        assert!(ui
            .node("sharing-warning")
            .unwrap()
            .control
            .name()
            .contains("Work phone"));
        assert!(ui.dismiss_dialog());
        assert_eq!(ui.take_focus(), Some(DEVICES));
        assert!(ui.input(DEVICES, Input::Open(4)));
        ui.dispatch(change(Change::Send(Command::Revoke(a))));
        assert!(ui.model().sent.is_empty());
        assert!(ui.input("sharing-revoke", Input::Activate));
        assert!(matches!(ui.model().sent.as_slice(), [Command::Revoke(id)] if *id == b));
        assert_eq!(ui.take_focus(), Some(LINK));
    }
}

#[cfg(test)]
mod qr_tests;

#[cfg(test)]
mod grant_tests;
