use super::*;

fn write_skill(root: &Path, dir: &str, body: &str) {
    let folder = root.join(dir);
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("SKILL.md"), body).unwrap();
}

#[test]
fn home_wins_a_name_clash_and_the_query_is_a_contains_match() {
    let tmp = bruhs_os::temp::tempdir().unwrap();
    let home = tmp.path().join("home");
    let project = tmp.path().join("project");
    write_skill(
        &home.join(".claude").join("skills"),
        "review",
        "---\nname: review\ndescription: \"from home\"\n---\n",
    );
    write_skill(
        &project.join(".claude").join("skills"),
        "review",
        "---\nname: review\ndescription: from project\n---\n",
    );
    write_skill(
        &project.join(".claude").join("skills"),
        "ship",
        "---\nname: ship-it\ndescription: send it\n---\n",
    );
    let listed = list_skills(AgentProvider::Claude, Some(&home), Some(&project), "rev");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "review");
    assert_eq!(listed[0].description, "from home");
    let all = list_skills(AgentProvider::Claude, Some(&home), Some(&project), "");
    assert_eq!(
        all.iter()
            .map(|skill| skill.name.as_str())
            .collect::<Vec<_>>(),
        vec!["review", "ship-it"]
    );
}

#[cfg(unix)]
#[test]
fn symlinks_are_skipped_and_codex_reads_agents_skills() {
    let tmp = bruhs_os::temp::tempdir().unwrap();
    let home = tmp.path().join("home");
    let project = tmp.path().join("project");
    let outside = tmp.path().join("outside");
    write_skill(&outside, "secret", "---\nname: secret\n---\n");
    let codex = project.join(".codex").join("skills");
    fs::create_dir_all(&codex).unwrap();
    std::os::unix::fs::symlink(outside.join("secret"), codex.join("secret")).unwrap();
    write_skill(
        &project.join(".agents").join("skills"),
        "local",
        "---\nname: local\ndescription: in the repo\n---\n",
    );
    let listed = list_skills(AgentProvider::Codex, Some(&home), Some(&project), "");
    assert_eq!(
        listed
            .iter()
            .map(|skill| skill.name.as_str())
            .collect::<Vec<_>>(),
        vec!["local"]
    );
}

#[test]
fn a_missing_name_uses_the_directory() {
    let tmp = bruhs_os::temp::tempdir().unwrap();
    let home = tmp.path().join("home");
    write_skill(
        &home.join(".claude").join("skills"),
        "plain",
        "no frontmatter\n",
    );
    let listed = list_skills(AgentProvider::Claude, Some(&home), None, "");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "plain");
    assert_eq!(listed[0].description, "");
}
