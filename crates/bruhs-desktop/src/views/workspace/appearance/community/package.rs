use super::super::{
    import::{pair_variants, unique_names},
    library::FileExt as _,
    vscode,
};
use super::{
    check_license, jsonc, limits, manifest_themes, theme_id, Extension, InstalledTheme, FILE_LIMIT,
};
use serde_json::{Map, Value};
use std::{
    collections::{HashMap, HashSet},
    io::{Cursor, Read},
    path::PathBuf,
    sync::Arc,
};
use zip::ZipArchive;

type Archive<'a> = ZipArchive<Cursor<&'a [u8]>>;

fn relative_path(path: &str, parent: &str) -> Result<String, String> {
    let normalized = path.replace('\\', "/");
    if normalized.len() > 1024
        || normalized.contains('\0')
        || normalized.starts_with('/')
        || normalized.as_bytes().get(1) == Some(&b':')
    {
        return Err("Invalid path in the extension.".into());
    }
    let mut parts: Vec<_> = parent.split('/').collect();
    parts.pop();
    for part in normalized.split('/') {
        match part {
            "." | "" => {}
            ".." if parts.len() > 1 => {
                parts.pop();
            }
            ".." => return Err("Theme path escapes the extension.".into()),
            _ => parts.push(part),
        }
    }
    Ok(parts.join("/"))
}

fn read_json(zip: &mut Archive<'_>, path: &str) -> Result<Value, String> {
    let entry = zip
        .by_name(path)
        .map_err(|_| format!("Missing {path} in the extension."))?;
    if entry.size() > FILE_LIMIT as u64 {
        return Err(format!("{path} is too large."));
    }
    let mut buf = Vec::new();
    entry
        .take(FILE_LIMIT as u64 + 1)
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    if buf.len() > FILE_LIMIT {
        return Err(format!("{path} is too large."));
    }
    jsonc(&buf)
}

fn color_layers(zip: &mut Archive<'_>, root: &str) -> Result<Vec<Map<String, Value>>, String> {
    let mut path = root.to_owned();
    let mut visited = HashSet::new();
    let mut layers = Vec::new();
    loop {
        if visited.len() >= limits::INCLUDE_DEPTH || !visited.insert(path.clone()) {
            return Err("Theme includes are cyclic or nested too deeply.".into());
        }
        let mut document = read_json(zip, &path)?;
        if let Some(colors) = document.get_mut("colors").and_then(Value::as_object_mut) {
            colors.retain(|_, value| value.as_str().is_some_and(|s| s.len() <= 128));
            layers.push(std::mem::take(colors));
        }
        let Some(parent) = document["include"].as_str() else {
            return Ok(layers);
        };
        path = relative_path(parent, &path)?;
    }
}

// Bound the central directory before the ZIP reader allocates its index.
// Open VSX themes use ordinary single-disk VSIX archives.
fn check_directory(bytes: &[u8]) -> Result<(), String> {
    const FOOTER: usize = 22;
    let start = bytes.len().saturating_sub(FOOTER + u16::MAX as usize);
    let footer = (start..=bytes.len().saturating_sub(FOOTER))
        .rev()
        .find_map(|at| {
            let tail = bytes.get(at..)?;
            if tail.len() < FOOTER || !tail.starts_with(b"PK\x05\x06") {
                return None;
            }
            let comment = usize::from(u16::from_le_bytes([tail[20], tail[21]]));
            (FOOTER + comment == tail.len()).then_some((at, tail))
        })
        .ok_or("The extension has no readable ZIP directory.")?;
    let (end, tail) = footer;
    let count = u16::from_le_bytes([tail[10], tail[11]]);
    let length = u32::from_le_bytes([tail[12], tail[13], tail[14], tail[15]]) as usize;
    let start = u32::from_le_bytes([tail[16], tail[17], tail[18], tail[19]]) as usize;
    if usize::from(count) > limits::ENTRIES
        || tail[4..8] != [0; 4]
        || start.checked_add(length) != Some(end)
    {
        return Err("The extension exceeds the supported ZIP directory limits.".into());
    }
    Ok(())
}

