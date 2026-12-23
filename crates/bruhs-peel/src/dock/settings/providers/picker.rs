use super::*;
use bruhs_models::num::ToIntSaturating;

pub(super) const KEY: Key = "provider-picker";
const SELECT_HEIGHT: u16 = 32;

impl Runtimes {
    pub(in crate::dock::settings) fn focus_selected(&self, cx: &mut Context<Action>) {
        cx.focus_first_available(vec![select_key(self.selected), KEY]);
    }

    /// Narrow windows name the runtime in a menu above its settings.
    pub(super) fn compact_body(
        &self,
        items: [View<Action>; RUNTIMES.len()],
        detail: View<Action>,
        (fill, rule): (Rgb, Rgb),
    ) -> (View<Action>, u16) {
        let prose = appearance::prose();
        let ink = if appearance::theme().dark {
            Rgb(255, 255, 255)
        } else {
            Rgb(0, 0, 0)
        };
        let field = bruhs_ui::controls::overlay(fill, ink, 5);
        let name = self.selected.label();
        let caption = self
            .state(self.selected)
            .map_or_else(|| name.to_owned(), |state| format!("{name} ({})", state.label()));
        let select = button(KEY, &caption, change(Change::Pick)).control_style(ControlStyle {
            text: TextStyle {
                font: prose.code,
                size: 14,
                foreground: Some(Rgb::from_hex(prose.palette.text[0])),
                ..prose.body
            },
            leading: true,
            text_padding: Some((10, 0)),
            accessory: Some((
                voice::tinted(
                    icons::CHEVRON_DOWN,
                    Rgb::from_hex(prose.palette.text[3]),
                ),
                16,
            )),
            accessibility_label: Some(format!("Provider, {caption}")),
            ..Default::default()
        });
        let select = column([select.background(field).corner_radius(7)])
            .gap(0)
            .padding(1)
            .background(bruhs_ui::controls::overlay(field, ink, 10))
            .corner_radius(8)
            .height(SELECT_HEIGHT);
        let mut list = vec![select];
        let mut height = SELECT_HEIGHT;
        if self.picking {
            let count = u16::try_from(RUNTIMES.len()).unwrap_or(u16::MAX);
            let rows = count * ITEM_HEIGHT + (count - 1) * ITEM_GAP;
            list.push(column(items).gap(ITEM_GAP).height(rows));
            height += INSET + rows;
        }
        let list = column(list)
            .gap(INSET)
            .padding(INSET)
            .height(height + 2 * INSET);
        let settings = detail
            .natural_height()
            .ceil()
            .to_u16_saturating()
            .saturating_add(DETAIL_INSET)
            .max(DETAIL_HEIGHT);
        (
            column([
                list,
                spacer().height(1).background(rule),
                detail.height(settings),
            ])
            .gap(0),
            height + 2 * INSET + 1 + settings,
        )
    }
}
