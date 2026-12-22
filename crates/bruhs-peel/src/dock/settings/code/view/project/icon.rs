use super::super::super::projects::icon::{command, Command, IMAGE, INPUT, OPEN, SAMPLES};
use super::*;
use bruhs_models::num::ToIntSaturating;

pub(super) fn tile<A>(key: Key, mark: Option<Arc<peel::RowMark>>, size: u16) -> View<A> {
    let Some(mark) = mark else {
        return spacer().width(size);
    };
    let thumbnail = mark.thumbnail().is_some();
    let radius = if mark.radius == 0 { 0 } else { size / 5 };
    let fill = mark.style.background.filter(|_| !thumbnail);
    let tile = label(key, if thumbnail { "" } else { mark.text.as_str() })
        .control_style(ControlStyle {
            centered: true,
            text: TextStyle {
                size: if radius > 0 {
                    size * 56 / 100
                } else {
                    size * 82 / 100
                },
                background: None,
                ..mark.style
            },
            line_height: Some(f64::from(size)),
            radius,
            row_mark: thumbnail.then_some(mark),
            ..Default::default()
        })
        .height(size)
        .width(size);
    if let Some(color) = fill {
        tile.background(color).corner_radius(radius)
    } else {
        tile
    }
}

pub(super) fn picker(app: &Sidebar, d: &Detail, s: &Style, narrow: bool) -> (View<Action>, u16) {
    let enabled = d.writable(app) && !d.busy() && !d.choosing;
    let current = d.icon.as_ref().map_or(d.first, |e| e.generation);
    let small = |key, text: &str, cmd| {
        appearance::controls().small_button(
            key,
            text,
            None,
            command(cmd),
            ButtonStyle::Outline,
            s.fill,
        )
    };
    let mark = app.project_marks.folder(&d.path);
    let mut rows = vec![row([
        spacer(),
        tile("settings-project-icon", mark, 24),
        small(OPEN, "Choose icon", Command::Toggle(current))
            .enabled(enabled)
            .expanded(d.icon.is_some())
            .width(118),
    ])
    .center_items()
    .gap(8)
    .height(SMALL)];
    if let Some(editor) = &d.icon {
        let active = enabled && !editor.loading;
        let mut images = Vec::new();
        if app.dock.code.host.is_some() {
            images.push(
                small(IMAGE, "Choose image", Command::Image(current))
                    .enabled(active)
                    .width(128),
            );
        }
        if app.project_marks.saved.contains_key(&d.path) {
            images.push(
                small("reset-project-icon", "Reset icon", Command::Reset(current))
                    .enabled(active)
                    .width(110),
            );
        }
        if !images.is_empty() {
            rows.push(row(images).gap(8).height(SMALL));
        }
        rows.push(
            row(SAMPLES.map(|(key, symbol)| {
                button(key, symbol, command(Command::Sample(current, symbol)))
                    .control_style(ControlStyle {
                        accessibility_label: Some(format!("Choose {symbol}")),
                        text: TextStyle { size: 16, ..s.text },
                        radius: 6,
                        ..Default::default()
                    })
                    .enabled(active)
            }))
            .gap(4)
            .height(SMALL),
        );
        let submit = command(Command::Apply(current));
        rows.push(
            field(
                INPUT,
                ("Emoji or symbol", "Custom project emoji"),
                &editor.text,
                |v| command(Command::Type(v)),
                s,
            )
            .enabled(active)
            .on_submit(submit)
            .height(FIELD_HEIGHT),
        );
        rows.push(
            small(
                "apply-project-emoji",
                "Apply emoji",
                Command::Apply(current),
            )
            .enabled(active)
            .width(320)
            .height(SMALL),
        );
        if let Some(error) = editor.error.as_deref() {
            rows.push(text("project-icon-error", error, s.muted, 2));
        }
    }
    let controls = column(rows).gap(8);
    let height = controls.natural_height().to_u16_saturating();
    Setting::new(
        (
            "settings-project-icon-title",
            "settings-project-icon-detail",
        ),
        "Project icon",
        "",
    )
    .project(controls, (320, height), s, narrow)
}
