use super::*;
use std::{
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
};

const JSON: Key = "theme-import-json";
const CHOOSE: Key = "theme-import-choose";
mod variants;
pub(super) const MAX_BYTES: usize = 256 * 1024;
const SIZE_ERROR: &str = "Theme files must be 256 KiB or smaller.";

#[derive(Clone)]
pub(crate) enum Edit {
    Open,
    Json(String),
    Choose,
    Picked(u64, Result<Vec<PathBuf>, ()>),
    Read(u64, Arc<Selection>),
    Apply(u64),
    Resolve(u64, bool),
}

#[derive(Default)]
pub(crate) struct Selection {
    text: String,
    names: Vec<String>,
    errors: Vec<String>,
    themes: Vec<theme::Theme>,
}

pub(super) struct Import {
    id: u64,
    revision: u64,
    review: Vec<theme::Theme>,
    selection: Arc<Selection>,
    pending: Option<u64>,
    error: Option<String>,
}

fn send_edit(edit: Edit) -> Action {
    send(Event::Import(edit))
}

fn parse(text: &str) -> Result<theme::Theme, String> {
    if text.len() > MAX_BYTES {
        return Err(SIZE_ERROR.into());
    }
    let reference = |mode: Mode| (*ThemeFamily::Bruhs.palette(mode.into())).into();
    let value = serde_json::from_str(&bruhs_ui::stylesheet::strip_jsonc(text))
        .map_err(|e| format!("This theme’s JSON is invalid. {e}"))?;
    let mut file = if theme::vscode::recognizes(&value) {
        theme::vscode::convert(&value, reference)?
    } else {
        theme::Theme::read(text, reference)?.theme
    };
    file.managed = false;
    file.collection = None;
    file.validate()?;
    Ok(file)
}

