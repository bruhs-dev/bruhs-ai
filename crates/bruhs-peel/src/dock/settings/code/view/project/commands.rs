use super::*;
use bruhs_models::num::ToIntSaturating;

pub(super) fn direct(
    app: &Sidebar,
    d: &Detail,
    s: &Style,
    width: f64,
    enabled: bool,
) -> Vec<(View<Action>, u16)> {
    let narrow = width < 624.;
    let available = width.to_u16_saturating().saturating_sub(2 * ROW_INSET + 2);
    let limit = if narrow {
        available
    } else {
        available.saturating_sub(184 + GAP)
    };
    d.all()
        .enumerate()
        .map(|(index, script)| {
            let keys = d.keys(index).expect("bound command row");
            let id = d.first + index as u64;
            let local = index < d.local().len();
            let description = if local {
                script.command.clone()
            } else {
                format!("Environment action: {}", script.command)
            };
            let button = |key, title: &str, icon: Option<&str>, event, active| {
                let w = Controls::small_width(title, icon.is_some());
                let icon = icon.map(|path| appearance::icon(path, "").bytes);
                let button = appearance::controls()
                    .small_button(
                        key,
                        title,
                        icon,
                        action(event),
                        ButtonStyle::Outline,
                        s.fill,
                    )
                    .accessibility(format!("{title} {}", script.name))
                    .enabled(enabled && active);
                (button, w)
            };
            let mut controls = vec![button(
                keys.run,
                "Run",
                Some(icons::IconName::Play.path()),
                Event::Run(id),
                d.can_run(app),
            )];
            if Detail::preview_available(app, script) {
                controls.push(button(
                    keys.preview,
                    "Preview",
                    None,
                    Event::Preview(id),
                    true,
                ));
            }
            if let Some(shortcut) = script
                .shortcut
                .as_deref()
                .filter(|shortcut| !shortcut.is_empty())
            {
                let w = text_width_of(shortcut).clamp(36, 180);
                controls.push((
                    text(keys.shortcut, shortcut, s.muted, 1)
                        .width(w)
                        .accessibility(format!("Shortcut {shortcut}")),
                    w,
                ));
            }
            if local {
                controls.push(button(
                    keys.edit,
                    "Edit",
                    Some(icons::PENCIL),
                    Event::Edit(id),
                    true,
                ));
                controls.push(button(
                    keys.remove,
                    "Remove",
                    Some(icons::IconName::Trash.path()),
                    Event::Remove(id),
                    true,
                ));
            }
            let (buttons, buttons_width, buttons_height) = wrap(controls, limit);
            let text_width = if narrow {
                available
            } else {
                available.saturating_sub(buttons_width + GAP)
            };
            let title = caption(keys.title, &script.name, s.title, text_width);
            let detail = caption(keys.detail, &description, s.muted, text_width);
            let info = column([title, detail]).gap(TEXT_GAP);
            let info_height = info.natural_height().to_u16_saturating();
            let (inner, height) = if narrow {
                (
                    column([
                        info.height(info_height),
                        row([buttons, spacer()]).gap(0).height(buttons_height),
                    ])
                    .gap(8),
                    info_height + 8 + buttons_height,
                )
            } else {
                (
                    row([info.height(info_height), buttons.width(buttons_width)])
                        .gap(GAP)
                        .center_items(),
                    info_height.max(buttons_height),
                )
            };
            let height = height + 2 * ROW_PADDING;
            (
                inner.padding_xy(ROW_INSET, ROW_PADDING).height(height),
                height,
            )
        })
        .collect()
}

fn caption(key: Key, value: &str, style: TextStyle, width: u16) -> View<Action> {
    let columns = usize::from((width / 8).max(1));
    let lines = value.chars().count().div_ceil(columns).clamp(1, 3);
    text(
        key,
        value,
        style,
        u16::try_from(lines).expect("bounded lines"),
    )
    .accessibility(value)
}

fn wrap(controls: Vec<(View<Action>, u16)>, limit: u16) -> (View<Action>, u16, u16) {
    let mut stack = Vec::new();
    let mut line = Vec::new();
    let mut widest = 0;
    let mut used = 0;
    for (control, w) in controls {
        if !line.is_empty() && used + 8 + w > limit {
            stack.push(
                row(std::mem::take(&mut line))
                    .center_items()
                    .gap(8)
                    .height(SMALL),
            );
            used = 0;
        }
        if !line.is_empty() {
            used += 8;
        }
        line.push(control);
        used += w;
        widest = widest.max(used);
    }
    stack.push(row(line).center_items().gap(8).height(SMALL));
    let buttons = column(stack).gap(8).width(widest);
    let height = buttons.natural_height().to_u16_saturating();
    (buttons.height(height), widest, height)
}
