use super::*;
use crate::{
    appearance::{overlay, prose_for, small_action_width, theme_for, wrapped_lines},
    companion::{phone::display, rows, Inbox},
};
use bruhs_models::num::ToIntSaturating;
use bruhs_ui::tokens::ThemeMode;
use std::collections::BTreeMap;

impl Inbox {
    pub(in crate::companion) fn usage_page(&self, bounds: Rect) -> View<Action> {
        let available = (bounds.width.min(760.) - 34.).max(1.);
        let width = available.to_u16_saturating();
        let page = &self.pages;
        let report = &page.usage;
        let p = prose_for(self.mode);
        let theme = theme_for(self.mode);
        let ink = Rgb::from_hex(p.palette.text[0]);
        let muted = Rgb::from_hex(p.palette.text[3]);
        let accent = Rgb::from_hex(p.palette.accent[4]);
        let body = TextStyle {
            size: display(13).min(20),
            foreground: Some(ink),
            ..p.body
        };
        let bar = display(38).max(50);
        let title = |name: &str| {
            heading("usage-title", name)
                .height(bar)
                .control_style(ControlStyle {
                    text: TextStyle {
                        font: p.strong,
                        size: display(22).min(32),
                        ..body
                    },
                    ..Default::default()
                })
        };
        if !page.allowed(MobileScope::Usage) {
            let explanation = if page.connection.is_some() {
                "Pair again in Sharing & access on your computer with View cost, tokens and limits enabled. Update both apps if this option is missing."
            } else {
                "Connect to your computer to load usage."
            };
            let lines = wrapped_lines(explanation, available, 0.65 * f64::from(display(13)));
            let hint = label("usage-guidance", explanation)
                .height(display(18).saturating_mul(lines))
                .control_style(ControlStyle {
                    text: TextStyle {
                        size: display(13),
                        foreground: Some(muted),
                        ..body
                    },
                    ..Default::default()
                });
            let section = heading("usage-access", "USAGE ACCESS")
                .height(display(20))
                .control_style(ControlStyle {
                    text: TextStyle {
                        size: display(11),
                        foreground: Some(muted),
                        ..body
                    },
                    ..Default::default()
                });
            return column([
                title("Usage").height(display(27).max(40)),
                spacer().height(10),
                column([section, spacer().height(8), hint, spacer()])
                    .gap(0)
                    .scroll_y_fit("usage-guidance-scroll"),
            ])
            .gap(0);
        }
        let icon = |image| ControlStyle {
            text: TextStyle {
                foreground: Some(muted),
                ..body
            },
            image: Some(image),
            icon_only: true,
            svg_size: Some(display(16)),
            ..Default::default()
        };
        if report.pending.is_some() {
            let controls = row([
                command("cancel-filters", "Cancel filters", Edit::Cancel)
                    .width(44)
                    .control_style(icon(asset!("x"))),
                title("Filters"),
                command("reset-filters", "Reset", Edit::Reset)
                    .width(small_action_width("Reset", body.size) + 10)
                    .control_style(ControlStyle {
                        text: body,
                        accessibility_label: Some("Reset filters".into()),
                        ..Default::default()
                    }),
            ])
            .height(bar)
            .center_items();
            let apply = command("apply-filters", "Apply filters", Edit::Apply)
                .height(bar)
                .control_style(ControlStyle {
                    text: TextStyle {
                        foreground: Some(theme.window),
                        ..body
                    },
                    fill: Some(accent),
                    radius: bar / 2,
                    ..Default::default()
                });
            return column([controls, report.filter_choices(width), apply]).gap(12);
        }
        let limits = report.metric == Metric::Limits;
        let filtered = report.applied.filtered(report.metric);
        let filter = command("edit-filters", "Filters", Edit::Filters)
            .width(small_action_width("Filters", body.size) + 24)
            .height(bar)
            .control_style(ControlStyle {
                text: body,
                fill: Some(if filtered {
                    theme.selection
                } else {
                    overlay(theme.window, ink, 5)
                }),
                radius: bar / 2,
                ..Default::default()
            });
        let refresh = command(
            "refresh-usage",
            if limits {
                "Refresh limits"
            } else {
                "Refresh usage"
            },
            Edit::Refresh,
        )
        .enabled(!page.loading)
        .width(44)
        .height(bar)
        .control_style(icon(asset!("refresh-cw")));
        let mut views = vec![row([title("Usage"), filter, refresh]).gap(8).height(bar)];
        let tab = |key: Key, label: &str, edit, selected| {
            let body = TextStyle {
                size: display(14).min(20),
                ..body
            };
            let text = if selected {
                TextStyle {
                    font: p.strong,
                    ..body
                }
            } else {
                TextStyle {
                    foreground: Some(muted),
                    ..body
                }
            };
            let action = command(key, label, edit)
                .toggled(selected)
                .enabled(!selected)
                .control_style(ControlStyle {
                    text,
                    ..Default::default()
                });
            column([
                action,
                spacer().height(2).background(if selected {
                    accent
                } else {
                    Rgb::from_hex(p.palette.surface[2])
                }),
            ])
            .gap(0)
        };
        views.push(row(Metric::ALL.map(|m|tab(m.label(),m.label(),Edit::Metric(m),report.metric==m))).gap(0).height(46));
        views.push(spacer().height(display(12)));
        if filtered {
            views.push(
                row([
                    label("selection", report.applied.summary(report.metric)).control_style(
                        ControlStyle {
                            text: body,
                            ..Default::default()
                        },
                    ),
                    command("clear-filters", "Clear filters", Edit::Clear).width(122),
                ])
                .height(44),
            );
        }
        let mut content = Vec::new();
        if !limits {
            content.push(
                row([
                    ("Past 24h", "24h", 0),
                    ("7d", "7d", 7),
                    ("30d", "30d", 30),
                    ("90d", "90d", 90),
                ]
                .map(|(key, name, days)| {
                    let selected = report.applied.query.days == days;
                    command(key, name, Edit::Period(days))
                        .toggled(selected)
                        .enabled(!selected)
                        .control_style(ControlStyle {
                            text: TextStyle {
                                foreground: Some(if selected { ink } else { muted }),
                                ..body
                            },
                            fill: selected.then_some(Rgb::from_hex(p.palette.surface[2])),
                            radius: display(24).max(46) / 2,
                            accessibility_label: Some(key.to_owned()),
                            ..Default::default()
                        })
                }))
                .gap(0)
                .height(display(24).max(46)),
            );
        }
        if page.failed || page.loading {
            views.append(&mut content);
            let (id, message) = match (page.failed, limits) {
                (true, true) => ("page-error", "Couldn’t read limits. Refresh to try again."),
                (true, false) => (
                    "page-error",
                    "Couldn’t load usage history. Refresh to try again.",
                ),
                (_, true) => ("page-loading", "Checking limits…"),
                (_, false) => ("page-loading", "Loading usage…"),
            };
            views.push(
                label(id, message)
                    .height(display(54))
                    .control_style(ControlStyle {
                        text: body,
                        ..Default::default()
                    }),
            );
        }
        if let Some(Data::History(data)) = &report.data {
            report.history_page(&mut content, data, width, self.mode);
            views.push(
                column(content)
                    .gap(display(12))
                    .scroll_y_fit("usage-history")
                    .scroll_label("Usage history"),
            );
        } else {
            views.extend(content);
            report.report(&mut views, Some(width));
        }
        column(views).gap(0)
    }
}

