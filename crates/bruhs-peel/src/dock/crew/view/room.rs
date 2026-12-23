use super::*;
use bruhs_models::num::ToIntSaturating;
use bruhs_ui::controls::ButtonStyle;
use peel::{Rgb, TextStyle};

pub(super) fn members(rows: Rows, snapshot: Arc<ReactiveSnapshot>) -> Rows {
    rows.with_cells(32, move |item, theme| {
        let member = &snapshot.bruhs[usize::try_from(item.id).expect("room member index")];
        let face = face_view(&member.look, member.status, 0, true);
        row([
            label("crew-room-mark", "")
                .width(20)
                .height(20)
                .control_style(ControlStyle {
                    row_mark: Some(rail::portrait(face, RAIL_FACE_PX)),
                    svg_size: Some(20),
                    ..Default::default()
                }),
            label("crew-room-member", item.label.as_ref())
                .height(18)
                .control_style(ControlStyle {
                    text: TextStyle {
                        size: 13,
                        ..theme.body
                    },
                    ..Default::default()
                }),
        ])
        .gap(6)
        .padding_xy(4, 0)
        .center_items()
    })
    .with_plain_checks()
    .with_tooltips()
}

fn option(item: &Item, theme: peel::Theme) -> View<()> {
    let chosen = item.trailing.is_some();
    let text = TextStyle {
        size: 13,
        foreground: Some(Rgb::from_hex(
            appearance::prose().palette.text[if chosen { 0 } else { 2 }],
        )),
        ..theme.body
    };
    let mut parts = vec![label("crew-room-option", item.label.as_ref())
        .height(18)
        .control_style(ControlStyle {
            text,
            ..Default::default()
        })];
    if chosen {
        parts.push(
            label("crew-room-check", "")
                .width(12)
                .height(12)
                .control_style(ControlStyle {
                    text,
                    svg: Some(appearance::icon(icons::CHECK, "").bytes),
                    svg_size: Some(12),
                    ..Default::default()
                }),
        );
    }
    row(parts).padding_xy(8, 0).gap(8).center_items()
}

fn lead_list(form: &Form, first: u64, choices: &[(String, String)]) -> View<Action> {
    let active = form.fields.lead.as_deref().unwrap_or_default();
    let mut selected = first;
    let rows = Rows::new((first..).zip(choices).map(|(id, (agent, name))| {
        if agent == active {
            selected = id;
        }
        Item::new(id, name.as_str()).trailing(if agent == active { "Selected" } else { "" })
    }))
    .expect("distinct lead choices")
    .with_cells(30, option)
    .with_full_width_cells()
    .with_selection(peel::SelectionStyle {
        fill: bruhs_ui::controls::overlay(
            appearance::controls().modal_surface(),
            Rgb::from_hex(appearance::prose().palette.accent[4]),
            if appearance::theme().dark { 24 } else { 18 },
        ),
        radius: 8,
    })
    .with_tooltips();
    list_box("crew-leads", ROOM_LEAD, rows, |id| {
        edit(Edit::ChooseLead(id))
    })
    .initial_selection(selected)
}

fn lead_dialog(
    form: &Form,
    first: u64,
    choices: &[(String, String)],
    bounds: Rect,
) -> Dialog<Action> {
    let width = (bounds.width - 24.).clamp(0., 420.);
    let height = (bounds.height - 24.).clamp(0., 386.);
    let cancel = edit(Edit::Cancel);
    let list = lead_list(form, first, choices);
    Dialog {
        bounds: Rect {
            x: (bounds.width - width) * 0.5,
            y: (bounds.height - height) * 0.5,
            width,
            height,
        },
        body: column([
            heading("crew-title", ROOM_LEAD).height(26),
            list,
            row([
                spacer(),
                button("crew-cancel", "Cancel", cancel.clone()).width(102),
            ])
            .height(34),
        ])
        .padding(16)
        .gap(8)
        .background(appearance::theme().surface)
        .corner_radius(14),
        dismiss: cancel,
    }
}

fn header(title: &'static str) -> View<Action> {
    let theme = appearance::theme();
    row([
        heading("crew-title", title)
            .height(28)
            .control_style(ControlStyle {
                text: TextStyle {
                    font: appearance::medium(),
                    size: 16,
                    ..theme.body
                },
                ..Default::default()
            }),
        button("crew-room-close", "×", edit(Edit::Cancel))
            .control_style(ControlStyle {
                centered: true,
                text: TextStyle {
                    size: 16,
                    ..theme.secondary
                },
                ..Default::default()
            })
            .accessibility("Close")
            .width(28),
    ])
    .height(28)
}

fn caption(key: Key, name: &'static str) -> View<Action> {
    label(key, name)
        .control_style(ControlStyle {
            text: TextStyle {
                font: appearance::medium(),
                size: 12,
                ..appearance::theme().body
            },
            ..Default::default()
        })
        .height(20)
}

