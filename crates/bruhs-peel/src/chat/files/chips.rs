use super::{
    kind_for_name, Action, Arc, Attachments, ButtonBinding, FileEvent, FileKind, Offer, Outcome,
    Phase, UploadedFile, View,
};
use crate::{appearance, icons, panel, Thread};
use bruhs_models::{backup::format_bytes, num::ToIntSaturating};
use peel::{button, column, label, row, spacer, ControlStyle, Key, Rgb, TextStyle};
use std::path::Path;

struct Keys {
    icon: Key,
    name: Key,
    size: Key,
    status: Key,
    remove: Key,
    retry: Key,
}

macro_rules! slots {
    ($($suffix:literal),*) => {[$(Keys {
        icon: concat!("file-icon", $suffix),
        name: concat!("file-name", $suffix),
        size: concat!("file-size", $suffix),
        status: concat!("file-status", $suffix),
        remove: concat!("remove-file", $suffix),
        retry: concat!("retry-file", $suffix),
    }),*]};
}

const SLOTS: [Keys; 12] =
    slots!("", "-2", "-3", "-4", "-5", "-6", "-7", "-8", "-9", "-10", "-11", "-12");

struct Chip<'a> {
    item: &'a Offer,
    width: u16,
    name_width: u16,
    size: String,
    status: &'a str,
    status_width: u16,
    retry: bool,
}

impl<'a> Chip<'a> {
    fn new(item: &'a Offer, available: u16) -> Self {
        let (size, status, retry) = match &item.phase {
            Phase::Finished(Outcome::Ready(_, bytes)) => (*bytes, "", false),
            Phase::Finished(Outcome::Failed(error, bytes)) => (
                bytes.as_ref().map_or(0, |b| b.len() as u64),
                *error,
                bytes.is_some(),
            ),
            _ => (0, "Uploading…", false),
        };
        let size = if size > 0 && available >= 242 {
            format_bytes(size)
        } else {
            String::new()
        };
        let fixed = 64
            + if retry { 56 } else { 0 }
            + if size.is_empty() {
                0
            } else {
                6 + text_width(&size)
            };
        let status_width = if status.is_empty() {
            0
        } else {
            text_width(status)
                .min(160)
                .min(available.saturating_sub(fixed + 50))
        };
        let used = fixed + status_width + if status_width > 0 { 6 } else { 0 };
        let name_width = available
            .saturating_sub(used)
            .min(text_width(&item.name))
            .min(180);
        let width = available.min(used + name_width);
        Self {
            item,
            width,
            name_width,
            size,
            status,
            status_width,
            retry,
        }
    }

    fn view(&self, thread: &Thread, keys: &Keys) -> View<Action> {
        let item = self.item;
        let palette = appearance::prose().palette;
        let surface = appearance::composer().fill;
        let error = matches!(item.phase, Phase::Finished(Outcome::Failed(..)));
        let red = crate::chat::composer::tone(0xffa19b, 0x93291f);
        let muted = Rgb::from_hex(palette.text[4]);
        let ink = Rgb::from_hex(palette.text[2]);
        let status = if error {
            red
        } else {
            Rgb::from_hex(palette.text[3])
        };
        let (fill, ring) = if error {
            let fill =
                appearance::overlay(surface, crate::chat::composer::tone(0xef4242, 0xbc2323), 10);
            (fill, appearance::overlay(fill, red, 25))
        } else {
            let fill = appearance::overlay(surface, Rgb::from_hex(palette.surface[2]), 75);
            (fill, appearance::card_ring(fill))
        };
        let icon = match kind_for_name(&item.name) {
            FileKind::Image => icons::EYE,
            FileKind::Audio => icons::MIC,
            FileKind::Text | FileKind::Pdf | FileKind::Html => icons::FILE_TEXT,
            FileKind::Video | FileKind::Other => icons::FILE,
        };
        let title = caption(&item.name, self.name_width);
        let name = match &item.phase {
            Phase::Finished(Outcome::Ready(file, _)) => {
                let link = panel::Attachment::draft(thread, &item.binding, file);
                button(
                    keys.name,
                    title,
                    Action::Panel(panel::Event::Attachment(Arc::new(link))),
                )
                .button_binding(&item.binding)
                .control_style(style(ink))
                .accessibility(format!("Open {}", item.name))
                .height(24)
            }
            _ => label(keys.name, title)
                .control_style(style(ink))
                .accessibility(item.name.clone())
                .height(16),
        };
        let mut controls = vec![
            label(keys.icon, "")
                .control_style(ControlStyle {
                    svg: Some(appearance::icon(icon, "").bytes),
                    ..style(status)
                })
                .width(12)
                .height(12),
            name,
        ];
        if !self.size.is_empty() {
            controls.push(
                label(keys.size, &self.size)
                    .control_style(style(muted))
                    .width(text_width(&self.size))
                    .height(16),
            );
        }
        if self.status_width > 0 {
            controls.push(
                label(keys.status, caption(self.status, self.status_width))
                    .control_style(style(status))
                    .accessibility(self.status)
                    .width(self.status_width)
                    .height(16),
            );
        }
        if self.retry {
            controls.push(
                button(
                    keys.retry,
                    "Retry",
                    Action::Files(FileEvent::Retry(item.binding.clone())),
                )
                .button_binding(&item.binding)
                .control_style(style(ink))
                .accessibility(format!("Retry upload {}", item.name))
                .width(50)
                .height(24),
            );
        }
        controls.push(
            button(
                keys.remove,
                "Remove",
                Action::Files(FileEvent::Remove(item.binding.clone())),
            )
            .button_binding(&item.binding)
            .control_style(style(Rgb::from_hex(palette.text[3])))
            .accessibility(format!("Remove file {}", item.name))
            .icon(appearance::icon(icons::CLOSE, "").bytes)
            .width(24)
            .height(24),
        );
        let content = row([
            spacer().width(10),
            row(controls).gap(6).center_items(),
            spacer().width(4),
        ])
        .gap(0)
        .background(fill)
        .corner_radius(7);
        column([content])
            .padding(1)
            .background(ring)
            .corner_radius(8)
            .width(self.width)
            .height(34)
    }
}

