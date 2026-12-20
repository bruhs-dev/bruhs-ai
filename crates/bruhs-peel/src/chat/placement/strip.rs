use super::{branches, Event, Service};
use crate::{appearance, Action, Sidebar, Thread};
use bruhs_models::logic::run_place::WorkspaceChoice;
use bruhs_ui::icons;
use peel::{
    button, column, label, list_box, row, spacer, ControlStyle, Item, Key, Rgb, Rows, View,
};

pub(crate) const CHIP: Key = "workspace-chip";
pub(crate) const MENU: Key = "workspace-menu";
const PROJECT: Key = "composer-project";
const PLACED: Key = "composer-worktree";
pub(crate) const BRANCH: Key = "composer-branch";
const DIRTY: Key = "composer-dirty";
const MARGIN: u16 = 22;
const PADDING: u16 = 8;
const CHIP_HEIGHT: u16 = 24;
const STRIP_HEIGHT: u16 = CHIP_HEIGHT + 9;
const RADIUS: u16 = 14;
const ICON: u16 = 12;
const CHIP_PADDING: u16 = 6;
const CHIP_TEXT: u16 = 12;
const MAX_CHIP: u16 = 224;
const MAX_BRANCH: u16 = 256;
const MENU_WIDTH: u16 = 256;
const MENU_ROW: u16 = 30;
const MENU_DETAIL_ROW: u16 = 46;
const MENU_GAP: u16 = 8;

pub(super) fn workspace_focus(thread: &Thread) -> Key {
    if thread.reply.place().has_place() {
        "draft"
    } else {
        CHIP
    }
}

pub(crate) fn row_id(choice: WorkspaceChoice) -> u64 {
    match choice {
        WorkspaceChoice::Checkout => 0,
        WorkspaceChoice::NewWorktree => 1,
        WorkspaceChoice::PreviousWorktree => 2,
    }
}

fn choice_of(id: u64) -> WorkspaceChoice {
    match id {
        1 => WorkspaceChoice::NewWorktree,
        2 => WorkspaceChoice::PreviousWorktree,
        _ => WorkspaceChoice::Checkout,
    }
}

fn chip_width(text: &str, icons: u16, max: u16) -> u16 {
    let fixed = 2 * CHIP_PADDING + icons * (ICON + 4);
    appearance::small_action_width(text, CHIP_TEXT)
        .saturating_add(fixed)
        .min(max)
}

fn ink() -> Rgb {
    Rgb::from_hex(appearance::prose().palette.text[4])
}

fn text_style() -> peel::TextStyle {
    peel::TextStyle {
        foreground: Some(ink()),
        size: CHIP_TEXT,
        ..appearance::small_action()
    }
}

fn chip(key: Key, text: &str, name: String, chevron: bool, action: Action) -> View<Action> {
    icon_chip(key, icons::FOLDER, text, name, chevron, action, MAX_CHIP)
}

fn menu_arrow() -> (&'static [u8], u16) {
    (appearance::tinted_icon(icons::CHEVRON_DOWN, ink()), ICON)
}

fn icon_chip(
    key: Key,
    icon: &'static str,
    text: &str,
    name: String,
    chevron: bool,
    action: Action,
    max: u16,
) -> View<Action> {
    let width = chip_width(text, 1 + u16::from(chevron), max);
    button(key, text, action)
        .control_style(ControlStyle {
            text: text_style(),
            svg: Some(appearance::tinted_icon(icon, ink())),
            svg_size: Some(ICON),
            svg_spacing: 4,
            text_padding: Some((CHIP_PADDING, 0)),
            accessory: chevron.then(menu_arrow),
            radius: 4,
            accessibility_label: Some(name),
            leading: true,
            ..Default::default()
        })
        .background(strip_fill())
        .corner_radius(4)
        .hover_background(appearance::overlay(
            strip_fill(),
            Rgb::from_hex(appearance::prose().palette.text[0]),
            10,
        ))
        .width(width)
        .height(CHIP_HEIGHT)
}

