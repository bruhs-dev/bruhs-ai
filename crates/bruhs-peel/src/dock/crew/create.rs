mod editor;
mod panel;
pub(super) mod plugins;
pub(super) mod vault;
use super::*;
use bruhs_models::logic::run_place::CLAUDE_EFFORTS;
use bruhs_models::{agent::DEFAULT_AGENT_MODEL, roles::ResolvedRole};
use editor::Picker;
use peel::{Rgb, RowMark};

#[derive(Clone)]
pub(crate) enum Change {
    Folder(String),
    Permission(access::Choice),
    Vault(u64, Option<bool>),
    Effort(u64),
    Expand(Option<Picker>),
    Model(u64),
    Role(u64),
    Look(Look),
    Face(BruhColor),
    Mouth(MouthColor),
}

fn change(value: Change) -> Action {
    edit(Edit::Profile(value))
}

pub(super) struct Profile {
    roles: Vec<ResolvedRole>,
    role: Option<usize>,
    pub open: Option<Picker>,
    pub effort: Option<String>,
    access: BruhAccess,
    computer: bool,
    protocol: u32,
    pub(super) grants: vault::Grants,
    plugins: plugins::Plugins,
    look: BruhLook,
    previews: Previews,
}

const STATES: [(Key, Key, BruhStatus); 5] = [
    ("crew-asleep", "crew-asleep-label", BruhStatus::Asleep),
    ("crew-working", "crew-working-label", BruhStatus::Working),
    ("crew-needs", "crew-needs-label", BruhStatus::NeedsYou),
    ("crew-paused", "crew-paused-label", BruhStatus::Paused),
    ("crew-off", "crew-off-label", BruhStatus::Off),
];

struct Previews {
    large: Arc<RowMark>,
    states: [Arc<RowMark>; 5],
}
impl Previews {
    fn new(look: &BruhLook) -> Self {
        let still = |status| face_view(look, status, 0, true);
        Self {
            large: rail::portrait(still(BruhStatus::Working), EDITOR_FACE_PX),
            states: STATES.map(|(_, _, status)| rail::portrait(still(status), STATE_PREVIEW_PX)),
        }
    }
}

pub(super) fn default_model(f: &Form) -> String {
    f.choices
        .iter()
        .find(|id| id.as_str() == DEFAULT_AGENT_MODEL)
        .or_else(|| f.choices.first())
        .cloned()
        .unwrap_or_default()
}

pub(super) fn apply(form: &mut Form, ev: Change, cx: &mut Context<Action>) -> bool {
    let fallback = default_model(form);
    let Some(create) = form.profile.as_mut() else {
        return false;
    };
    match ev {
        Change::Vault(i, on) => {
            if form.new || !create.grant(&form.id, &form.model, i, on) {
                return false;
            }
        }
        Change::Permission(choice) => {
            if form.new || !create.permission(choice, &form.model, create.protocol) {
                return false;
            }
        }
        Change::Folder(path) if form.new => form.project = path,
        Change::Folder(_) => return false,
        Change::Effort(i) if !form.new && create.open == Some(Picker::Effort) => {
            let Some(choice) = std::iter::once(None)
                .chain(CLAUDE_EFFORTS.map(Some))
                .nth(usize::try_from(i).unwrap_or(usize::MAX))
            else {
                return false;
            };
            create.effort = choice.map(str::to_owned);
            create.open = None;
            cx.focus("crew-effort");
        }
        Change::Effort(_) => return false,
        Change::Expand(next) => {
            if let Some(picker) = next.or(create.open) {
                let (button, list, _) = picker.keys();
                cx.focus(if next.is_some() { list } else { button });
            }
            create.open = next;
            return false;
        }
        Change::Model(i) if create.open == Some(Picker::Model) => {
            let Some(next) = usize::try_from(i)
                .ok()
                .and_then(|index| form.choices.get(index))
            else {
                return false;
            };
            create.open = None;
            cx.focus("crew-model");
            if next == &form.model {
                return false;
            }
            form.model.clone_from(next);
            create.effort = None;
        }
        Change::Model(_) => return false,
        Change::Role(id) if form.new && create.open == Some(Picker::Role) => {
            let index = usize::try_from(id).ok().and_then(|i| i.checked_sub(1));
            if let Some(i) = index {
                let Some(role) = create.roles.get(i) else {
                    return false;
                };
                let draft = draft_from_role(role, &fallback);
                form.fields.name = draft.name;
                form.instructions = draft.instructions;
                form.model = draft.model;
                create.effort = draft.effort;
            } else {
                form.model = fallback;
                create.effort = None;
            }
            create.role = index;
            create.open = None;
            cx.focus("crew-role");
        }
        Change::Role(_) => return false,
        option => {
            match option {
                Change::Look(v) => create.look.look = v,
                Change::Face(v) => create.look.face = v,
                Change::Mouth(v) => create.look.mouth = v,
                _ => unreachable!(),
            }
            create.previews = Previews::new(&create.look);
        }
    }
    create.reset_disabled_grants(&form.model, &form.id);
    form.dirty = true;
    true
}

