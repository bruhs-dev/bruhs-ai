use super::*;

impl Composer {
    pub(super) fn files_change(
        &mut self,
        change: FileChange,
        service: &InboxService,
        cx: &mut Context<Action>,
    ) {
        let Some(draft) = self.draft.as_ref() else {
            return;
        };
        if !self.editable() || self.changed || self.pending.is_some() {
            return;
        }
        self.request(
            Operation::Files {
                client: draft.client.clone(),
                local: draft.local,
                reply: draft.reply.clone(),
                content: draft.content.clone(),
                change,
            },
            service,
            cx,
        );
    }

    pub(super) fn file_controls(&self, parts: &mut Vec<View<Action>>, width: f64) {
        let theme = appearance::theme();
        let enabled = self.editable() && self.pending.is_none() && !self.changed;
        let usable = (width - 32.).min(896.) - 24.;
        let stacked = usable < 306.;
        let text_width = (usable - if stacked { 0. } else { 96. }).max(120.);
        for (index, (file, keys)) in self.files.iter().zip(KEYS).enumerate() {
            let position = format!("{} of {}", index + 1, self.files.len());
            let bytes = if file.size == 1 { "byte" } else { "bytes" };
            let state = if file.uploaded {
                "Uploaded"
            } else {
                "Waiting to upload"
            };
            let status = format!("{} {bytes}  {state}", file.size);
            let advance = if file.name.is_ascii() { 8.5 } else { 10. };
            let title_height = appearance::wrapped_lines(&file.name, text_width, advance) * 20;
            let status_height = appearance::wrapped_lines(&status, text_width, 7.5) * 18;
            let text_height = title_height + status_height + 2;
            let details = column([
                label(keys.name, file.name.clone())
                    .control_style(ControlStyle {
                        text: theme.body,
                        wrap_label: true,
                        ..Default::default()
                    })
                    .height(title_height),
                label(keys.status, status.clone())
                    .control_style(ControlStyle {
                        text: theme.secondary,
                        wrap_label: true,
                        ..Default::default()
                    })
                    .accessibility(status)
                    .height(status_height),
            ])
            .gap(2)
            .height(text_height);
            let remove = button(
                keys.remove,
                "Remove",
                action(Event::Remove(self.generation, index, file.id.clone())),
            )
            .control_style(ControlStyle {
                text: peel::TextStyle {
                    font: appearance::prose().strong,
                    ..theme.body
                },
                tab_moves_focus: true,
                radius: 8,
                ..Default::default()
            })
            .accessibility(format!("Remove {}, attachment {position}", file.name))
            .enabled(enabled)
            .hover_background(theme.window)
            .corner_radius(8)
            .width(88)
            .height(32);
            let card = if stacked {
                column([details, row([spacer(), remove]).height(32)]).height(text_height + 64)
            } else {
                row([details, remove])
                    .center_items()
                    .height(text_height + 24)
            };
            parts.push(
                card.gap(8)
                    .padding_xy(12, 12)
                    .background(theme.surface)
                    .corner_radius(8)
                    .accessibility_group(keys.group, format!("Attached file {position}")),
            );
        }
    }
}

struct Keys {
    group: Key,
    name: Key,
    status: Key,
    remove: Key,
}

macro_rules! file_keys {
    ($($suffix:literal),*) => {[$(Keys{
        group:concat!("mail-file",$suffix),
        name:concat!("mail-file-name",$suffix),
        status:concat!("mail-file-status",$suffix),
        remove:concat!("mail-file-remove",$suffix),
    }),*]};
}

const KEYS: [Keys; MAIL_DRAFT_MAX_ATTACHMENTS] = file_keys!(
    "", "-2", "-3", "-4", "-5", "-6", "-7", "-8", "-9", "-10", "-11", "-12", "-13", "-14", "-15",
    "-16", "-17", "-18", "-19", "-20"
);
