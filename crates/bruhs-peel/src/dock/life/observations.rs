use super::*;
use bruhs_models::{LifeInsight, LifeInsightDomain};
use peel::RowCommand;

pub(super) const LIST: Key = "life-observations";
pub(super) const DISMISS: Key = "life-observation-dismiss";
pub(super) const HEIGHT: u16 = 134;

#[derive(Default)]
pub(super) struct Observations {
    first: u64,
    items: Arc<[LifeInsight]>,
    pub(super) rows: Rows,
}

impl Observations {
    pub(super) fn new(first: u64, insights: Vec<LifeInsight>) -> Self {
        let items: Arc<[_]> = insights.into();
        let domains = items.clone();
        let rows = Rows::new((first..).zip(items.iter()).map(|(id, insight)| {
            let command = RowCommand {
                key: DISMISS,
                label: format!("Dismiss observation, {}", insight.title).into(),
            };
            Item::new(id, insight.title.as_str())
                .detail(insight.suggestion.as_str())
                .footer_lead(format!("Evidence: {}", insight.evidence))
                .footer(insight.disclaimer.as_str(), None)
                .context_menu([command.clone()])
                .cell_commands([command])
        }))
        .expect("unique observation rows")
        .with_cells(HEIGHT, move |item, theme| {
            let index = usize::try_from(item.id - first).expect("observation index");
            cell(item, theme, domains[index].domain)
        });
        Self { first, items, rows }
    }

    pub(super) fn get(&self, id: u64) -> Option<&LifeInsight> {
        self.items
            .get(usize::try_from(id.checked_sub(self.first)?).ok()?)
    }
}

fn cell(item: &Item, theme: peel::Theme, domain: LifeInsightDomain) -> View<()> {
    let (dark, light) = match domain {
        LifeInsightDomain::Finance => (0xf0c450, 0x81580a),
        LifeInsightDomain::Health => (0x7fcc6e, 0x245521),
        LifeInsightDomain::Productivity => (0x6faeed, 0x265fa5),
    };
    let title = label("observation-title", item.label.as_ref()).control_style(ControlStyle {
        text: peel::TextStyle {
            size: 12,
            foreground: Some(peel::Rgb::from_hex(if theme.dark { dark } else { light })),
            ..theme.body
        },
        truncate_tail: true,
        ..Default::default()
    });
    let close = label(DISMISS, "×")
        .control_style(ControlStyle {
            text: theme.body,
            centered: true,
            ..Default::default()
        })
        .width(28)
        .height(28);
    let line = |key, value: &str, style| {
        label(key, value).control_style(ControlStyle {
            text: peel::TextStyle { size: 12, ..style },
            wrap_label: true,
            ..Default::default()
        })
    };
    column([
        row([title, close]).gap(8).height(28),
        line(
            "observation-suggestion",
            item.detail.as_deref().unwrap_or_default(),
            theme.body,
        )
        .height(16),
        line(
            "observation-evidence",
            item.footer_lead.as_deref().unwrap_or_default(),
            theme.secondary,
        )
        .height(32),
        line(
            "observation-disclaimer",
            item.footer.as_deref().unwrap_or_default(),
            theme.secondary,
        )
        .height(32),
    ])
    .gap(3)
    .padding_xy(12, 8)
    .background(theme.window)
    .corner_radius(4)
}
