use super::*;
use bruhs_ui::controls::ButtonStyle::{Ghost, Primary};

pub(super) fn view(
    draft: &Draft,
    rule: &Keybinding,
    valid: bool,
    message: &str,
    width: f64,
) -> View<Action> {
    let controls = appearance::controls();
    let style = section_cards();
    let fill = style.fill;
    let title = command_label(&rule.command);
    let more = controls.small_icon(
        "keyboard-customize",
        "More shortcut options",
        appearance::icon(icons::ELLIPSIS, "").bytes,
        change(Edit::Customize),
        Ghost,
        fill,
    );
    let original = match caps(&rule.key) {
        Some((values, _)) if width >= 360. => {
            let parts = values
                .iter()
                .enumerate()
                .map(|(i, cap)| controls.keycap(menu_key("keyboard-original-", i), cap));
            row(parts).gap(4).height(24).width(
                values
                    .iter()
                    .map(|s| bruhs_ui::controls::Controls::keycap_width(s) + 4)
                    .sum::<u16>()
                    - 4,
            )
        }
        _ => label("keyboard-original", display(&rule.key))
            .height(22)
            .width(116),
    };
    let header = row([label("keyboard-title", title).height(22), original, more])
        .gap(10)
        .padding_xy(12, 4)
        .height(44)
        .center_items();
    let divider = spacer().height(1).background(style.divider);
    let shortcut = key_text(&draft.key).unwrap_or_else(|| UNSET.into());
    let prompt = if draft.recording {
        "Press shortcut… Esc cancels"
    } else {
        &shortcut
    };
    let record = controls
        .small_button(RECORD, prompt, None, change(Edit::Record), Ghost, fill)
        .accessibility(if draft.recording {
            prompt.to_owned()
        } else {
            format!("Record shortcut, {}", display(&draft.key))
        });
    let cancel = change(Edit::Cancel);
    let condition = input(
        "keyboard-when",
        "Condition (optional)",
        &draft.when,
        |text| change(Edit::When(text)),
    )
    .on_submit(change(Edit::Save))
    .on_cancel(cancel.clone())
    .height(28)
    .control_style(ControlStyle {
        text: TextStyle {
            size: 12,
            ..appearance::theme().body
        },
        text_padding: Some((7, 6)),
        ..appearance::field_style(false, Some(fill))
    });
    let builder = controls
        .small_button(BUILDER, "When", None, change(Edit::Builder), Ghost, fill)
        .accessibility("Edit shortcut conditions");
    let commit = if valid {
        controls.small_button(
            "keyboard-save",
            "Save",
            None,
            change(Edit::Save),
            Primary,
            fill,
        )
    } else {
        controls.small_button_disabled("keyboard-save", "Save", change(Edit::Save), Primary, fill)
    };
    let close = controls.small_button("keyboard-cancel", "Cancel", None, cancel, Ghost, fill);
    let mut rows = Vec::new();
    if width < 640. {
        rows.push(row([record, spacer()]).height(28));
        rows.push(row([builder, condition, commit, close]).gap(8).height(28));
    } else {
        rows.push(
            row([record, builder, condition, commit, close])
                .gap(5)
                .height(28),
        );
    }
    if !draft.recording && message != ALWAYS_HELP {
        rows.push(
            label("keyboard-feedback", message)
                .height(38)
                .control_style(ControlStyle {
                    wrap_label: true,
                    text: appearance::theme().secondary,
                    ..Default::default()
                }),
        );
    }
    let height = u16::try_from(rows.len()).expect("compact editor rows") * 36 + 10;
    let editor = column(rows).gap(8).padding_xy(12, 8).height(height);
    let card = column([header, divider, editor])
        .gap(0)
        .height(height + 45)
        .background(fill)
        .corner_radius(style.radius - 1);
    let section = GROUP_TITLES[command_group(&rule.command)];
    let section = label("keyboard-section", section)
        .padding_xy(14, 0)
        .height(20);
    column([
        section,
        column([card])
            .padding(1)
            .height(height + 47)
            .background(style.ring)
            .corner_radius(style.radius),
    ])
    .gap(6)
}
