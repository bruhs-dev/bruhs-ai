use super::*;

#[test]
fn markers_strip_shell_noise() {
    let out = format!("welcome!\n{MARKER}/a:/b{MARKER}bye");
    assert_eq!(between_markers(&out), Some("/a:/b"));
    assert_eq!(between_markers("no markers"), None);
    assert_eq!(between_markers(&format!("{MARKER}{MARKER}")), None);
}

#[test]
fn merge_puts_login_first_and_dedupes() {
    let merged = merge(
        Some("/opt/homebrew/bin:/usr/bin:relative"),
        "/usr/bin:/bin:",
        Some(Path::new("/Users/me")),
    );
    let parts: Vec<&str> = merged.split(':').collect();
    assert_eq!(&parts[..3], ["/opt/homebrew/bin", "/usr/bin", "/bin"]);
    assert!(parts.contains(&"/Users/me/.local/bin"));
    assert!(parts.contains(&"/usr/local/bin"));
    assert!(!parts.contains(&"relative"));
    assert_eq!(
        parts.iter().filter(|p| **p == "/opt/homebrew/bin").count(),
        1
    );
}

#[test]
fn merge_without_a_login_shell_keeps_the_current_path() {
    let merged = merge(None, "/usr/bin:/bin", None);
    assert!(merged.starts_with("/usr/bin:/bin:"));
}
