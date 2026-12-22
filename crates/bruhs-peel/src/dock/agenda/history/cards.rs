use super::*;
use bruhs_models::MeetingStatus;
use peel::{Rgb, TextStyle, Theme};
use std::sync::OnceLock;

#[cfg(test)]
mod tests;

fn preview(text: &str) -> String {
    let mut excerpt = String::new();
    for (offset, c) in text.chars().enumerate() {
        if offset == 80 {
            excerpt.truncate(excerpt.trim_end().len());
            excerpt.push('…');
            break;
        }
        excerpt.push(if c.is_whitespace() { ' ' } else { c });
        if matches!(c, '.' | '!' | '?') {
            break;
        }
    }
    excerpt.truncate(excerpt.trim_end().len());
    excerpt
}

pub(super) fn recording(id: u64, record: &Record) -> Item {
    let status = match record.status {
        MeetingStatus::Ended => "Ended",
        MeetingStatus::Failed => "Failed",
        MeetingStatus::Live => "Live",
    };
    let when = if record.status == MeetingStatus::Live {
        record.started_label()
    } else {
        record.metadata()
    };
    let mut item = Item::new(id, record.title.as_str())
        .detail(when)
        .trailing(status);
    if record.thread_id.is_some() {
        static CHAT: OnceLock<peel::SvgIcon> = OnceLock::new();
        item = item.detail_icons(
            CHAT.get_or_init(|| appearance::icon(icons::MESSAGE_SQUARE, "has a chat")),
            None,
        );
    }
    if let Some(summary) = &record.summary {
        let count = summary.action_items.len();
        if count != 0 {
            let what = if count == 1 {
                "action item"
            } else {
                "action items"
            };
            item = item.detail_end(format!("{count} {what}"), None, 50);
        }
        item = item.footer(preview(&summary.tldr), None);
    }
    item
}

pub(super) fn decorate(rows: Rows, section: Section) -> Rows {
    match section {
        Section::All => rows.with_variable_cells(
            60,
            |item| if item.footer.is_some() { 80 } else { 60 },
            saved_cell,
        ),
        Section::Decisions | Section::FollowUps => {
            rows.with_cells(74, move |item, theme| recent_cell(section, item, theme))
        }
    }
}

fn line(key: Key, value: &str, text: TextStyle, lines: u8) -> View<()> {
    label(key, value)
        .control_style(ControlStyle {
            text,
            cell_lines: Some(lines),
            wrap_label: lines > 1,
            ..Default::default()
        })
        .height(18 * u16::from(lines))
}

fn saved_cell(item: &Item, theme: Theme) -> View<()> {
    let prose = appearance::prose();
    let body = TextStyle {
        size: 13,
        font: prose.code,
        ..theme.body
    };
    let small = TextStyle {
        font: appearance::medium(),
        ..theme.secondary
    };
    let status = item.trailing.as_deref().unwrap_or_default();
    let ink = match status {
        "Live" => Some(Rgb::from_hex(prose.palette.accent[3])),
        "Failed" => Some(appearance::danger_menu()),
        _ => small.foreground,
    };
    let mut title = vec![line("recording-name", &item.label, body, 1)];
    if let Some(chat) = item.detail_icon {
        title.push(
            label("recording-chat", chat.alt)
                .control_style(ControlStyle {
                    text: small,
                    svg: Some(chat.bytes),
                    svg_size: Some(13),
                    ..Default::default()
                })
                .height(18)
                .width(16),
        );
    }
    title.push(
        label("recording-state", status)
            .control_style(ControlStyle {
                text: TextStyle {
                    foreground: ink,
                    size: 13,
                    ..small
                },
                trailing: true,
                ..Default::default()
            })
            .height(18)
            .width(54),
    );
    let mut meta = vec![line(
        "recording-time",
        item.detail.as_deref().unwrap_or_default(),
        small,
        1,
    )];
    if let Some(count) = &item.detail_end {
        meta.push(
            line("recording-count", &count.text, small, 1)
                .width(appearance::small_action_width(&count.text, small.size) + 4),
        );
    }
    let mut lines = vec![
        row(title).gap(6).center_items().height(18),
        row(meta).gap(6).height(18),
    ];
    if let Some(text) = &item.footer {
        lines.push(line("recording-summary", text, small, 1));
    }
    column(lines).padding_xy(8, 11).gap(2)
}

fn recent_cell(section: Section, item: &Item, theme: Theme) -> View<()> {
    let detail = item.detail.as_deref().unwrap_or_default();
    let text = TextStyle {
        size: 13,
        font: appearance::prose().code,
        ..theme.body
    };
    let (first, second) = if section == Section::Decisions {
        (
            line("decision-body", &item.label, text, 2),
            line("decision-meeting", detail, appearance::small_action(), 1),
        )
    } else {
        (
            line(
                "follow-up-owner",
                &item.label,
                TextStyle {
                    size: 13,
                    font: appearance::medium(),
                    ..theme.heading
                },
                1,
            ),
            line(
                "follow-up-body",
                detail,
                TextStyle {
                    foreground: theme.secondary.foreground,
                    ..text
                },
                2,
            ),
        )
    };
    column([first, second]).gap(2).padding_xy(8, 9)
}

fn linked_row(data: &Results, record: &Arc<Record>) -> Option<usize> {
    data.links
        .iter()
        .position(|link| matches!(link, Link::Meeting(m) if Arc::ptr_eq(m, record)))
}

pub(super) fn return_row(data: &Results, id: u64, record: &Arc<Record>) -> u64 {
    if data.rows.position(id).is_some() {
        return id;
    }
    linked_row(data, record).map_or(id, |index| data.rows.items()[index].id)
}

pub(super) fn update_rows(
    data: &mut Results,
    section: Section,
    next: &mut u64,
    before: &Arc<Record>,
    after: &Arc<Record>,
) {
    let Some(index) = linked_row(data, before) else {
        return;
    };
    let items = data.rows.items();
    match section {
        Section::All => {
            let updated = recording(items[index].id, after);
            if items[index] != updated {
                let mut rows = items.to_vec();
                rows[index] = updated;
                data.rows = decorate(Rows::new(rows).expect("unchanged recording IDs"), section);
            }
        }
        Section::Decisions => {
            let previous = before
                .summary
                .as_ref()
                .map_or(&[][..], |s| s.decisions.as_slice());
            let current = after
                .summary
                .as_ref()
                .map_or(&[][..], |s| s.decisions.as_slice());
            if previous == current && before.title == after.title {
                return;
            }
            let mut rows = items.to_vec();
            let count = data.links[index..]
                .iter()
                .take_while(|link| matches!(link, Link::Meeting(m) if Arc::ptr_eq(m, before)))
                .count();
            let existing = index..index + count;
            let mut ids = HashMap::<&str, std::collections::VecDeque<u64>>::new();
            for item in &items[existing.clone()] {
                ids.entry(&item.label).or_default().push_back(item.id);
            }
            rows.splice(
                existing.clone(),
                current.iter().map(|text| {
                    let id = ids
                        .get_mut(text.as_str())
                        .and_then(|list| list.pop_front())
                        .unwrap_or_else(|| {
                            let id = *next;
                            *next += 1;
                            id
                        });
                    Item::new(id, text.as_str()).detail(after.title.as_str())
                }),
            );
            data.links.splice(
                existing,
                current.iter().map(|_| Link::Meeting(after.clone())),
            );
            data.rows = decorate(Rows::new(rows).expect("distinct decision IDs"), section);
        }
        Section::FollowUps => {}
    }
}
