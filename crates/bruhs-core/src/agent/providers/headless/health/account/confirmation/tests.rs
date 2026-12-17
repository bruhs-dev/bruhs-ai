use super::*;
use crate::secret_sources::{Binding, Source};
use bruhs_models::agent_extensions::AcpVariable;
use std::collections::HashMap;

fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
    let map: HashMap<String, OsString> = pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), OsString::from(v)))
        .collect();
    move |name| map.get(name).cloned()
}

fn agent(command: &str) -> AcpInstance {
    let mut agent = AcpInstance::kiro("demo".into(), "Demo".into(), command);
    agent.driver = None;
    agent.args = vec!["acp".into()];
    agent
}

fn write_program(dir: &Path, name: &str, body: &str) -> PathBuf {
    // Installers swap in a new file rather than editing the old one.
    let staged = dir.join(format!("{name}.new"));
    std::fs::write(&staged, body).expect("stage program");
    let path = dir.join(name);
    std::fs::rename(&staged, &path).expect("install program");
    path
}

#[test]
fn unix_profile_resolves_home_and_xdg_defaults() {
    let home = PathBuf::from("/home/ada");
    assert_eq!(
        profile_dirs(Platform::Unix, &env(&[("HOME", "/home/ada")])),
        [
            home.clone(),
            home.join(".config"),
            home.join(".local").join("share")
        ]
    );
    // The XDG spec says relative values are invalid and must be ignored.
    assert_eq!(
        profile_dirs(
            Platform::Unix,
            &env(&[
                ("HOME", "/home/ada"),
                ("XDG_CONFIG_HOME", "/srv/config"),
                ("XDG_DATA_HOME", "relative/data"),
                ("XDG_STATE_HOME", "/srv/state"),
            ])
        ),
        [
            home.clone(),
            PathBuf::from("/srv/config"),
            home.join(".local").join("share")
        ]
    );
    assert_eq!(
        profile_dirs(
            Platform::Unix,
            &env(&[("HOME", ""), ("XDG_CONFIG_HOME", "/srv/config")])
        ),
        [PathBuf::from("/srv/config")]
    );
}

#[test]
fn windows_profile_resolves_roaming_and_local_app_data() {
    let home = PathBuf::from(r"C:\Users\ada");
    assert_eq!(
        profile_dirs(Platform::Windows, &env(&[("USERPROFILE", r"C:\Users\ada")])),
        [
            home.clone(),
            home.join("AppData").join("Roaming"),
            home.join("AppData").join("Local")
        ]
    );
    assert_eq!(
        profile_dirs(
            Platform::Windows,
            &env(&[
                ("USERPROFILE", r"C:\Users\ada"),
                ("APPDATA", r"D:\Roaming"),
                ("HOME", "/ignored"),
            ])
        ),
        [
            home.clone(),
            PathBuf::from(r"D:\Roaming"),
            home.join("AppData").join("Local")
        ]
    );
}

#[test]
fn a_plain_launch_variable_overrides_the_inherited_one() {
    let mut agent = agent("/bin/demo");
    let inherited = env(&[("HOME", "/home/ada"), ("PATH", "/usr/bin")]);
    agent.environment.insert(
        "HOME".into(),
        AcpVariable::Plain {
            value: "/sandbox".into(),
        },
    );
    assert_eq!(
        launch_variable(&agent, &inherited, "HOME"),
        Some("/sandbox".into())
    );
    assert_eq!(
        launch_variable(&agent, &inherited, "PATH"),
        Some("/usr/bin".into())
    );
}

#[test]
fn the_fingerprint_is_stable_and_ignores_unrelated_variables() {
    let agent = agent("/bin/demo");
    let secrets = SecretSources::default();
    let base = env(&[("HOME", "/home/ada")]);
    let first = fingerprint(&agent, &secrets, &base).expect("fingerprint");
    assert_eq!(
        fingerprint(&agent, &secrets, &base).expect("fingerprint"),
        first
    );
    let unrelated = env(&[("HOME", "/home/ada"), ("TERM", "xterm"), ("LANG", "C")]);
    assert_eq!(
        fingerprint(&agent, &secrets, &unrelated).expect("fingerprint"),
        first
    );
}