impl Report {
    fn filter_choices(&self, width: u16) -> View<Action> {
        let mut items = vec![Item::new(u64::MAX, "Providers").heading()];
        let options = self.options();
        let providers = options
            .iter()
            .take_while(|(_, kind, _)| matches!(kind, OptionKind::Provider(..)))
            .count();
        let total = options.len();
        let mut metrics = BTreeMap::new();
        for (index, (name, _, selected)) in options.into_iter().enumerate() {
            if index == providers {
                items.push(Item::new(u64::MAX - 1, "Environments").heading());
            }
            let id = u64::try_from(index).expect("filter index");
            let room = width.saturating_sub(
                display(32)
                    + if index > 0 && index < providers {
                        26
                    } else {
                        0
                    }
                    + if selected { 26 } else { 0 },
            );
            let lines = wrapped_lines(&name, f64::from(room), f64::from(display(13)) * 0.65);
            let first = index == 0 || index == providers;
            let last = index + 1 == providers || index + 1 == total;
            let height = display(20)
                .saturating_mul(lines)
                .saturating_add(display(18))
                .max(48);
            metrics.insert(
                id,
                (height, first, last, u8::try_from(lines).unwrap_or(u8::MAX)),
            );
            let mut item = Item::new(id, name);
            if selected {
                item = item.detail("Selected");
            }
            items.push(item);
        }
        let metrics = Arc::new(metrics);
        let measured = metrics.clone();
        let section_height = display(32).max(36);
        let rows = Rows::new(items)
            .expect("unique filter options")
            .with_variable_cells(
                48,
                move |item| {
                    if item.heading {
                        section_height
                    } else {
                        measured[&item.id].0
                    }
                },
                move |item, theme| {
                    let p = prose_for(if theme.dark {
                        ThemeMode::Dark
                    } else {
                        ThemeMode::Light
                    });
                    let text = TextStyle {
                        size: display(13),
                        foreground: Some(Rgb::from_hex(p.palette.text[0])),
                        ..p.body
                    };
                    if item.heading {
                        return label("section", item.label.to_uppercase()).control_style(
                            ControlStyle {
                                text: TextStyle {
                                    size: display(11),
                                    foreground: Some(Rgb::from_hex(p.palette.text[3])),
                                    ..text
                                },
                                ..Default::default()
                            },
                        );
                    }
                    let (height, first, last, lines) = metrics[&item.id];
                    let glyph = |key, image| {
                        label(key, "")
                            .width(18)
                            .height(18)
                            .control_style(ControlStyle {
                                text,
                                image: Some(image),
                                ..Default::default()
                            })
                    };
                    let mut parts = Vec::new();
                    if let Some(icon) = item
                        .label
                        .to_ascii_lowercase()
                        .parse::<AgentProvider>()
                        .ok()
                        .and_then(rows::logo)
                    {
                        parts.push(glyph("provider-icon", icon));
                    }
                    parts.push(
                        label("option", item.label.as_ref())
                            .height(height.saturating_sub(8))
                            .control_style(ControlStyle {
                                text,
                                cell_lines: Some(lines),
                                ..Default::default()
                            }),
                    );
                    let selected = item.detail.is_some();
                    if selected {
                        parts.push(glyph("check", asset!("check")));
                    }
                    let entry = row(parts)
                        .center_items()
                        .gap(8)
                        .height(height)
                        .padding_xy(display(16), 0)
                        .background(if selected {
                            theme.selection
                        } else {
                            theme.surface
                        })
                        .background_inset(4)
                        .corner_radius(display(8));
                    column([entry])
                        .gap(0)
                        .background(theme.surface)
                        .corner_radius(display(12))
                        .square_corners(!first, !last)
                },
            )
            .with_dynamic_type_limit(100);
        list_box("filter-options", "Filters", rows, |id| {
            Action::Page(Event::Usage(Edit::Select(id)))
        })
    }
}