fn inflates_too_far(size: u64, compressed: u64) -> bool {
    size > limits::RATIO_GRACE && size > compressed.saturating_mul(limits::RATIO)
}

pub(super) fn convert(ext: &Extension, bytes: &[u8]) -> Result<Vec<Arc<InstalledTheme>>, String> {
    check_directory(bytes)?;
    let mut zip = ZipArchive::new(Cursor::new(bytes))
        .map_err(|e| format!("Could not open the extension. {e}"))?;
    if zip.len() > limits::ENTRIES {
        return Err("The extension contains too many files.".into());
    }
    let mut expanded = 0u64;
    for index in 0..zip.len() {
        let entry = zip.by_index_raw(index).map_err(|e| e.to_string())?;
        relative_path(&entry.name().map_err(|e| e.to_string())?, "extension/")?;
        expanded = expanded.saturating_add(entry.size());
        if expanded > limits::EXPANDED || inflates_too_far(entry.size(), entry.compressed_size()) {
            return Err("The extension exceeds the supported package limits.".into());
        }
    }
    let manifest = read_json(&mut zip, "extension/package.json")?;
    let identity = format!(
        "{}.{}",
        manifest["publisher"].as_str().unwrap_or(""),
        manifest["name"].as_str().unwrap_or("")
    );
    if !identity.eq_ignore_ascii_case(&ext.id)
        || manifest["version"].as_str() != Some(&ext.version)
        || !check_license(&manifest, &ext.license)
    {
        return Err(
            "The package does not match the selected extension, version, or license.".into(),
        );
    }
    let themes = manifest_themes(&manifest)?;
    if themes.len() > limits::THEMES {
        return Err("The extension contains too many themes.".into());
    }
    let id = ext.id.to_lowercase();
    let mut seen_paths = HashMap::<String, usize>::new();
    let mut ids = Vec::new();
    let mut parsed = Vec::new();
    for item in themes {
        let path = relative_path(
            item["path"].as_str().ok_or("Missing theme path.")?,
            "extension/",
        )?;
        let layers = color_layers(&mut zip, &path)?;
        let label = item["label"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&ext.name);
        let mode = match item["uiTheme"].as_str() {
            Some("vs") => "light",
            Some("vs-dark") => "dark",
            Some("hc-black") => "hc-black",
            Some("hc-light") => "hc-light",
            _ => "",
        };
        let file = vscode::from_workbench(vscode::display_name(label), mode, |key| {
            layers.iter().find_map(|colors| colors.get(key)?.as_str())
        })?;
        let theme = InstalledTheme::try_from(file)?;
        let count = seen_paths.entry(path.clone()).or_default();
        let key = if *count == 0 {
            path.clone()
        } else {
            format!("{path}\0{count}")
        };
        *count += 1;
        ids.push(theme_id(&id, &key));
        parsed.push((PathBuf::from(path), theme));
    }
    let mut themes = unique_names(parsed);
    for (theme, key) in themes.iter_mut().zip(ids) {
        theme.file.id = key;
    }
    let paired = pair_variants(themes, |a, b| {
        let mut ids = [a, b];
        ids.sort();
        theme_id(&id, &ids.join(":"))
    });
    let mut distinct = HashSet::new();
    let mut length = 0;
    let label: String = ext
        .name
        .chars()
        .take_while(|ch| {
            length += ch.len_utf16();
            length <= 48
        })
        .collect();
    paired
        .into_iter()
        .map(|mut t| {
            if !distinct.insert(t.file.id.clone()) {
                return Err("The collection contains duplicate themes.".into());
            }
            t.file.set_collection(&ext.collection, &label);
            Ok(Arc::new(t))
        })
        .collect()
}

#[cfg(test)]
mod tests;
