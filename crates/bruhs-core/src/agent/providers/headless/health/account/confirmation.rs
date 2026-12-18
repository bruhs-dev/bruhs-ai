use bruhs_models::agent_extensions::{same_environment_name, AcpInstance, AcpVariable};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    ffi::OsString,
    io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::secret_sources::{Binding, SecretSources};

const SCHEME: &str = "bruhs.acp.sign-in.v2";

#[derive(Clone, Copy)]
pub(super) enum Platform {
    #[cfg_attr(
        all(windows, not(test)),
        expect(dead_code, reason = "tests resolve both conventions")
    )]
    Unix,
    #[cfg_attr(
        all(not(windows), not(test)),
        expect(dead_code, reason = "tests resolve both conventions")
    )]
    Windows,
}
impl Platform {
    #[cfg(not(windows))]
    pub(super) const CURRENT: Self = Self::Unix;
    #[cfg(windows)]
    pub(super) const CURRENT: Self = Self::Windows;
}

pub(super) struct Confirmation {
    path: PathBuf,
    binding: String,
}
impl Confirmation {
    pub(super) fn new(instance: &AcpInstance) -> io::Result<Self> {
        let id = Sha256::digest(instance.id.as_bytes());
        let secrets = crate::secret_sources::load()?;
        let path = crate::agent_extensions::directory()?
            .join("acp-auth")
            .join(format!("{id:x}"));
        Ok(Self::at(
            path,
            fingerprint(instance, &secrets, &|name| std::env::var_os(name))?,
        ))
    }
    fn at(path: PathBuf, binding: String) -> Self {
        Self { path, binding }
    }
    pub(super) fn lock(&self) -> io::Result<std::fs::File> {
        crate::agent_extensions::private_directory(self.path.parent().expect("auth directory"))?;
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.path.with_extension("lock"))?;
        file.try_lock().map_err(|e| match e {
            std::fs::TryLockError::WouldBlock => io::Error::other(
                "This provider is already signing in or out. Wait for it to finish, then try again.",
            ),
            std::fs::TryLockError::Error(e) => e,
        })?;
        Ok(file)
    }
    pub(super) fn confirmed(&self) -> bool {
        std::fs::read_to_string(&self.path).is_ok_and(|saved| saved == self.binding)
    }
    pub(super) fn set(&self, signed_in: bool) -> io::Result<()> {
        if !signed_in {
            if self.confirmed() {
                std::fs::remove_file(&self.path)?;
            }
            return Ok(());
        }
        use std::io::Write;
        let dir = self.path.parent().expect("auth directory");
        crate::agent_extensions::private_directory(dir)?;
        let mut file = bruhs_os::temp::NamedTempFile::new_in(dir)?;
        file.write_all(self.binding.as_bytes())?;
        file.persist(&self.path)?;
        Ok(())
    }
}

pub(super) fn launch_variable(
    instance: &AcpInstance,
    inherited: &dyn Fn(&str) -> Option<OsString>,
    name: &str,
) -> Option<OsString> {
    match instance
        .environment
        .iter()
        .find(|(key, _)| same_environment_name(key, name))
    {
        Some((_, AcpVariable::Plain { value })) => Some(value.into()),
        Some(_) => None,
        None => inherited(name),
    }
}

pub(super) fn profile_dirs(
    platform: Platform,
    launch: &dyn Fn(&str) -> Option<OsString>,
) -> Vec<PathBuf> {
    let set = |name: &str| launch(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let under = |base: &Option<PathBuf>, parts: &[&str]| {
        base.as_ref().map(|base| {
            parts
                .iter()
                .fold(base.clone(), |path, part| path.join(part))
        })
    };
    let (home, first, second) = match platform {
        Platform::Unix => {
            let home = set("HOME");
            let xdg = |name: &str, default: &[&str]| {
                set(name)
                    .filter(|path| is_unix_absolute_on_any_host(path))
                    .or_else(|| under(&home, default))
            };
            let config = xdg("XDG_CONFIG_HOME", &[".config"]);
            let data = xdg("XDG_DATA_HOME", &[".local", "share"]);
            (home, config, data)
        }
        Platform::Windows => {
            let home = set("USERPROFILE");
            let folder = |name: &str, default: &[&str]| set(name).or_else(|| under(&home, default));
            let roaming = folder("APPDATA", &["AppData", "Roaming"]);
            let local = folder("LOCALAPPDATA", &["AppData", "Local"]);
            (home, roaming, local)
        }
    };
    [home, first, second].into_iter().flatten().collect()
}

#[derive(Serialize)]
struct Inputs<'a> {
    scheme: &'static str,
    program: Program,
    release: Option<(&'a str, &'a str)>,
    args: &'a [String],
    variables: BTreeMap<&'a str, &'a AcpVariable>,
    secrets: Vec<SecretBinding<'a>>,
    profile: Vec<Vec<u8>>,
}