fn caption(key: Key, text: &str, max: u16) -> View<Action> {
    label(key, text)
        .control_style(ControlStyle {
            text: text_style(),
            ..Default::default()
        })
        .width(chip_width(text, 0, max))
        .height(CHIP_HEIGHT)
}

fn branch_chip(chip: &branches::Chip<'_>, open: bool) -> Vec<View<Action>> {
    if !chip.menu {
        return vec![caption(BRANCH, chip.branch, MAX_CHIP)];
    }
    let count = (chip.dirty > 0).then(|| {
        let unit = if chip.dirty == 1 { "file" } else { "files" };
        format!("{} {unit}", chip.dirty)
    });
    let badge_width = count
        .as_deref()
        .map_or(0, |text| chip_width(text, 1, MAX_CHIP));
    let toggle = || Action::Placement(Event::Branch(branches::Event::Toggle));
    let name = format!("{}, {}", chip.title, chip.branch);
    let mut parts = vec![icon_chip(
        BRANCH,
        icons::GIT_BRANCH,
        chip.branch,
        name,
        count.is_none(),
        toggle(),
        MAX_CHIP.min(MAX_BRANCH - badge_width),
    )
    .expanded(open)];
    if let Some(text) = count {
        let description = format!("{text} changed on {}, {}", chip.branch, chip.title);
        parts.push(
            button(DIRTY, text, toggle())
                .control_style(ControlStyle {
                    text: peel::TextStyle {
                        foreground: Some(appearance::fruit(
                            bruhs_ui::tokens::DURIAN_300_DARK,
                            0x705009,
                        )),
                        ..text_style()
                    },
                    leading: true,
                    text_padding: Some((CHIP_PADDING, 0)),
                    accessory: Some(menu_arrow()),
                    preserve_svg_color: true,
                    accessibility_label: Some(description),
                    ..Default::default()
                })
                .expanded(open)
                .background(appearance::overlay(
                    strip_fill(),
                    appearance::fruit(bruhs_ui::tokens::DURIAN_400_DARK, 0x7f5707),
                    15,
                ))
                .corner_radius(4)
                .width(badge_width)
                .height(CHIP_HEIGHT - 6)
                .no_shrink(),
        );
    }
    parts
}

fn strip_fill() -> Rgb {
    appearance::overlay(
        appearance::theme().window,
        Rgb::from_hex(appearance::prose().palette.surface[1]),
        70,
    )
}

impl Service {
    pub(super) fn hides_context(&self, thread: &Thread) -> bool {
        self.hide_context_after_start && thread.reply.matches_message(|_| true)
    }

    fn menu(&self, choice: WorkspaceChoice) -> (View<Action>, u16) {
        let mut choices = vec![WorkspaceChoice::Checkout, WorkspaceChoice::NewWorktree];
        if self.previous.is_some() {
            choices.push(WorkspaceChoice::PreviousWorktree);
        }
        let mut height = 12;
        let items: Vec<Item> = choices
            .into_iter()
            .map(|choice| {
                let item = Item::new(row_id(choice), choice.label());
                match &self.previous {
                    Some(previous)
                        if choice == WorkspaceChoice::PreviousWorktree
                            && !previous.label.is_empty() =>
                    {
                        height += MENU_DETAIL_ROW;
                        item.detail(previous.label.as_str())
                    }
                    _ => {
                        height += MENU_ROW;
                        item
                    }
                }
            })
            .collect();
        let rows = Rows::new(items).expect("distinct workspace choices");
        let list = list_box(MENU, "Workspace", rows, |id| {
            Action::Placement(Event::Choose(choice_of(id)))
        })
        .wrap_navigation()
        .initial_selection(row_id(choice));
        let menu = column([list])
            .padding(6)
            .background(appearance::theme().surface)
            .corner_radius(8)
            .width(MENU_WIDTH)
            .height(height);
        (menu, height)
    }
}

