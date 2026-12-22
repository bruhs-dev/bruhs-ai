use super::*;

pub(super) const SPEND: [Key; 3] = [
    "life-spend-merchant",
    "life-spend-amount",
    "life-spend-category",
];
const PEER_INPUTS: [Key; 3] = ["life-peer-first", "life-peer-second", "life-peer-third"];
const CAPTIONS: [Key; 3] = ["life-label-first", "life-label-second", "life-label-third"];
const PEER_CAPTIONS: [Key; 3] = [
    "life-peer-label-first",
    "life-peer-label-second",
    "life-peer-label-third",
];

impl Life {
    pub(super) fn finance_cards(&self, writable: bool) -> View<Action> {
        row([Kind::Spend, Kind::Account].map(|kind| {
            let primary = kind == self.ledger_kind();
            let heading = label(
                if primary {
                    "life-ledger-title"
                } else {
                    "life-peer-title"
                },
                kind.form().title,
            )
            .control_style(ControlStyle {
                text: appearance::small_action(),
                ..Default::default()
            })
            .height(18);
            let mut contents = vec![heading];
            if writable {
                contents.push(self.card_form(kind));
            }
            contents.push(if primary {
                self.list(writable)
            } else {
                self.peer_list(kind, writable)
            });
            overview::card(column(contents).gap(8).padding(12))
        }))
        .gap(12)
    }

    fn peer_list(&self, kind: Kind, writable: bool) -> View<Action> {
        if self.peer.records.is_empty() {
            return spacer();
        }
        let mut list = list_box(
            "life-peer-records",
            kind.form().title,
            self.peer.rows.clone(),
            |id| edit(Command::PeerSelect(id)),
        )
        .without_default_selection();
        if writable {
            let binding = self.binding.clone();
            list =
                list.on_context_menu(move |id, key| edit(Command::Row(binding.clone(), id, key)));
        }
        list
    }

    fn card_form(&self, kind: Kind) -> View<Action> {
        let form = kind.form();
        let values = self.drafts.get(&kind);
        let primary = kind == self.ledger_kind();
        let captions = if primary { CAPTIONS } else { PEER_CAPTIONS };
        let (inputs, submit_key) = if !primary {
            (PEER_INPUTS, "life-peer-save")
        } else if self.kind == Kind::Csv {
            (SPEND, "life-spend-save")
        } else {
            (INPUTS, "life-save")
        };
        let changes: [fn(String) -> Action; 3] = if primary && self.kind == Kind::Csv {
            [
                |v| edit(Command::CardField(Kind::Spend, 0, v)),
                |v| edit(Command::CardField(Kind::Spend, 1, v)),
                |v| edit(Command::CardField(Kind::Spend, 2, v)),
            ]
        } else if primary {
            [
                |v| edit(Command::Field(0, v)),
                |v| edit(Command::Field(1, v)),
                |v| edit(Command::Field(2, v)),
            ]
        } else {
            [
                |v| edit(Command::PeerField(0, v)),
                |v| edit(Command::PeerField(1, v)),
                |v| edit(Command::PeerField(2, v)),
            ]
        };
        let save = if primary {
            Command::Save(self.binding.clone(), Change::Add(kind))
        } else {
            Command::PeerSave(self.binding.clone())
        };
        let field = |i: usize| {
            let words = &form.fields[i];
            let value = values.and_then(|v| v.get(i)).map_or("", String::as_str);
            let submit = if i + 1 < form.fields.len() {
                Command::Focus(inputs[i + 1])
            } else {
                save.clone()
            };
            column([
                label(captions[i], words.caption.unwrap_or(words.label))
                    .height(18)
                    .control_style(ControlStyle {
                        text: appearance::small_action(),
                        ..Default::default()
                    }),
                input(inputs[i], words.placeholder, value, changes[i])
                    .control_style(ControlStyle {
                        accessibility_label: Some(words.label.into()),
                        ..Default::default()
                    })
                    .on_submit(edit(submit))
                    .height(36),
            ])
            .gap(4)
            .height(58)
        };
        let add = button(submit_key, form.submit, edit(save.clone()))
            .button_binding(&self.binding)
            .height(36);
        if kind == Kind::Spend {
            column([
                row([field(0), field(1)]).height(58).gap(8),
                field(2),
                row([add.width(96), spacer()]).height(36),
            ])
            .height(168)
            .gap(8)
        } else {
            row([
                field(0),
                field(1),
                column([spacer().height(22), add]).gap(0).width(56),
            ])
            .gap(8)
            .height(58)
        }
    }
}