#[test]
fn the_fingerprint_follows_args_environment_secrets_and_profile() {
    let base_agent = agent("/bin/demo");
    let secrets = SecretSources::default();
    let home = env(&[("HOME", "/home/ada")]);
    let base = fingerprint(&base_agent, &secrets, &home).expect("fingerprint");

    let mut args = base_agent.clone();
    args.args.push("--profile=work".into());
    assert_ne!(fingerprint(&args, &secrets, &home).expect("args"), base);

    let mut variables = base_agent.clone();
    variables.environment.insert(
        "DEMO_REGION".into(),
        AcpVariable::Plain { value: "eu".into() },
    );
    assert_ne!(
        fingerprint(&variables, &secrets, &home).expect("environment"),
        base
    );

    let mut bound = SecretSources::default();
    bound.sources.insert(
        "vault".into(),
        Source {
            name: "Vault".into(),
            account: "ada@example.com".into(),
        },
    );
    bound.bindings.push(Binding {
        target: "acp/demo".into(),
        variable: "DEMO_KEY".into(),
        source: "vault".into(),
        reference: "op://Private/demo/key".into(),
    });
    let with_secret = fingerprint(&base_agent, &bound, &home).expect("secret");
    assert_ne!(with_secret, base);
    bound.bindings[0].reference = "op://Private/demo/other".into();
    assert_ne!(
        fingerprint(&base_agent, &bound, &home).expect("secret"),
        with_secret
    );

    let other_user = env(&[("HOME", "/home/grace")]);
    assert_ne!(
        fingerprint(&base_agent, &secrets, &other_user).expect("profile"),
        base
    );
    let moved_config = env(&[("HOME", "/home/ada"), ("XDG_CONFIG_HOME", "/srv/config")]);
    assert_ne!(
        fingerprint(&base_agent, &secrets, &moved_config).expect("profile"),
        base
    );
}

#[test]
fn replacing_the_executable_file_makes_the_fingerprint_stale() {
    let dir = bruhs_os::temp::tempdir().expect("tempdir");
    let program = write_program(dir.path(), "demo-agent", "release 1");
    let agent = agent(program.to_str().expect("utf-8 path"));
    let secrets = SecretSources::default();
    let home = env(&[("HOME", "/home/ada")]);
    let before = fingerprint(&agent, &secrets, &home).expect("fingerprint");
    write_program(dir.path(), "demo-agent", "release 2, a longer build");
    assert_ne!(
        fingerprint(&agent, &secrets, &home).expect("fingerprint"),
        before
    );
}

#[test]
fn a_bare_program_name_resolves_on_the_launch_path() {
    let dir = bruhs_os::temp::tempdir().expect("tempdir");
    write_program(dir.path(), "demo-agent", "release 1");
    let agent = agent("demo-agent");
    let secrets = SecretSources::default();
    let path = dir.path().to_str().expect("utf-8 path").to_owned();
    let launch = move |name: &str| match name {
        "PATH" => Some(OsString::from(&path)),
        "HOME" => Some(OsString::from("/home/ada")),
        _ => None,
    };
    let before = fingerprint(&agent, &secrets, &launch).expect("fingerprint");
    write_program(dir.path(), "demo-agent", "release 2, a longer build");
    assert_ne!(
        fingerprint(&agent, &secrets, &launch).expect("fingerprint"),
        before
    );
}

#[cfg(unix)]
#[test]
fn retargeting_a_linked_executable_makes_the_fingerprint_stale() {
    let dir = bruhs_os::temp::tempdir().expect("tempdir");
    let first = write_program(dir.path(), "agent-1.0", "release 1");
    let second = write_program(dir.path(), "agent-2.0", "release 1");
    let link = dir.path().join("demo-agent");
    std::os::unix::fs::symlink(&first, &link).expect("link");
    let agent = agent(link.to_str().expect("utf-8 path"));
    let secrets = SecretSources::default();
    let home = env(&[("HOME", "/home/ada")]);
    let before = fingerprint(&agent, &secrets, &home).expect("fingerprint");
    std::fs::remove_file(&link).expect("unlink");
    std::os::unix::fs::symlink(&second, &link).expect("relink");
    assert_ne!(
        fingerprint(&agent, &secrets, &home).expect("fingerprint"),
        before
    );
}

#[test]
fn a_confirmation_saved_under_another_binding_reads_as_signed_out() {
    let dir = bruhs_os::temp::tempdir().expect("tempdir");
    let path = dir.path().join("acp-auth").join("demo");
    let saved = Confirmation::at(path.clone(), "old binding".into());
    saved.set(true).expect("save");
    assert!(saved.confirmed());
    let current = Confirmation::at(path.clone(), "new binding".into());
    assert!(!current.confirmed());
    // Signing out under a new binding leaves the stale file for the next sign-in.
    current.set(false).expect("clear");
    assert!(path.exists());
    current.set(true).expect("save");
    assert!(current.confirmed());
    assert!(!saved.confirmed());
}