fn read(path: &Path) -> Result<String, String> {
    let fail = "Could not read this theme file.";
    let before = path.symlink_metadata().map_err(|_| fail)?;
    if !before.is_file() {
        return Err("Choose a regular file.".into());
    }
    if before.len() > MAX_BYTES as u64 {
        return Err(SIZE_ERROR.into());
    }
    let file = std::fs::File::open(path).map_err(|_| fail)?;
    let after = file.metadata().map_err(|_| fail)?;
    if !after.is_file() {
        return Err(fail.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if before.dev() != after.dev() || before.ino() != after.ino() {
            return Err(fail.into());
        }
    }
    let mut text = String::new();
    file.take(MAX_BYTES as u64 + 1)
        .read_to_string(&mut text)
        .map_err(|_| fail)?;
    if text.len() > MAX_BYTES {
        return Err(SIZE_ERROR.into());
    }
    Ok(text)
}

fn read_selection(paths: Vec<PathBuf>) -> Selection {
    let mut result = Selection::default();
    let batch = paths.len() > 1;
    let mut parsed = Vec::new();
    for path in paths {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        match read(&path) {
            Ok(text) if !batch => {
                result.names.push(name);
                result.text = text;
            }
            Ok(text) => match parse(&text) {
                Ok(file) => {
                    parsed.push((path, file));
                }
                Err(error) => result.errors.push(format!("{name}  {error}")),
            },
            Err(error) => result.errors.push(format!("{name}  {error}")),
        }
    }
    if batch {
        result.themes = variants::group(parsed);
        result.names = result.themes.iter().map(|t| t.name.clone()).collect();
    }
    result
}

impl Draft {
    pub(super) fn import_event(
        &mut self,
        event: Event,
        choices: &mut Choices,
        cx: &mut Context<Action>,
    ) -> bool {
        let Some(import) = self.import.as_mut() else {
            if self.original.is_none() && matches!(event, Event::Import(Edit::Open)) {
                self.import = Some(Box::new(Import {
                    id: nonce(),
                    revision: nonce(),
                    review: vec![],
                    selection: Arc::default(),
                    pending: None,
                    error: None,
                }));
                cx.focus(JSON);
            }
            return false;
        };
        if !import.review.is_empty() {
            match event {
                Event::Back => {
                    import.review.clear();
                    import.revision = nonce();
                    import.error = None;
                    cx.focus("theme-import-save");
                }
                Event::Import(Edit::Resolve(id, keep_both)) if id == import.revision => {
                    let result = import.files().and_then(|files| {
                        choices.import_palettes(&files, &import.review, keep_both)
                    });
                    match result {
                        Ok(()) => return true,
                        Err(message) => import.error = Some(message),
                    }
                }
                _ => {}
            }
            return false;
        }
        match event {
            Event::Back => {
                self.import = None;
                cx.focus("settings-import-theme");
            }
            Event::Import(Edit::Json(text)) => {
                import.revision = nonce();
                import.pending = None;
                import.error = None;
                import.selection = Arc::new(Selection {
                    text,
                    ..Default::default()
                });
            }
            Event::Import(Edit::Choose) if import.pending.is_none() => {
                let id = nonce();
                if cx.pick_files("Choose theme files", move |result| {
                    send_edit(Edit::Picked(id, result.map_err(|_| ())))
                }) {
                    import.pending = Some(id);
                    import.error = None;
                } else {
                    import.error = Some("A file dialog is already open.".into());
                }
            }
            Event::Import(Edit::Picked(id, result)) if import.pending == Some(id) => {
                import.pending = None;
                match result {
                    Err(()) => import.error = Some("The file picker could not be opened.".into()),
                    Ok(paths) if paths.is_empty() => cx.focus(CHOOSE),
                    Ok(paths) if paths.len() > 32 => {
                        import.error = Some("Choose up to 32 theme files at a time.".into())
                    }
                    Ok(paths) => {
                        if cx.submit("theme-import-read", move || {
                            send_edit(Edit::Read(id, Arc::new(read_selection(paths))))
                        }) {
                            import.pending = Some(id);
                        } else {
                            import.error = Some("A theme file is still loading. Try again.".into());
                        }
                    }
                }
            }
            Event::Import(Edit::Read(id, result)) if import.pending == Some(id) => {
                import.pending = None;
                if result.names.is_empty() {
                    import.error = Some(result.errors.join("\n"));
                    cx.focus(CHOOSE);
                } else {
                    import.selection = result;
                    import.id = nonce();
                    import.revision = nonce();
                    cx.focus(if import.selection.themes.is_empty() {
                        JSON
                    } else {
                        "theme-import-save"
                    });
                }
            }
            Event::Import(Edit::Apply(id)) if id == import.revision && import.pending.is_none() => {
                let result = import.files().and_then(|files| {
                    import.review = choices
                        .installed()
                        .iter()
                        .filter(|old| files.iter().any(|file| old.id == file.id))
                        .cloned()
                        .collect();
                    if !import.review.is_empty() {
                        import.revision = nonce();
                        cx.focus("theme-import-cancel");
                        return Ok(false);
                    }
                    if import.selection.themes.is_empty() {
                        choices.change_palette(None, files.first())?;
                    } else {
                        choices.import_palettes(&files, &[], false)?;
                    }
                    Ok(true)
                });
                match result {
                    Ok(done) => return done,
                    Err(message) => import.error = Some(message),
                }
            }
            _ => {}
        }
        false
    }
}

impl Import {
    fn files(&self) -> Result<Vec<theme::Theme>, String> {
        if self.selection.themes.is_empty() {
            parse(&self.selection.text).map(|t| vec![t])
        } else {
            Ok(self.selection.themes.clone())
        }
    }
    fn review_dialog(&self, bounds: Rect) -> Dialog<Action> {
        let width = (bounds.width - 32.).clamp(0., 530.);
        let height = (bounds.height - 44.).clamp(0., 365.);
        let cancel = send(Event::Back);
        let mut content=vec![view::note("theme-review-note","These themes already exist. Keep both to add new copies without changing the originals.")];
        content.push(
            view::note(
                "theme-review-names",
                self.review
                    .iter()
                    .map(|theme| theme.name.as_str())
                    .collect::<Vec<_>>()
                    .join("\n"),
            )
            .height(u16::try_from(self.review.len() * 24).unwrap_or(768)),
        );
        if let Some(message) = &self.error {
            content.push(view::note("theme-review-error", message));
        }
        let body = column([
            heading("theme-review-title", "Existing themes").height(32),
            column(content)
                .gap(10)
                .scroll_y_fit("theme-review-scroll")
                .scroll_label("Existing themes"),
            button(
                "theme-import-copy",
                "Keep both",
                send_edit(Edit::Resolve(self.revision, true)),
            )
            .height(34),
            button(
                "theme-import-replace",
                "Update existing",
                send_edit(Edit::Resolve(self.revision, false)),
            )
            .enabled(self.review.iter().all(|t| !t.managed))
            .height(34),
            button("theme-import-cancel", "Cancel", cancel.clone()).height(34),
        ])
        .gap(10)
        .padding(20)
        .background(appearance::floating())
        .corner_radius(16);
        Dialog {
            bounds: Rect {
                x: (bounds.width - width) / 2.,
                y: (bounds.height - height) / 2.,
                width,
                height,
            },
            body,
            dismiss: cancel,
        }
    }
    pub(super) fn dialog(&self, bounds: Rect) -> Dialog<Action> {
        if !self.review.is_empty() {
            return self.review_dialog(bounds);
        }
        let width = (bounds.width - 32.).clamp(0., 648.);
        let height = (bounds.height - 44.).clamp(0., 504.);
        let selected = &self.selection;
        let busy = self.pending.is_some();
        let batch = !selected.themes.is_empty();
        let mut content = vec![
            label("theme-import-heading", "Theme file").height(22),
            row([
                label("theme-import-label", "Bruhs or VS Code JSON")
                    .control_style(ControlStyle {
                        text: appearance::theme().secondary,
                        wrap_label: true,
                        ..Default::default()
                    })
                    .height(42),
                button(
                    CHOOSE,
                    if busy { "Reading…" } else { "Choose files" },
                    send_edit(Edit::Choose),
                )
                .enabled(!busy)
                .width(128)
                .height(34),
            ])
            .gap(8)
            .center_items()
            .height(42),
        ];
        if let Some(error) = &self.error {
            content.push(view::note("theme-import-error", error).height(64));
        }
        if !selected.errors.is_empty() {
            content.push(
                view::note(
                    "theme-import-skipped",
                    format!(
                        "Skipped {}\n{}",
                        selected.errors.len(),
                        selected.errors.join("\n")
                    ),
                )
                .height(76),
            );
        }
        if batch {
            content.push(view::note(
                "theme-import-summary",
                format!(
                    "Import {} {}. Keep using the current theme.",
                    selected.themes.len(),
                    if selected.themes.len() == 1 {
                        "theme"
                    } else {
                        "themes"
                    }
                ),
            ));
            content.push(
                view::note("theme-import-names", selected.names.join("\n"))
                    .height(u16::try_from(selected.names.len() * 23).unwrap_or(736)),
            );
        } else {
            content.push(
                label(
                    "theme-import-source",
                    selected
                        .names
                        .first()
                        .cloned()
                        .unwrap_or_else(|| "Theme JSON".into()),
                )
                .height(22),
            );
            content.push(
                peel::editor(JSON, "Theme JSON", self.id, &selected.text, |s| {
                    send_edit(Edit::Json(s))
                })
                .control_style(appearance::field_style(
                    true,
                    Some(appearance::theme().window),
                ))
                .height(202),
            );
            content.push(view::note(
                "theme-import-note",
                "Paste a theme or choose files up to 256 KiB each.",
            ));
        }
        let cancel = send(Event::Back);
        let apply = appearance::controls()
            .button(
                "theme-import-save",
                if batch {
                    "Import themes"
                } else {
                    "Import and apply"
                },
                send_edit(Edit::Apply(self.revision)),
                bruhs_ui::controls::ButtonStyle::Primary,
                appearance::floating(),
            )
            .enabled(!busy && (batch || !selected.text.trim().is_empty()));
        let body = column([
            row([heading("theme-import-title", "Import theme")])
                .padding_xy(12, 0)
                .height(32),
            column(content)
                .padding_xy(12, 0)
                .gap(8)
                .scroll_y_fit("theme-import-scroll")
                .scroll_label("Import theme"),
            row([
                button("theme-import-cancel", "Cancel", cancel.clone()),
                apply,
            ])
            .padding_xy(12, 0)
            .gap(8)
            .height(36),
        ])
        .padding_xy(8, 20)
        .gap(12)
        .background(appearance::floating())
        .corner_radius(16);
        Dialog {
            bounds: Rect {
                x: (bounds.width - width) / 2.,
                y: (bounds.height - height) / 2.,
                width,
                height,
            },
            body,
            dismiss: cancel,
        }
    }
}
