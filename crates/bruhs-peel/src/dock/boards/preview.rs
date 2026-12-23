use super::*;
use bruhs_models::num::ToIntSaturating;
use std::cell::RefCell;

pub(super) struct Preview {
    canvas: RefCell<Canvas>,
    description: String,
    warnings: bool,
}

struct Canvas {
    input: board::BoardInput,
    images: BTreeMap<String, Arc<[u8]>>,
    projection: render::Projection,
    last: Option<((f64, f64), peel::Drawing)>,
}

fn shape_count(doc: &BoardDocument) -> String {
    let count = doc.shapes.len();
    format!(
        "{count} editable shape{}",
        if count == 1 { "" } else { "s" }
    )
}

impl Preview {
    pub(super) fn new(
        doc: &BoardDocument,
        images: BTreeMap<String, Arc<[u8]>>,
        warnings: bool,
    ) -> Result<Self, String> {
        let editor = board::BoardEditor::new(doc.clone()).map_err(|e| e.to_string())?;
        let description = format!(
            "Import preview of {}. {}. Private copy.",
            doc.title,
            shape_count(doc)
        );
        Ok(Self {
            description,
            warnings,
            canvas: RefCell::new(Canvas {
                input: board::BoardInput::new(editor),
                images,
                projection: Default::default(),
                last: None,
            }),
        })
    }

    pub(super) fn fitted(&self, size: (f64, f64)) -> peel::Drawing {
        let mut canvas = self.canvas.borrow_mut();
        let Canvas {
            input,
            images,
            projection,
            last,
        } = &mut *canvas;
        if last.as_ref().is_none_or(|(old, _)| *old != size) {
            input.fit(size.0, size.1).expect("positive preview size");
            *last = Some((size, projection.drawing(input, images, size.0, size.1)));
        }
        let (_, drawing) = last.as_ref().expect("fitted preview");
        drawing.clone()
    }

    pub(super) fn dialog(
        &self,
        bounds: Rect,
        details: peel::TextSnapshot,
        accept: Action,
        dismiss: Action,
        binding: &peel::ButtonBinding,
    ) -> Dialog<Action> {
        use crate::appearance;
        use bruhs_ui::controls::ButtonStyle::Outline;
        use peel::{column, document, label, row, spacer, ControlStyle};
        let theme = appearance::theme();
        let controls = appearance::controls();
        let small = bounds.height < 300. || bounds.width < 510.;
        let mut content = vec![];
        let heading = label("board-dialog-title", "Import preview")
            .control_style(ControlStyle {
                text: appearance::small_action(),
                centered: true,
                ..Default::default()
            })
            .background(theme.selection)
            .corner_radius(5)
            .width(120)
            .height(23);
        let details = if self.warnings || details.utf16_len() > 60 || small {
            document(
                "board-import-warning",
                "Import details and warnings",
                details,
            )
        } else {
            label("board-import-warning", details.text()).control_style(ControlStyle {
                text: theme.body,
                wrap_label: true,
                ..Default::default()
            })
        };
        let top = if self.warnings && bounds.height >= 330. {
            100
        } else if small {
            60
        } else {
            46
        };
        if small {
            content.push(
                column([heading, details])
                    .height(top)
                    .padding_xy(8, 2)
                    .gap(0),
            );
        } else {
            content.push(
                row([heading, details.height(top - 12)])
                    .center_items()
                    .height(top)
                    .padding_xy(12, 6)
                    .gap(8),
            );
        }
        let available = (bounds.height - f64::from(top) - 64.).clamp(1., 320.);
        let size = (bounds.width.max(1.), available.floor());
        content.push(
            peel::drawing(
                "board-import-preview",
                self.description.clone(),
                self.fitted(size),
                |_| None,
            )
            .drawing_font(theme.body.font)
            .height(size.1.to_u16_saturating()),
        );
        let button = |key, title, action| {
            controls
                .small_button(key, title, None, action, Outline, theme.window)
                .height(30)
                .width(size.0.to_u16_saturating())
        };
        content.push(
            button("board-import-accept", "Save private copy", accept).button_binding(binding),
        );
        content.push(button(
            "board-import-cancel",
            "Cancel import",
            dismiss.clone(),
        ));
        content.push(spacer());
        Dialog {
            bounds,
            body: column(content).gap(0).background(theme.window),
            dismiss,
        }
    }
}

impl Boards {
    pub(super) fn review_import(
        &mut self,
        data: board::BoardImport,
        images: BTreeMap<String, Arc<[u8]>>,
    ) -> Result<(), String> {
        let doc = &data.portable.board;
        if !self.can_replace()
            || self.project != doc.project_path
            || self.project.is_empty()
            || doc.agent_read
        {
            return Err("Choose a private copy in the current project.".into());
        }
        let mut message = if cfg!(target_os = "macos") {
            format!("{} · {} · Private copy", doc.title, shape_count(doc))
        } else {
            format!("Import “{}” as a new board?", doc.title)
        };
        if !data.warnings.is_empty() {
            message.push('\n');
            message.push_str(&data.warnings.join("\n"));
        }
        let mut prompt = prompt::Prompt::confirm(message);
        if cfg!(target_os = "macos") {
            prompt.preview = Some(Box::new(Preview::new(
                doc,
                images,
                !data.warnings.is_empty(),
            )?));
        }
        self.pending_import = Some(data.portable);
        self.prompt = Some(prompt);
        Ok(())
    }
}
