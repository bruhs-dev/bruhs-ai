use super::*;
use bruhs_models::agent::{model_label, AgentProvider};

const WIDTH: u16 = 284;
const GAP: u16 = 6;

pub(super) fn model(thread: &Thread) -> &str {
    thread
        .reply
        .answer_model(&thread.model.id)
        .unwrap_or(&thread.model.id)
}

struct Card {
    lines: Vec<View<()>>,
    name: String,
    height: u16,
}

impl Card {
    fn push(&mut self, text: &str, mark: Option<&'static [u8]>, ink: Rgb) {
        self.push_mark(text, mark, ink, None);
    }

    fn push_mark(
        &mut self,
        text: &str,
        mark: Option<&'static [u8]>,
        ink: Rgb,
        artwork: Option<std::sync::Arc<peel::RowMark>>,
    ) {
        let heading = self.lines.is_empty();
        if !heading {
            self.name.push('\n');
            self.height += GAP;
        }
        self.name.push_str(text);
        let style = TextStyle {
            size: if heading { 13 } else { 12 },
            foreground: Some(ink),
            ..appearance::small_label()
        };
        let width = f64::from(WIDTH - 30 - if heading { 0 } else { 22 });
        let lines = style
            .wrapped_lines(text, width, 4)
            .and_then(|n| u16::try_from(n).ok())
            .unwrap_or_else(|| {
                appearance::wrapped_lines(text, width, f64::from(style.size) * 0.642)
            })
            .clamp(1, 4);
        let height = lines * if heading { 20 } else { 17 };
        let line = label("preview-text", text).control_style(ControlStyle {
            text: style,
            cell_lines: u8::try_from(lines).ok(),
            ..Default::default()
        });
        let line = if heading {
            line
        } else {
            let icon = match mark {
                None => spacer().width(14),
                Some(svg) => label("preview-icon", "")
                    .control_style(ControlStyle {
                        svg: Some(svg),
                        row_mark: artwork,
                        svg_size: Some(14),
                        text: appearance::sidebar_label(),
                        ..Default::default()
                    })
                    .width(14)
                    .height(17),
            };
            row([icon, line]).gap(8)
        };
        self.lines.push(line.height(height));
        self.height += height;
    }

    fn finish(self) -> RowTooltip {
        let fill = Rgb::from_hex(appearance::prose().palette.surface[2]);
        let inner = column(self.lines)
            .gap(GAP)
            .padding_xy(12, 10)
            .background(fill)
            .corner_radius(7);
        RowTooltip {
            label: self.name,
            content: column([inner])
                .padding(1)
                .background(appearance::surface_ring(fill, 15))
                .corner_radius(8),
            width: WIDTH,
            height: self.height + 22,
        }
    }
}

impl Sidebar {
    pub(crate) fn thread_tooltip(&self, key: u64) -> Option<RowTooltip> {
        if self.rename.as_ref().is_some_and(|(id, _)| *id == key) || self.menu.is_some() {
            return None;
        }
        self.rows.position(key)?;
        let thread = self
            .threads
            .get(self.ids.get(usize::try_from(key).ok()?)?)?;
        let current = model(thread);
        let palette = appearance::prose().palette;
        let normal = Rgb::from_hex(palette.text[2]);
        let muted = Rgb::from_hex(palette.text[3]);
        let mut card = Card {
            lines: Vec::new(),
            name: String::new(),
            height: 0,
        };
        card.push(
            &bruhs_models::logic::text::plain_title(&thread.title),
            None,
            Rgb::from_hex(palette.text[0]),
        );
        let path = thread.reply.settings_path();
        let projects = self.dock.board.checkouts();
        let project = if thread.project.is_some() {
            projects
                .titles
                .get(path)
                .map_or_else(|| self.project_name(thread), String::as_str)
        } else {
            thread.projectless_label()
        };
        card.push_mark(
            project,
            Some(appearance::icon(icons::FOLDER, "").bytes),
            normal,
            thread.project.and_then(|i| self.project_marks.at(i)),
        );
        card.push(
            if path.starts_with("linked:") {
                "Linked environment"
            } else {
                "This computer"
            },
            Some(appearance::icon(icons::TERMINAL, "").bytes),
            normal,
        );
        if let Some(branch) = thread.reply.branch() {
            card.push(
                branch,
                Some(appearance::icon(icons::GIT_BRANCH, "").bytes),
                normal,
            );
        }
        card.push(
            &model_label(current),
            Some(model_picker::provider_mark(AgentProvider::for_model(current)).bytes),
            normal,
        );
        if let Some(parent) = thread.reply.handoff.as_deref() {
            let title = self.threads.get(parent).map_or_else(
                || "Handoff thread".into(),
                |t| format!("Handoff parent model: {}", model_label(model(t))),
            );
            card.push(&title, None, muted);
        }
        let mut seen = std::collections::HashSet::from([current]);
        for earlier in thread
            .reply
            .answer_models()
            .filter(|m| seen.insert(*m))
            .take(8)
        {
            card.push(
                &format!("Earlier model: {}", model_label(earlier)),
                None,
                muted,
            );
        }
        Some(card.finish())
    }
}