impl Profile {
    pub(super) fn new(roles: Vec<ResolvedRole>) -> Self {
        Self::from_parts(roles, BruhLook::default(), None)
    }

    pub(super) fn existing(state: &BruhState, protocol: u32) -> Self {
        let mut profile = Self::from_parts(vec![], state.look.clone(), state.effort.clone());
        profile.access.clone_from(&state.access);
        profile.computer = state.computer;
        profile.protocol = protocol;
        profile.grants = vault::Grants::existing(&state.vault);
        profile
    }

    fn from_parts(roles: Vec<ResolvedRole>, look: BruhLook, effort: Option<String>) -> Self {
        Self {
            roles,
            previews: Previews::new(&look),
            look,
            open: None,
            access: BruhAccess::default(),
            computer: false,
            protocol: 0,
            grants: Default::default(),
            plugins: Default::default(),
            role: None,
            effort,
        }
    }

    pub(super) fn review(&self, f: &Form, name: String) -> Result<Review, &'static str> {
        let folder = f.project.trim();
        if !folder.is_empty() && !std::path::Path::new(folder).is_absolute() {
            return Err("Use an absolute working folder or leave it blank.");
        }
        if !f.choices.contains(&f.model) {
            return Err("Choose an available model.");
        }
        let draft = BruhDraft {
            name,
            instructions: f.instructions.trim().to_owned(),
            model: f.model.clone(),
            effort: self.effort.clone(),
        };
        let path = (!folder.is_empty()).then(|| folder.to_owned());
        let mut description = format!(
            "{}\n{}\n{}",
            draft.name,
            draft.model,
            path.as_deref().unwrap_or("Private folder")
        );
        if let Some(effort) = &draft.effort {
            description.push_str("\nEffort · ");
            description.push_str(effort);
        }
        description.push_str("\nAccess · ");
        description.push_str(BruhAccess::default().level.label());
        description.push_str("\n\nJob\n");
        description.push_str(&draft.instructions);
        Ok(Review::new(
            "Create bruh",
            description,
            create_command(f.id.clone(), &draft, self.look.clone(), path),
        ))
    }
}

fn surface() -> Rgb {
    Rgb::from_hex(appearance::prose().palette.surface[2])
}

fn caption(key: Key, text: impl Into<String>) -> View<Action> {
    label(key, text.into())
        .height(18)
        .control_style(ControlStyle {
            text: appearance::theme().secondary,
            ..Default::default()
        })
}

fn swatch(key: Key, title: String, rgb: u32, selected: bool, option: Change) -> View<Action> {
    let theme = appearance::theme();
    let color = Rgb::from_hex(rgb);
    button(key, "", change(option))
        .toggled(selected)
        .width(32)
        .height(32)
        .background(color)
        .corner_radius(16)
        .control_style(ControlStyle {
            accessibility_label: Some(title),
            border: if selected {
                theme.heading.foreground
            } else {
                Some(appearance::card_ring(theme.window))
            },
            radius: 16,
            ..Default::default()
        })
}

