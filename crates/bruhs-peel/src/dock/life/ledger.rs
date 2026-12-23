use super::*;
use peel::RowCommand;

pub(super) const DELETE: Key = "life-delete-record";

impl Life {
    pub(super) fn ledger(&self) -> bool {
        cfg!(target_os = "macos")
            && self.panel == Panel::Entries
            && matches!(self.kind, Kind::Account | Kind::Spend | Kind::Csv)
    }

    pub(super) fn deletion(&self, id: u64) -> Option<Operation> {
        let index = usize::try_from(id.checked_sub(self.first)?).ok()?;
        let record = self
            .records
            .get(index)
            .or_else(|| self.peer.records.get(self.peer_index(id)?))?;
        let op = record.operation.as_ref()?;
        match op {
            Operation::DeleteTransaction(_) | Operation::DeleteAccount(_) => Some(op.clone()),
            _ => None,
        }
    }

    pub(super) fn restore_record(&mut self, operation: Operation) {
        if let Some(id) = (self.first..)
            .zip(&self.records)
            .find_map(|(id, record)| (record.operation.as_ref() == Some(&operation)).then_some(id))
        {
            self.select(id);
        }
    }
}

pub(super) fn item(row: Item, record: &Record, writable: bool) -> Item {
    let (category, amount) = record
        .detail
        .rsplit_once(": ")
        .unwrap_or((&record.detail, ""));
    let row = row.detail(category).trailing(amount);
    if !writable {
        return row;
    }
    let label = match record.operation {
        Some(Operation::DeleteTransaction(_)) => "Delete transaction",
        Some(Operation::DeleteAccount(_)) => "Delete account",
        _ => return row,
    };
    row.cell_commands([RowCommand {
        key: DELETE,
        label: format!("{label}, {}, {amount}", record.title).into(),
    }])
}

pub(super) fn cell(item: &Item, theme: peel::Theme) -> View<()> {
    let line = |key, value: &str, text| {
        label(key, value).control_style(ControlStyle {
            text,
            truncate_tail: true,
            ..Default::default()
        })
    };
    let description = column([
        line("ledger-name", &item.label, theme.body).height(19),
        line(
            "ledger-category",
            item.detail.as_deref().unwrap_or_default(),
            theme.secondary,
        )
        .height(17),
    ])
    .height(38)
    .gap(2);
    let amount = item.trailing.as_deref().unwrap_or_default();
    let width = u16::try_from(amount.chars().count())
        .unwrap_or(24)
        .clamp(8, 24)
        * 8
        + 8;
    let mut parts = vec![
        description,
        line("ledger-amount", amount, theme.body)
            .width(width)
            .height(22),
    ];
    if item.cell_commands.is_some() {
        parts.push(
            label(DELETE, "×")
                .control_style(ControlStyle {
                    text: theme.secondary,
                    centered: true,
                    ..Default::default()
                })
                .width(28)
                .height(28),
        );
    }
    row(parts).padding_xy(10, 4).gap(6).center_items()
}

#[derive(Default)]
pub(super) struct Peer {
    pub(super) records: Vec<Record>,
    pub(super) rows: Rows,
}

impl Life {
    pub(super) fn ledger_kind(&self) -> Kind {
        if self.kind == Kind::Csv {
            Kind::Spend
        } else {
            self.kind
        }
    }

    pub(super) fn peer_kind(&self) -> Option<Kind> {
        if !cfg!(target_os = "macos") || self.panel != Panel::Entries {
            return None;
        }
        match self.ledger_kind() {
            Kind::Account => Some(Kind::Spend),
            Kind::Spend => Some(Kind::Account),
            _ => None,
        }
    }

    fn peer_start(&self) -> u64 {
        self.first + u64::try_from(self.records.len()).expect("ledger size")
    }

    pub(super) fn peer_index(&self, id: u64) -> Option<usize> {
        let index = usize::try_from(id.checked_sub(self.peer_start())?).ok()?;
        (index < self.peer.records.len()).then_some(index)
    }

    pub(super) fn peer_ledger(&self, data: &LifeContext, now: i64, writable: bool) -> Peer {
        let Some(kind) = self.peer_kind() else {
            return Peer::default();
        };
        let records = finance::records(data, kind, now);
        let rows = Rows::new(
            (self.peer_start()..)
                .zip(&records)
                .map(|(id, record)| item(Item::new(id, record.title.as_str()), record, writable)),
        )
        .expect("unique companion ledger rows")
        .with_cells(52, cell);
        Peer { records, rows }
    }
}