#[derive(Serialize)]
struct SecretBinding<'a> {
    variable: &'a str,
    source: &'a str,
    account: Option<&'a str>,
    reference: &'a str,
}

#[derive(Serialize)]
struct Program {
    path: Vec<u8>,
    file: Option<FileIdentity>,
}

#[derive(Serialize)]
struct FileIdentity {
    len: u64,
    modified: Option<(u64, u32)>,
    created: Option<(u64, u32)>,
    device: Option<u64>,
    inode: Option<u64>,
}

impl FileIdentity {
    fn of(meta: &std::fs::Metadata) -> Self {
        let time = |t: io::Result<SystemTime>| {
            let since = t.ok()?.duration_since(UNIX_EPOCH).ok()?;
            Some((since.as_secs(), since.subsec_nanos()))
        };
        #[cfg(unix)]
        let (device, inode) = {
            use std::os::unix::fs::MetadataExt;
            (Some(meta.dev()), Some(meta.ino()))
        };
        #[cfg(not(unix))]
        let (device, inode) = (None, None);
        Self {
            len: meta.len(),
            modified: time(meta.modified()),
            created: time(meta.created()),
            device,
            inode,
        }
    }
}

fn is_unix_absolute_on_any_host(path: &Path) -> bool {
    path.as_os_str().as_encoded_bytes().first() == Some(&b'/')
}

fn bytes(path: &Path) -> Vec<u8> {
    path.as_os_str().as_encoded_bytes().to_vec()
}

fn program(executable: &str, launch: &dyn Fn(&str) -> Option<OsString>) -> Program {
    let given = Path::new(executable);
    let found = if given.is_absolute() || given.components().count() > 1 {
        given.to_path_buf()
    } else {
        crate::process::find_program(executable, launch("PATH").as_ref())
            .unwrap_or_else(|| given.to_path_buf())
    };
    let resolved = std::fs::canonicalize(&found).unwrap_or(found);
    Program {
        file: std::fs::metadata(&resolved)
            .ok()
            .map(|meta| FileIdentity::of(&meta)),
        path: bytes(&resolved),
    }
}

pub(super) fn fingerprint(
    instance: &AcpInstance,
    secrets: &SecretSources,
    inherited: &dyn Fn(&str) -> Option<OsString>,
) -> io::Result<String> {
    let target = format!("acp/{}", instance.id);
    let bound: Vec<&Binding> = secrets
        .bindings
        .iter()
        .filter(|b| b.target == target)
        .collect();
    let launch_without_bound_secret_values = |name: &str| {
        if bound
            .iter()
            .any(|b| same_environment_name(&b.variable, name))
        {
            None
        } else {
            launch_variable(instance, inherited, name)
        }
    };
    let mut bindings: Vec<SecretBinding<'_>> = bound
        .iter()
        .map(|b| SecretBinding {
            variable: &b.variable,
            source: &b.source,
            account: secrets.sources.get(&b.source).map(|s| s.account.as_str()),
            reference: &b.reference,
        })
        .collect();
    bindings.sort_by(|a, b| a.variable.cmp(b.variable));
    let inputs = Inputs {
        scheme: SCHEME,
        program: program(instance.executable(), &launch_without_bound_secret_values),
        release: instance
            .registry
            .as_ref()
            .map(|r| (r.agent_id.as_str(), r.version.as_str())),
        args: &instance.args,
        variables: instance
            .environment
            .iter()
            .map(|(name, variable)| (name.as_str(), variable))
            .collect(),
        secrets: bindings,
        profile: profile_dirs(Platform::CURRENT, &launch_without_bound_secret_values)
            .iter()
            .map(|dir| bytes(dir))
            .collect(),
    };
    Ok(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&inputs)?)
    ))
}

#[cfg(test)]
mod tests;