fn face(key: Key, name: &str, mark: Arc<RowMark>, size: u16) -> View<Action> {
    label(key, name)
        .width(size)
        .height(size)
        .control_style(ControlStyle {
            row_mark: Some(mark),
            ..Default::default()
        })
}
impl Profile {
    fn face_editor(&self, compact: bool) -> View<Action> {
        let appearance = appearance::controls();
        let looks = ["crew-look-left", "crew-look-front", "crew-look-right"];
        let choices = std::array::from_fn::<_, 3, _>(|i| {
            let option = Look::ALL[i];
            (
                looks[i],
                option.label(),
                change(Change::Look(option)),
                option == self.look.look,
            )
        });
        let selector = appearance
            .segmented("crew-looks", appearance::theme().surface, choices)
            .height(32);
        let colors = [
            "crew-color-0",
            "crew-color-1",
            "crew-color-2",
            "crew-color-3",
            "crew-color-4",
            "crew-color-5",
            "crew-color-6",
        ];
        let mouths = [
            "crew-mouth-0",
            "crew-mouth-1",
            "crew-mouth-2",
            "crew-mouth-3",
            "crew-mouth-4",
        ];
        let faces = row(colors.into_iter().zip(BruhColor::ALL).map(|(key, c)| {
            swatch(
                key,
                format!("Face colour, {}", c.label()),
                c.rgb(),
                self.look.face == c,
                Change::Face(c),
            )
        }))
        .gap(if compact { 4 } else { 8 })
        .height(32);
        let lips = row(mouths.into_iter().zip(MouthColor::ALL).map(|(key, c)| {
            swatch(
                key,
                format!("Mouth colour, {}", c.label()),
                c.rgb(),
                self.look.mouth == c,
                Change::Mouth(c),
            )
        }))
        .gap(8)
        .height(32);
        let states =
            row(STATES
                .into_iter()
                .zip(&self.previews.states)
                .map(|((key, id, state), mark)| {
                    column([
                        row([
                            spacer(),
                            face(key, state.label(), mark.clone(), 32),
                            spacer(),
                        ])
                        .gap(0)
                        .height(32),
                        caption(id, state.label()).control_style(ControlStyle {
                            centered: true,
                            text: peel::TextStyle {
                                size: 11,
                                ..appearance::theme().secondary
                            },
                            ..Default::default()
                        }),
                    ])
                    .gap(4)
                }))
            .gap(2)
            .height(54);
        let states = if compact {
            states
        } else {
            row([states.width(298), spacer()]).gap(0).height(54)
        };
        let fields = column([
            caption("crew-look-label", "Look"),
            selector,
            caption("crew-colour-label", "Face colour"),
            faces,
            caption("crew-mouth-label", "Mouth colour"),
            lips,
            states,
        ])
        .gap(8)
        .height(252);
        let portrait = face(
            "crew-portrait",
            "Working preview",
            self.previews.large.clone(),
            96,
        );
        if compact {
            column([row([spacer(), portrait, spacer()]).height(96), fields])
                .gap(8)
                .height(356)
        } else {
            row([column([portrait, spacer()]).width(96), fields])
                .gap(16)
                .height(252)
        }
    }
    pub(super) fn dialog(&self, crew: &Crew, f: &Form, bounds: Rect) -> Dialog<Action> {
        let theme = appearance::theme();
        let width = (bounds.width - 48.).clamp(0., 672.);
        let submit = edit(Edit::Review(Intent::Save));
        let field = || ControlStyle {
            fill: Some(appearance::surface_ring(surface(), 5)),
            ..appearance::outline(&theme, surface())
        };
        let title = "New bruh";
        let mut fields = vec![
            caption("crew-label", "Name"),
            peel::input("crew-name", "", &f.fields.name, |s| edit(Edit::Name(s)))
                .on_submit(submit.clone())
                .height(32)
                .control_style(ControlStyle {
                    accessibility_label: Some("Name".into()),
                    ..field()
                }),
            caption("crew-job-label", "Job"),
            peel::editor(
                "crew-job",
                "What this bruh does",
                crew.rev,
                &f.instructions,
                |s| edit(Edit::Instructions(s)),
            )
            .height(55)
            .control_style(ControlStyle {
                accessibility_label: Some("Job".into()),
                text_padding: Some((10, 8)),
                ..field()
            }),
        ];
        fields.extend([
            caption("crew-folder-label", "Working folder"),
            peel::input("crew-folder", "Optional", &f.project, |s| {
                change(Change::Folder(s))
            })
            .height(32)
            .on_submit(submit.clone())
            .control_style(ControlStyle {
                accessibility_label: Some("Working folder".into()),
                ..field()
            }),
        ]);
        if f.project.trim().is_empty() {
            fields.push(caption("crew-project", "Bruhs makes a private folder."));
        }
        fields.push(caption("crew-role-label", "Start from role"));
        fields.push(self.picker(Picker::Role, f));
        fields.push(self.picker(Picker::Model, f));
        fields.push(caption("crew-face-label", "Face"));
        fields.push(self.face_editor(width < 460.));
        let body = column(fields).gap(9).padding_xy(16, 8);
        let error = crew
            .dialog_error
            .as_deref()
            .map(|e| caption("crew-dialog-error", e).height(26));
        let height = (bounds.height - 24.).clamp(
            0.,
            body.natural_height() + 100. + if error.is_some() { 26. } else { 0. },
        );
        let mut parts = vec![
            row([
                heading("crew-title", title),
                spacer(),
                button("crew-create-close", "×", edit(Edit::Cancel))
                    .control_style(ControlStyle {
                        centered: true,
                        text: theme.secondary,
                        ..Default::default()
                    })
                    .accessibility("Close")
                    .height(28)
                    .width(28),
            ])
            .height(40)
            .padding_xy(16, 0)
            .center_items(),
            body.scroll_y_fit("crew-create-scroll").scroll_label(title),
        ];
        parts.extend(error);
        parts.push(
            row([
                spacer(),
                button("crew-cancel", "Cancel", edit(Edit::Cancel))
                    .width(82)
                    .height(32),
                button("crew-review", "Review", submit)
                    .enabled(!f.choices.is_empty())
                    .width(94)
                    .height(32)
                    .background(theme.selection)
                    .corner_radius(8),
            ])
            .padding_xy(16, 0)
            .center_items()
            .gap(8)
            .height(54),
        );
        Dialog {
            bounds: Rect {
                x: (bounds.width - width) * 0.5,
                y: (bounds.height - height) * 0.5,
                width,
                height,
            },
            body: column(parts).gap(0).background(surface()).corner_radius(18),
            dismiss: edit(Edit::Cancel),
        }
    }
}
