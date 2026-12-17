use bruhs_core::whiteboard::source_fingerprint;
use bruhs_models::whiteboard::Source;
use std::{collections::HashMap, path::Path};

pub(super) fn check(project: &str, mut sources: Vec<Source>) -> Result<Vec<Source>, String> {
    let root = Path::new(project);
    if !root.is_absolute()
        || !root
            .canonicalize()
            .is_ok_and(|path| path == root && path.is_dir())
    {
        return Err("Project folder changed or is unavailable. Choose the folder again.".into());
    }
    let mut hashes = HashMap::new();
    sources.retain_mut(|source| {
        let digest = hashes.entry(source.path.clone()).or_insert_with(|| {
            if cfg!(windows) && source.path.contains(':') {
                return None;
            }
            source_fingerprint(root, &source.path).ok()
        });
        let stale = digest.as_deref() != Some(source.sha256.as_str());
        let changed = source.stale != stale;
        source.stale = stale;
        changed
    });
    Ok(sources)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bruhs_os::temp::tempdir;
    use std::fs;

    fn record(id: &str, path: &str, hash: &str, stale: bool) -> Source {
        Source {
            id: id.into(),
            path: path.into(),
            sha256: hash.into(),
            mermaid: Some("graph LR\n  A --> B".into()),
            stale,
        }
    }

    #[test]
    fn drift_and_recovery_only_change_staleness_without_rebasing_or_rewriting() {
        let folder = tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        let project = root.to_str().unwrap();
        fs::create_dir(root.join("src")).unwrap();
        let path = "src/diagram.md";
        fs::write(root.join(path), "before").unwrap();
        let before = source_fingerprint(&root, path).unwrap();
        fs::write(root.join(path), "after").unwrap();
        let after = source_fingerprint(&root, path).unwrap();
        let checked = check(
            project,
            vec![
                record("old", path, &before, false),
                record("current", path, &after, false),
                record("stale", path, &before, true),
                record("recovered", path, &after, true),
            ],
        )
        .unwrap();
        assert_eq!(
            checked,
            [
                record("old", path, &before, true),
                record("recovered", path, &after, false),
            ]
        );
        assert!(check(project, checked).unwrap().is_empty());
        assert_eq!(fs::read(root.join(path)).unwrap(), b"after");
    }

    #[test]
    fn missing_nonfiles_and_outside_paths_cannot_match_the_expected_digest() {
        let folder = tempdir().unwrap();
        let base = folder.path().canonicalize().unwrap();
        let root = base.join("project");
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("directory")).unwrap();
        let outside = base.join("other.md");
        fs::write(&outside, "outside").unwrap();
        let hash = source_fingerprint(&base, "other.md").unwrap();
        for path in [
            "missing.md",
            "directory",
            "../other.md",
            outside.to_str().unwrap(),
            "C:/other.md",
            r"..\other.md",
        ] {
            let result = check(
                root.to_str().unwrap(),
                vec![record("item", path, &hash, false)],
            )
            .unwrap();
            assert_eq!(result, [record("item", path, &hash, true)]);
        }
        for project in ["", ".", "project", outside.to_str().unwrap()] {
            assert!(check(project, vec![record("item", "other.md", &hash, false)]).is_err());
        }
    }

    #[cfg(unix)]
    #[test]
    fn file_directory_and_project_symlinks_do_not_redirect_fingerprints() {
        use std::os::unix::fs::symlink;
        let folder = tempdir().unwrap();
        let base = folder.path().canonicalize().unwrap();
        let root = base.join("project");
        let outside = base.join("other");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("source.md"), "matching content").unwrap();
        let hash = source_fingerprint(&outside, "source.md").unwrap();
        symlink(outside.join("source.md"), root.join("link.md")).unwrap();
        symlink(&outside, root.join("link")).unwrap();
        for path in ["link.md", "link/source.md"] {
            assert_eq!(
                check(
                    root.to_str().unwrap(),
                    vec![record("linked", path, &hash, false)]
                )
                .unwrap(),
                [record("linked", path, &hash, true)]
            );
        }
        fs::rename(&root, base.join("original")).unwrap();
        symlink(&outside, &root).unwrap();
        assert!(check(
            root.to_str().unwrap(),
            vec![record("linked", "source.md", &hash, false)]
        )
        .is_err());
    }
}
