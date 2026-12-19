//! Terminal tab naming.

/// Tab title for a session: the project name, else the folder name, else
/// `Home`.
pub fn terminal_title(cwd: Option<&str>, project_name: Option<&str>) -> String {
    if let Some(name) = project_name.filter(|n| !n.trim().is_empty()) {
        return name.to_string();
    }
    match cwd
        .map(|c| c.trim_end_matches('/'))
        .filter(|c| !c.is_empty())
    {
        Some(c) => c.rsplit('/').next().unwrap_or(c).to_string(),
        None => "Home".to_string(),
    }
}

#[cfg(test)]
mod tests;