impl Sidebar {
    pub(crate) fn placement_strip(&self, thread: &Thread) -> Option<(View<Action>, u16)> {
        let live = self.live.as_ref()?;
        let project = self.project_name(thread);
        if !Service::scoped(thread) || project.is_empty() {
            return None;
        }
        let places = &live.places;
        let place = thread.reply.place();
        let workspace = !place.has_place() && places.available();
        let branch = places.branch_chip(thread);
        let menu_open = places.menu == Some(thread.key) || places.git.open(thread.key);
        if !menu_open
            && (places.hides_context(thread)
                || (!workspace
                    && place.worktree.is_none()
                    && branch.is_none()
                    && thread.reply.matches_message(|_| true)))
        {
            return None;
        }
        let mut parts = vec![
            spacer().width(PADDING),
            chip(
                PROJECT,
                project,
                format!("Change project, {project}"),
                false,
                Action::Projects,
            )
            .enabled(self.can_choose_project()),
            spacer(),
        ];
        let choice = places.choice(thread);
        if workspace {
            let title = choice.label();
            parts.push(
                chip(
                    CHIP,
                    title,
                    format!("Where this thread runs, {title}"),
                    true,
                    Action::Placement(Event::Menu),
                )
                .expanded(places.menu == Some(thread.key))
                .enabled(!places.placing(thread.key)),
            );
            parts.push(spacer().width(4));
        }
        if place.has_place() && place.worktree.is_some() {
            parts.push(caption(PLACED, "Worktree", MAX_CHIP));
            parts.push(spacer().width(4));
        }
        if let Some(chip) = branch {
            parts.extend(branch_chip(&chip, places.git.open(thread.key)));
        }
        parts.push(spacer().width(PADDING));
        let fill = strip_fill();
        let ring = appearance::overlay(fill, Rgb(255, 255, 255), 5);
        let inner = row(parts)
            .gap(0)
            .center_items()
            .background(fill)
            .corner_radius(RADIUS - 1)
            .square_corners(false, true)
            .height(STRIP_HEIGHT - 2);
        let framed = column([inner])
            .padding(1)
            .background(ring)
            .corner_radius(RADIUS)
            .square_corners(false, true)
            .height(STRIP_HEIGHT);
        let strip = column([framed]).padding_xy(MARGIN, 0).height(STRIP_HEIGHT);
        let menu = if places.menu == Some(thread.key) {
            Some(places.menu(choice))
        } else {
            places.branch_menu(thread)
        };
        let Some((menu, height)) = menu else {
            return Some((strip, STRIP_HEIGHT));
        };
        let total = height + MENU_GAP + STRIP_HEIGHT;
        Some((
            column([
                row([spacer(), menu]).gap(0).height(height),
                spacer().height(MENU_GAP),
                strip,
            ])
            .gap(0)
            .height(total),
            total,
        ))
    }

    pub(crate) fn with_placement_strip(
        &self,
        thread: &Thread,
        draft: View<Action>,
        height: u16,
    ) -> (View<Action>, u16) {
        match self.placement_strip(thread) {
            Some((strip, extra)) => (
                column([strip, draft]).gap(0).height(height + extra),
                height + extra,
            ),
            None => (draft, height),
        }
    }

    pub(crate) fn placement_shortcut(&self, command: &str) -> Option<Action> {
        let live = self.live.as_ref()?;
        let thread = &self.threads[&self.current];
        if !live.places.available() || !Service::scoped(thread) || self.dock.page.away() {
            return None;
        }
        Some(Action::Placement(match command {
            "workspace.menu" => Event::Menu,
            _ => Event::UsePrevious,
        }))
    }

    pub(crate) fn placement_cancel(&self, focus: Key) -> Option<Action> {
        let places = &self.live.as_ref()?.places;
        let thread = &self.threads[&self.current];
        if places.git.open(thread.key) && matches!(focus, branches::MENU | BRANCH | DIRTY) {
            return Some(Action::Placement(Event::Branch(branches::Event::Dismiss)));
        }
        let open = places.menu.is_some();
        (open && matches!(focus, MENU | CHIP)).then_some(Action::Placement(Event::Dismiss))
    }
}
