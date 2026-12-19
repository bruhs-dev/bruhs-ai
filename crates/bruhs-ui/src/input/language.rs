//! Language names, fence aliases, and theme-aware marks for the code picker.
#[cfg(feature = "gpui")]
use crate::{
    badge::{badge, BadgeTone},
    theme,
    zoom::px,
};
use bruhs_models::syntax;
#[cfg(feature = "gpui")]
use gpui::*;

pub struct Language {
    pub id: &'static str,
    pub label: &'static str,
    pub tag: &'static str,
}

impl Language {
    pub fn badge(&self, dark: bool) -> (&'static str, u32) {
        use crate::tokens::{ThemeFamily, ThemeMode};
        let mode = if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        (self.tag, ThemeFamily::Bruhs.palette(mode).text[0])
    }
}

const fn choice(id: &'static str, label: &'static str, tag: &'static str) -> Language {
    Language { id, label, tag }
}

pub const LANGUAGES: &[Language] = &[
    choice("", "Plain text", "txt"),
    choice("asm", "Assembly", "asm"),
    choice("bash", "Bash", "sh"),
    choice("c", "C", "c"),
    choice("csharp", "C#", "cs"),
    choice("cpp", "C++", "cpp"),
    choice("css", "CSS", "css"),
    choice("dart", "Dart", "dart"),
    choice("diff", "Diff", "diff"),
    choice("dockerfile", "Dockerfile", "docker"),
    choice("elixir", "Elixir", "ex"),
    choice("go", "Go", "go"),
    choice("graphql", "GraphQL", "gql"),
    choice("haskell", "Haskell", "hs"),
    choice("html", "HTML", "html"),
    choice("java", "Java", "java"),
    choice("javascript", "JavaScript", "js"),
    choice("json", "JSON", "json"),
    choice("jsx", "JSX", "jsx"),
    choice("kotlin", "Kotlin", "kt"),
    choice("lua", "Lua", "lua"),
    choice("markdown", "Markdown", "md"),
    choice("php", "PHP", "php"),
    choice("powershell", "PowerShell", "ps1"),
    choice("python", "Python", "py"),
    choice("r", "R", "r"),
    choice("ruby", "Ruby", "rb"),
    choice("rust", "Rust", "rs"),
    choice("scala", "Scala", "scala"),
    choice("scss", "SCSS", "scss"),
    choice("sql", "SQL", "sql"),
    choice("svelte", "Svelte", "svelte"),
    choice("swift", "Swift", "swift"),
    choice("toml", "TOML", "toml"),
    choice("tsx", "TSX", "tsx"),
    choice("typescript", "TypeScript", "ts"),
    choice("vue", "Vue", "vue"),
    choice("xml", "XML", "xml"),
    choice("yaml", "YAML", "yml"),
    choice("zig", "Zig", "zig"),
];

pub fn language(tag: &str) -> Option<&'static Language> {
    if tag.is_empty()
        || ["txt", "text", "plaintext"]
            .iter()
            .any(|name| tag.eq_ignore_ascii_case(name))
    {
        return LANGUAGES.first();
    }
    let id = syntax::canonical_language(tag)?;
    LANGUAGES.iter().find(|item| item.id == id)
}

#[cfg(feature = "gpui")]
pub fn mark(id: &str) -> AnyElement {
    let tag = language(id).map_or("?", |item| item.tag);
    badge(tag, BadgeTone::Neutral)
        .px(px(4.))
        .py_0()
        .line_height(px(14.))
        .bg(theme::longan_800())
        .text_color(theme::rambutan_100())
        .into_any_element()
}

#[cfg(test)]
mod tests;
