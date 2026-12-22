use super::*;
use crate::projects::art::Artwork;

pub(in crate::dock::settings::code) const OPEN: Key = "choose-project-emoji";
pub(in crate::dock::settings::code) const INPUT: Key = "custom-project-emoji";
pub(in crate::dock::settings::code) const IMAGE: Key = "choose-project-image";
pub(super) const LOAD: Key = "project-icon-read";
pub(in crate::dock::settings::code) const SAMPLES: [(&str, &str); 8] = [
    ("project-icon-peach", "🍑"),
    ("project-icon-kiwi", "🥝"),
    ("project-icon-wrench", "🔧"),
    ("project-icon-seedling", "🌱"),
    ("project-icon-laptop", "💻"),
    ("project-icon-art", "🎨"),
    ("project-icon-books", "📚"),
    ("project-icon-rocket", "🚀"),
];

#[derive(Clone)]
pub(crate) enum Command {
    Toggle(u64),
    Type(String),
    Apply(u64),
    Sample(u64, &'static str),
    Reset(u64),
    Image(u64),
    Picked(u64, Result<Vec<PathBuf>, String>),
    Converted(u64, Result<Arc<[u8]>, String>),
}

pub(in crate::dock::settings::code) struct Editor {
    pub(in crate::dock::settings::code) generation: u64,
    pub(in crate::dock::settings::code) text: String,
    pub(in crate::dock::settings::code) error: Option<String>,
    pub(in crate::dock::settings::code) loading: bool,
}

pub(in crate::dock::settings::code) fn command(cmd: Command) -> Action {
    action(Event::Icon(cmd))
}

impl Detail {
    pub(super) fn edit_icon(&mut self, app: &mut Sidebar, cmd: Command, cx: &mut Context<Action>) {
        use Command::*;
        let writable = self.writable(app) && !self.busy() && !self.choosing;
        let Some(editor) = &mut self.icon else {
            if writable && matches!(cmd, Toggle(id) if id == self.first) {
                app.dock.code.project_generation += 1;
                self.icon = Some(Editor {
                    generation: app.dock.code.project_generation,
                    text: String::new(),
                    error: None,
                    loading: false,
                });
                cx.focus(INPUT);
            }
            return;
        };
        let generation = editor.generation;
        if matches!(cmd, Toggle(id) if id == generation) {
            cx.cancel(LOAD);
            self.icon = None;
            cx.focus(if writable { OPEN } else { BACK });
            return;
        }
        if !writable {
            return;
        }
        let chosen = match cmd {
            Picked(id, paths) if id == generation && editor.loading => {
                let path = match paths {
                    Ok(paths) if paths.is_empty() => {
                        editor.loading = false;
                        cx.focus(IMAGE);
                        return;
                    }
                    Ok(mut paths) if paths.len() == 1 => paths.pop().expect("one image"),
                    _ => {
                        editor.error = Some("Choose one image file.".into());
                        editor.loading = false;
                        cx.focus(IMAGE);
                        return;
                    }
                };
                let Some(host) = app.dock.code.host.clone() else {
                    editor.error = Some("Project image import is unavailable.".into());
                    editor.loading = false;
                    return;
                };
                cx.latest(LOAD, move || {
                    let result = host.project_image(&path).and_then(|bytes| {
                        if bytes.len() <= 75_000 && peel::RowMark::accepts_thumbnail(&bytes) {
                            Ok(bytes.into())
                        } else {
                            Err("Invalid project thumbnail.".into())
                        }
                    });
                    command(Converted(id, result))
                });
                return;
            }
            Converted(id, result) if id == generation && editor.loading => match result {
                Ok(bytes) => Some(Artwork::Png(bytes)),
                Err(error) => {
                    editor.loading = false;
                    editor.error = Some(error);
                    cx.focus(IMAGE);
                    return;
                }
            },
            _ if editor.loading => return,
            Type(text) => {
                editor.text = text;
                editor.error = None;
                return;
            }
            Apply(id) if id == generation => {
                let value = editor.text.trim();
                if !bruhs_models::logic::text::project_symbol(value) {
                    editor.error = Some("Choose one emoji or symbol.".into());
                    cx.focus(INPUT);
                    return;
                }
                Some(Artwork::Emoji(value.to_owned()))
            }
            Sample(id, symbol) if id == generation && SAMPLES.iter().any(|(_, s)| *s == symbol) => {
                Some(Artwork::Emoji(symbol.to_owned()))
            }
            Reset(id) if id == generation && app.project_marks.saved.contains_key(&self.path) => {
                None
            }
            Image(id) if id == generation && app.dock.code.host.is_some() => {
                editor.loading = cx.pick_files("Choose project icon", move |paths| {
                    command(Picked(id, paths.map_err(|e| e.to_string())))
                });
                editor.error = (!editor.loading).then(|| "Finish choosing a file first.".into());
                return;
            }
            _ => return,
        };
        self.icon = None;
        if app.project_marks.saved.get(&self.path) != chosen.as_ref() {
            let reset = chosen.is_none();
            app.project_marks.set(&self.path, chosen);
            app.refresh();
            if reset {
                app.check_project_icons(cx);
            }
            app.schedule_checkpoint(cx, false);
        }
        cx.focus(OPEN);
    }
}