fn style(ink: Rgb) -> ControlStyle {
    ControlStyle {
        text: TextStyle {
            size: 12,
            foreground: Some(ink),
            ..appearance::small_label()
        },
        ..Default::default()
    }
}

fn caption(text: &str, width: u16) -> String {
    if text_width(text) <= width {
        return text.into();
    }
    let mut caption: String = text
        .chars()
        .take(usize::from(width / 8).saturating_sub(1))
        .collect();
    caption.push('…');
    caption
}

fn text_width(text: &str) -> u16 {
    appearance::small_action_width(text, 12).saturating_sub(2)
}

impl Attachments {
    pub(super) fn absolute_copies(&self) -> bool {
        self.items.iter().all(|item| match &item.phase {
            Phase::Finished(Outcome::Ready(file, _)) => Path::new(&file.path).is_absolute(),
            _ => true,
        })
    }

    pub(crate) fn ready_copy(&self, binding: &ButtonBinding) -> Option<&UploadedFile> {
        let item = self.items.iter().find(|item| &item.binding == binding)?;
        match &item.phase {
            Phase::Finished(Outcome::Ready(file, _)) => Some(file),
            _ => None,
        }
    }

    pub(super) fn chips(&self, thread: &Thread, width: f64, height: f64) -> (View<Action>, u16) {
        let available = width.to_u16_saturating().saturating_sub(26);
        let chips: Vec<_> = self
            .items
            .iter()
            .map(|item| Chip::new(item, available))
            .collect();
        let row_limit = (height / 140.).to_u16_saturating().clamp(1, 5);
        let mut pages = vec![0];
        let mut rows = Vec::new();
        let mut row_count = 1;
        let mut page_start = 0;
        let mut used = 0;
        for (i, chip) in chips.iter().enumerate() {
            let wraps = used > 0 && used + chip.width > available;
            let new_page = i - page_start == SLOTS.len() || (wraps && row_count == row_limit);
            if new_page {
                pages.push(i);
                page_start = i;
                row_count = 0;
            }
            if wraps || new_page {
                rows.push(i);
                row_count += 1;
                used = 0;
            }
            used += chip.width + 6;
        }
        let page = pages.partition_point(|start| *start <= self.index) - 1;
        let start = pages[page];
        let end = pages.get(page + 1).copied().unwrap_or(chips.len());
        let mut lines = Vec::new();
        let mut first = start;
        let mut height = 19 + 34;
        for last in rows
            .into_iter()
            .filter(|&index| index > start && index < end)
            .chain([end])
        {
            let controls = (first..last).map(|i| chips[i].view(thread, &SLOTS[i - start]));
            lines.push(row(controls).gap(6).height(34));
            if last < end {
                height += 40;
            }
            first = last;
        }
        if pages.len() > 1 {
            let step = |key, title, icon, index: usize| {
                let target = &self.items[pages[index]].binding;
                button(key, title, Action::Files(FileEvent::Page(target.clone())))
                    .button_binding(target)
                    .accessibility(title)
                    .icon(appearance::icon(icon, "").bytes)
                    .width(24)
                    .height(24)
            };
            lines.push(
                row([
                    step(
                        "file-prev",
                        "Previous attachments",
                        icons::CHEVRON_LEFT,
                        (page + pages.len() - 1) % pages.len(),
                    ),
                    label(
                        "file-range",
                        format!("{}–{} of {} files", start + 1, end, chips.len()),
                    )
                    .control_style(ControlStyle {
                        text: appearance::small_label(),
                        centered: true,
                        ..Default::default()
                    })
                    .height(16),
                    step(
                        "file-next",
                        "Next attachments",
                        icons::CHEVRON_RIGHT,
                        (page + 1) % pages.len(),
                    ),
                ])
                .gap(6)
                .center_items()
                .height(24),
            );
            height += 30;
        }
        if let Some(notice) = &self.notice {
            lines.push(
                label("file-notice", notice)
                    .control_style(ControlStyle {
                        text: appearance::small_label(),
                        wrap_label: true,
                        ..Default::default()
                    })
                    .height(40),
            );
            height += 46;
        }
        let divider = spacer()
            .height(1)
            .background(Rgb::from_hex(appearance::prose().palette.surface[2]));
        (
            column([
                spacer().height(10),
                column(lines).gap(6).padding_xy(12, 0),
                spacer().height(8),
                divider,
            ])
            .gap(0)
            .height(height),
            height,
        )
    }
}