fn toggle(name: &str, expanded: bool, saving: bool) -> View<Action> {
    let surface = appearance::controls().modal_surface();
    let field = appearance::field_style(false, Some(surface));
    let trigger = button("crew-lead", name, edit(Edit::Lead))
        .control_style(ControlStyle {
            text: field.text,
            leading: true,
            text_padding: Some((10, 0)),
            trailing_caption: Some(("⌄".into(), appearance::theme().secondary)),
            accessibility_label: Some(format!("{ROOM_LEAD}, {name}")),
            ..Default::default()
        })
        .enabled(!saving)
        .expanded(expanded);
    column([trigger
        .background(field.fill.unwrap_or(surface))
        .corner_radius(7)])
    .padding(1)
    .background(
        field
            .border
            .unwrap_or_else(|| appearance::card_ring(surface)),
    )
    .corner_radius(8)
    .height(32)
}

fn lead_field(form: &Form, name: &str, saving: bool) -> View<Action> {
    let field = column([
        caption("crew-lead-label", ROOM_LEAD),
        toggle(name, form.leads.is_some(), saving),
    ])
    .gap(8)
    .height(60);
    let Some(leads) = &form.leads else {
        return field;
    };
    let rows = u16::try_from(leads.choices.len().min(6)).expect("capped options");
    let list_height = rows * 32 + 10;
    let list = lead_list(form, leads.first, &leads.choices);
    let surface = appearance::controls().modal_surface();
    let frame = column([column([list])
        .padding(4)
        .background(surface)
        .corner_radius(10)])
    .padding(1)
    .background(appearance::card_ring(surface))
    .corner_radius(11)
    .height(list_height);
    column([field, frame]).gap(4).height(64 + list_height)
}

impl Crew {
    fn room_actions(&self, form: &Form) -> View<Action> {
        let controls = appearance::controls();
        let button = |key, title: &str, intent, variant| {
            controls.small_button(
                key,
                title,
                None,
                edit(intent),
                variant,
                controls.modal_surface(),
            )
        };
        let mut actions = Vec::new();
        if !form.new {
            actions.push(
                button(
                    "crew-delete-room",
                    DELETE_ROOM,
                    Edit::Review(Intent::DeleteRoom),
                    ButtonStyle::Ghost,
                )
                .enabled(!self.saving && self.deletable().is_some()),
            );
        }
        actions.extend([
            spacer(),
            button("crew-cancel", "Cancel", Edit::Cancel, ButtonStyle::Ghost).enabled(!self.saving),
            button(
                "crew-save-room",
                if self.saving {
                    "Saving…"
                } else if form.new {
                    CREATE_ROOM
                } else {
                    SAVE_ROOM
                },
                Edit::SubmitRoom(self.rev),
                ButtonStyle::Primary,
            )
            .enabled(!self.saving),
        ]);
        row(actions).height(28).gap(6)
    }

    pub(super) fn room_dialog(&self, form: &Form, bounds: Rect) -> Dialog<Action> {
        let controls = appearance::controls();
        let width = (bounds.width - 24.).clamp(0., 576.);
        let available = (bounds.height - 24.).max(0.);
        let title = if form.new { NEW_ROOM } else { ROOM_SETTINGS };
        let lead = form.fields.lead.as_ref().map_or_else(
            || NO_LEAD.to_string(),
            |id| author_name(id, &self.snapshot.bruhs),
        );
        let name = peel::input("crew-name", "Name", &form.fields.name, |s| {
            edit(Edit::Name(s))
        })
        .control_style(appearance::field_style(
            false,
            Some(controls.modal_surface()),
        ))
        .enabled(!self.saving)
        .on_submit(edit(Edit::SubmitRoom(self.rev)))
        .height(32);
        let mut fields = vec![
            column([caption("crew-label", "Name"), name])
                .gap(8)
                .height(60),
            column([
                caption("crew-members-label", ROOM_MEMBERS),
                self.room_members(form)
                    .on_submit(edit(Edit::SubmitRoom(self.rev)))
                    .flex_basis(34),
            ])
            .gap(0),
            lead_field(form, &lead, self.saving),
        ];
        if let Some(error) = &self.dialog_error {
            fields.push(note("crew-dialog-error", error).height(42));
        }
        let compact = available < 470.;
        let fields = column(fields).gap(if compact { 8 } else { 12 });
        let mut body = column([header(title), fields, self.room_actions(form)])
            .padding_xy(15, if available < 360. { 7 } else { 11 })
            .gap(if compact { 12 } else { 24 });
        let minimum = body.natural_height() + 2.;
        if minimum > available {
            if let Some(leads) = &form.leads {
                return lead_dialog(form, leads.first, &leads.choices, bounds);
            }
            body = body.scroll_y_fit("crew-room-scroll").scroll_label(title);
        }
        let count = u16::try_from(self.snapshot.bruhs.len()).unwrap_or(u16::MAX);
        let members = count
            .saturating_mul(34)
            .min((bounds.height * 0.30).to_u16_saturating());
        let height = (minimum + f64::from(members.saturating_sub(34))).min(available);
        Dialog {
            bounds: Rect {
                x: (bounds.width - width) * 0.5,
                y: (bounds.height - height) * 0.5,
                width,
                height,
            },
            body: controls.modal_panel(body, None),
            dismiss: edit(Edit::Cancel),
        }
    }
}
