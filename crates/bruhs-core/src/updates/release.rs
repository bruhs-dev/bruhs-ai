//! Packaged builds check GitHub for updates. macOS stages an app bundle for
//! restart. Windows and Linux download a verified installer or package.
//!
//! Downloads must match the release's `SHA256SUMS`. The macOS app bundle
//! must pass `codesign --verify --deep --strict` against a requirement that
//! pins an Apple-issued Developer ID certificate with the running app's team
//! (checked again by the swap script right before the move). A build without
//! a team (ad-hoc or unsigned) never installs an update in place; it points
//! at the download page.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use bruhs_models::updates::{
    checksum_for, release_asset_names, AppUpdate, AppUpdateState, ReleaseUpdate, RELEASE_CHECKSUMS,
};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt as _;

use super::BuildInfo;

const API_TIMEOUT: Duration = Duration::from_secs(10);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(30 * 60);
const USER_AGENT: &str = concat!("bruhs-update-check/", env!("CARGO_PKG_VERSION"));

/// Whether macOS is translating this Intel executable on Apple silicon.
pub fn running_under_rosetta() -> bool {
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        let mut translated: libc::c_int = 0;
        let mut size = std::mem::size_of_val(&translated);
        // sysctlbyname writes one native integer. Older Intel systems may lack this key.
        let result = unsafe {
            libc::sysctlbyname(
                c"sysctl.proc_translated".as_ptr(),
                (&raw mut translated).cast(),
                &raw mut size,
                std::ptr::null_mut(),
                0,
            )
        };
        result == 0 && size == std::mem::size_of_val(&translated) && translated == 1
    }
    #[cfg(not(all(target_os = "macos", target_arch = "x86_64")))]
    {
        false
    }
}

fn target_arch(binary: &'static str, translated: bool) -> &'static str {
    match binary {
        "x86_64" if translated => "arm64",
        "aarch64" => "arm64",
        other => other,
    }
}

/// Choose the native release asset, including for an Intel app running under Rosetta.
pub fn release_arch() -> &'static str {
    target_arch(std::env::consts::ARCH, running_under_rosetta())
}

/// The `.app` bundle this process runs from, if any.
pub fn current_app_bundle() -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    let exe = std::fs::canonicalize(&exe).unwrap_or(exe);
    exe.ancestors()
        .find(|p| p.extension().is_some_and(|e| e == "app"))
        .map(Path::to_path_buf)
}

/// A release artifact the user installs through the operating system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdatePackage {
    WindowsInstaller,
    DebianPackage,
}

impl UpdatePackage {
    pub fn current() -> Option<Self> {
        if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
            Some(Self::WindowsInstaller)
        } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            Some(Self::DebianPackage)
        } else {
            None
        }
    }

    pub fn asset_name(self) -> &'static str {
        match self {
            Self::WindowsInstaller => "Bruhs-Windows-x64-Setup.exe",
            Self::DebianPackage => "Bruhs-Linux-x64.deb",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateTrack {
    #[default]
    Stable,
    Nightly,
}

impl UpdateTrack {
    pub fn for_installed(installed: &str) -> Self {
        if version(installed).is_ok_and(|v| v.pre.as_str().starts_with("nightly.")) {
            Self::Nightly
        } else {
            Self::Stable
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Nightly => "nightly",
        }
    }
}

fn version(tag: &str) -> Result<bruhs_models::semver::Version, String> {
    bruhs_models::semver::Version::parse(tag.strip_prefix('v').unwrap_or(tag))
        .map_err(|_| format!("Invalid release version {tag:?}."))
}

fn nightly_candidate(json: &serde_json::Value) -> Result<&serde_json::Value, String> {
    json.as_array()
        .ok_or("GitHub sent an unreadable release list.")?
        .iter()
        .filter(|r| r["draft"] == false)
        .filter_map(|r| {
            let v = version(r["tag_name"].as_str()?).ok()?;
            let allowed = if r["prerelease"] == true {
                v.pre.as_str().starts_with("nightly.")
            } else {
                v.pre.is_empty()
            };
            allowed.then_some((v, r))
        })
        .max_by(|a, b| a.0.cmp_precedence(&b.0))
        .map(|(_, r)| r)
        .ok_or_else(|| "No stable or nightly release has been published yet.".into())
}

/// What the latest release offers this platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LatestRelease {
    pub version: String,
    pub html_url: String,
    pub asset_url: Option<String>,
    pub checksums_url: Option<String>,
}

/// Read GitHub's `releases/latest` JSON.
pub(crate) fn parse_latest(
    json: &serde_json::Value,
    asset_name: Option<&str>,
) -> Result<LatestRelease, String> {
    let tag = json["tag_name"]
        .as_str()
        .ok_or("The latest release has no tag.")?;
    let version = version(tag)?.to_string();
    let asset = |name: &str| {
        json["assets"].as_array().and_then(|assets| {
            assets
                .iter()
                .find(|a| a["name"].as_str() == Some(name))
                .and_then(|a| a["browser_download_url"].as_str())
                .map(String::from)
        })
    };
    Ok(LatestRelease {
        version,
        html_url: json["html_url"].as_str().unwrap_or_default().to_string(),
        asset_url: asset_name.and_then(asset),
        checksums_url: asset(RELEASE_CHECKSUMS),
    })
}

fn client(timeout: Duration) -> Result<reqwest::Client, String> {
    crate::http_client::builder()
        .timeout(timeout)
        .user_agent(USER_AGENT)
        .build()
        .map_err(|error| error.to_string())
}

/// Check the running packaged build against the latest release.
pub(crate) async fn check(
    build: &BuildInfo,
    installed: &str,
    online: bool,
    track: UpdateTrack,
) -> AppUpdate {
    let mut app = AppUpdate {
        state: AppUpdateState::Unknown,
        built_commit: build.commit.clone(),
        remote_commit: None,
        remote_branch: None,
        local_branch: None,
        repo_root: None,
        command: None,
        error: None,
        release: Some(ReleaseUpdate {
            current_version: installed.to_string(),
            latest_version: None,
            release_url: None,
            download_url: None,
            sha256: None,
        }),
    };
    if !online {
        return app;
    }
    let installed_version = match version(installed) {
        Ok(v) => v,
        Err(error) => {
            app.error = Some(error);
            return app;
        }
    };
    let asset_name = if cfg!(target_os = "macos") {
        Some(release_asset_names(release_arch()).1)
    } else {
        UpdatePackage::current().map(|package| package.asset_name().to_owned())
    };
    match latest(&build.release_repo, asset_name.as_deref(), track).await {
        Ok((latest, sha256)) => {
            app.state = if version(&latest.version)
                .is_ok_and(|v| v.cmp_precedence(&installed_version).is_gt())
            {
                AppUpdateState::Behind
            } else {
                AppUpdateState::UpToDate
            };
            if app.state == AppUpdateState::Behind
                && cfg!(target_os = "macos")
                && (latest.asset_url.is_none() || sha256.is_none())
            {
                app.error = Some(format!(
                    "v{} has no {} update for this Mac yet; download it from the release page.",
                    latest.version,
                    release_arch()
                ));
            }
            app.release = Some(ReleaseUpdate {
                current_version: installed.to_string(),
                latest_version: Some(latest.version),
                release_url: (!latest.html_url.is_empty()).then_some(latest.html_url),
                download_url: latest.asset_url,
                sha256,
            });
        }
        Err(error) => app.error = Some(error),
    }
    app
}

async fn latest(
    repo: &str,
    asset_name: Option<&str>,
    track: UpdateTrack,
) -> Result<(LatestRelease, Option<String>), String> {
    let client = client(API_TIMEOUT)?;
    let feed = match track {
        UpdateTrack::Stable => "releases/latest",
        UpdateTrack::Nightly => "releases?per_page=100",
    };
    let url = format!("https://api.github.com/repos/{repo}/{feed}");
    let response = client
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|error| format!("GitHub could not be reached: {error}"))?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Err("No release has been published yet.".into());
    }
    let json: serde_json::Value = response
        .error_for_status()
        .map_err(|error| format!("GitHub refused the release check: {error}"))?
        .json()
        .await
        .map_err(|error| format!("GitHub sent an unreadable release: {error}"))?;
    let candidate = match track {
        UpdateTrack::Stable => &json,
        UpdateTrack::Nightly => nightly_candidate(&json)?,
    };
    let latest = parse_latest(candidate, asset_name)?;
    let sha256 = match (asset_name, &latest.asset_url, &latest.checksums_url) {
        (Some(name), Some(_), Some(url)) => match client
            .get(url)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
        {
            Ok(response) => response
                .text()
                .await
                .ok()
                .and_then(|sums| checksum_for(&sums, name)),
            Err(_) => None,
        },
        _ => None,
    };
    Ok((latest, sha256))
}

// ---------------------------------------------------------------------------
// Download, verify, stage
// ---------------------------------------------------------------------------

async fn run(program: &str, args: &[&str]) -> Result<std::process::Output, String> {
    tokio::process::Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|error| format!("`{program}` could not run: {error}"))
}

const CODESIGN: &str = "/usr/bin/codesign";
const DITTO: &str = "/usr/bin/ditto";

/// The team id in `codesign -dv` output (it prints on stderr). Only a
/// well-formed Apple team id (ten uppercase letters or digits) counts, since
/// it ends up inside a code requirement and a shell script.
fn parse_team(codesign_stderr: &str) -> Option<String> {
    codesign_stderr
        .lines()
        .find_map(|line| line.strip_prefix("TeamIdentifier="))
        .map(str::trim)
        .filter(|team| {
            team.len() == 10
                && team
                    .bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        })
        .map(String::from)
}

/// The Developer ID team that signed `app`, if any.
pub async fn signing_team(app: &Path) -> Option<String> {
    let path = app.to_string_lossy();
    let out = run(CODESIGN, &["-dv", "--verbose=2", &path]).await.ok()?;
    parse_team(&String::from_utf8_lossy(&out.stderr))
}

/// [`signing_team`], for the quit path where no runtime is at hand.
pub fn signing_team_blocking(app: &Path) -> Option<String> {
    let out = std::process::Command::new(CODESIGN)
        .args(["-dv", "--verbose=2"])
        .arg(app)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    parse_team(&String::from_utf8_lossy(&out.stderr))
}

/// A code requirement that holds only for an app signed with an
/// Apple-issued Developer ID Application certificate from `team`.
pub(crate) fn developer_id_requirement(team: &str) -> String {
    format!(
        "=anchor apple generic and certificate 1[field.1.2.840.113635.100.6.2.6] exists \
         and certificate leaf[field.1.2.840.113635.100.6.1.13] exists \
         and certificate leaf[subject.OU] = \"{team}\""
    )
}

/// `codesign --verify` of `app` against [`developer_id_requirement`].
async fn verify_developer_id(app: &Path, team: &str) -> Result<(), String> {
    let requirement = format!("-R{}", developer_id_requirement(team));
    let out = run(
        CODESIGN,
        &[
            "--verify",
            "--deep",
            "--strict",
            &requirement,
            &app.to_string_lossy(),
        ],
    )
    .await?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "The update's signature does not verify: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

async fn bundle_version(app: &Path) -> Option<String> {
    let plist = app.join("Contents/Info.plist");
    let plist = plist.to_string_lossy();
    for command in [
        "Print :BruhsReleaseVersion",
        "Print :CFBundleShortVersionString",
    ] {
        let out = run("/usr/libexec/PlistBuddy", &["-c", command, &plist])
            .await
            .ok()?;
        if out.status.success() {
            return Some(String::from_utf8_lossy(&out.stdout).trim().to_owned());
        }
    }
    None
}

/// Where updates are staged: beside the app, so the swap is a rename on one
/// volume.
pub fn staging_dir(current_app: &Path) -> Option<PathBuf> {
    current_app.parent().map(|dir| dir.join(".bruhs-update"))
}

/// Progress of a packaged update before it can be installed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageProgress {
    Downloading(Option<u8>),
    Verifying,
}

/// Download `release`'s update zip, check it, unpack it and verify the app
/// inside. Returns the staged app, ready for [`install_on_exit`].
pub async fn stage_update(release: &ReleaseUpdate, current_app: &Path) -> Result<PathBuf, String> {
    stage_update_with_progress(release, current_app, |_| {}).await
}

pub async fn stage_update_with_progress(
    release: &ReleaseUpdate,
    current_app: &Path,
    progress: impl FnMut(StageProgress),
) -> Result<PathBuf, String> {
    let (Some(url), Some(expected), Some(version)) = (
        release.download_url.as_deref(),
        release.sha256.as_deref(),
        release.latest_version.as_deref(),
    ) else {
        return Err("This release has no update for this Mac.".into());
    };
    let team = signing_team(current_app).await.ok_or(
        "This copy of Bruhs is not signed with a Developer ID, so it cannot update itself. Download the new version instead.",
    )?;
    let stage = staging_dir(current_app).ok_or("The app's folder could not be found.")?;
    match tokio::fs::remove_dir_all(&stage).await {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(format!(
                "Bruhs could not clear {}: {error}. Install the release DMG using Finder.",
                stage.display()
            ))
        }
    }
    let staged = download_and_verify(url, expected, version, &team, &stage, progress).await;
    if staged.is_err() {
        let _ = tokio::fs::remove_dir_all(&stage).await;
    }
    staged
}

async fn download_and_verify(
    url: &str,
    expected: &str,
    version: &str,
    team: &str,
    stage: &Path,
    progress: impl FnMut(StageProgress),
) -> Result<PathBuf, String> {
    tokio::fs::create_dir_all(stage).await.map_err(|error| {
        format!(
            "Bruhs cannot write to {}: {error}. Open the release DMG and use Finder to copy Bruhs into Applications. If Finder asks, authorize the replacement with an administrator account.",
            stage.parent().map_or_else(String::new, |p| p.display().to_string())
        )
    })?;

    let zip = stage.join("update.zip");
    let file = tokio::fs::File::create(&zip)
        .await
        .map_err(|error| format!("The update could not be saved: {error}"))?;
    download_checked(url, expected, file, progress).await?;

    // Unpack and verify.
    let unpacked = stage.join("unpacked");
    let out = run(
        DITTO,
        &[
            "-x",
            "-k",
            &zip.to_string_lossy(),
            &unpacked.to_string_lossy(),
        ],
    )
    .await?;
    if !out.status.success() {
        return Err("The update could not be unpacked.".into());
    }
    let new_app = std::fs::read_dir(&unpacked)
        .map_err(|error| format!("The update could not be read: {error}"))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .find(|path| path.extension().is_some_and(|e| e == "app"))
        .ok_or("The update has no app inside.")?;
    // A symlinked .app would let the swap move something outside the stage.
    let is_dir = std::fs::symlink_metadata(&new_app).is_ok_and(|meta| meta.file_type().is_dir());
    if !is_dir {
        return Err("The update's app is not a folder; nothing was installed.".into());
    }
    verify_developer_id(&new_app, team).await?;
    if signing_team(&new_app).await.as_deref() != Some(team) {
        return Err("The update is signed by a different developer; nothing was installed.".into());
    }
    if bundle_version(&new_app).await.as_deref() != Some(version) {
        return Err(format!(
            "The update is not v{version}; nothing was installed."
        ));
    }
    let _ = tokio::fs::remove_file(&zip).await;
    Ok(new_app)
}

/// Save a verified release artifact to the user's download folder.
pub async fn download_package(
    release: &ReleaseUpdate,
    package: UpdatePackage,
    directory: &Path,
    progress: impl FnMut(StageProgress),
) -> Result<PathBuf, String> {
    let (Some(url), Some(expected), Some(tag)) = (
        release.download_url.as_deref(),
        release.sha256.as_deref(),
        release.latest_version.as_deref(),
    ) else {
        return Err("A verified download is unavailable. See the release page.".into());
    };
    let version = version(tag)?;
    tokio::fs::create_dir_all(directory)
        .await
        .map_err(|error| format!("The download folder could not be opened: {error}"))?;
    let partial = bruhs_os::temp::Builder::new()
        .prefix(".bruhs-update-")
        .suffix(".part")
        .tempfile_in(directory)
        .map_err(|error| format!("The download could not be saved: {error}"))?;
    let file = partial
        .reopen()
        .map(tokio::fs::File::from_std)
        .map_err(|error| format!("The download could not be saved: {error}"))?;
    download_checked(url, expected, file, progress).await?;

    // Preserve Windows' internet-file protections for a download made outside the browser.
    #[cfg(windows)]
    if package == UpdatePackage::WindowsInstaller {
        let mut zone = partial.path().as_os_str().to_owned();
        zone.push(":Zone.Identifier");
        tokio::fs::write(PathBuf::from(zone), b"[ZoneTransfer]\r\nZoneId=3\r\n")
            .await
            .map_err(|error| format!("The installer could not be marked as a download: {error}"))?;
    }

    let filename = |prefix: &str| package.asset_name().replacen("Bruhs-", prefix, 1);
    let mut path = directory.join(filename(&format!("Bruhs-v{version}-")));
    let mut partial = partial;
    let mut duplicate = 2_u64;
    loop {
        match partial.persist_noclobber(&path) {
            Ok(_) => return Ok(path),
            Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
                partial = error.file;
                path.set_file_name(filename(&format!("Bruhs-v{version}-{duplicate}-")));
                duplicate += 1;
            }
            Err(error) => return Err(format!("The download could not be saved: {}", error.error)),
        }
    }
}

async fn download_checked(
    url: &str,
    expected: &str,
    mut file: tokio::fs::File,
    mut progress: impl FnMut(StageProgress),
) -> Result<(), String> {
    let mut response = client(DOWNLOAD_TIMEOUT)?
        .get(url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|error| {
            format!(
                "The update could not be downloaded: {}",
                error.without_url()
            )
        })?;
    let total = response.content_length().filter(|total| *total > 0);
    let mut received = 0_u64;
    let mut last_percent = total.map(|_| 0);
    progress(StageProgress::Downloading(last_percent));
    let mut hasher = Sha256::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| format!("The download stopped: {}", error.without_url()))?
    {
        hasher.update(&chunk);
        file.write_all(&chunk)
            .await
            .map_err(|error| format!("The update could not be saved: {error}"))?;
        received = received.saturating_add(chunk.len() as u64);
        let percent =
            total.map(|length| (u128::from(received) * 100 / u128::from(length)).min(100) as u8);
        if percent != last_percent {
            progress(StageProgress::Downloading(percent));
            last_percent = percent;
        }
    }
    progress(StageProgress::Verifying);
    file.flush()
        .await
        .map_err(|error| format!("The update could not be saved: {error}"))?;
    let actual = format!("{:x}", hasher.finalize());
    if !actual.eq_ignore_ascii_case(expected) {
        return Err(
            "The download does not match the release's checksum; nothing was installed.".into(),
        );
    }

    Ok(())
}

fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// The shell check the swap script runs on the staged app right before the
/// move, so a bundle changed after staging is not installed.
pub(crate) fn verify_command(staged: &Path, team: &str) -> String {
    format!(
        "{CODESIGN} --verify --deep --strict {} {} >/dev/null 2>&1",
        shell_quote(&format!("-R{}", developer_id_requirement(team))),
        shell_quote(&staged.to_string_lossy()),
    )
}

/// Kept in the user's desktop state directory, outside the app and its staging folder.
pub struct FailedRestart {
    pub version: String,
    pub message: String,
    pub first_launch: bool,
}

impl FailedRestart {
    pub fn read(path: &Path, running: &str) -> Option<Self> {
        version(running).ok()?;
        // Only the first window after the attempt shows a notification. Keep the
        // result for Settings and for automatic checks on subsequent launches.
        let seen = path.with_added_extension("seen");
        let first_launch = match std::fs::rename(path, &seen) {
            Ok(()) => true,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(_) => return Self::parse(&std::fs::read_to_string(path).ok()?, running, false),
        };
        Self::parse(&std::fs::read_to_string(seen).ok()?, running, first_launch)
    }

    fn parse(record: &str, running: &str, first_launch: bool) -> Option<Self> {
        let mut lines = record.lines();
        let from = lines.next()?;
        let target = lines.next()?;
        if from != running
            || !version(target)
                .ok()?
                .cmp_precedence(&version(from).ok()?)
                .is_gt()
        {
            return None;
        }
        let detail = match lines.next() {
            Some("signature") => "The downloaded app failed its final signature check. Retry the download or install the release DMG.",
            Some("replace") => "macOS could not replace Bruhs.app. In Settings → About, open the release page and download the DMG. Use Finder to replace Bruhs. If Finder asks, authorize the replacement with an administrator account.",
            Some("restore") => "Bruhs could not restore the previous app to its original location. Install the release DMG using Finder.",
            Some("installed") => "The installer replaced the app, but this copy is still running. Open the updated Bruhs.app from Finder.",
            _ => "The installer stopped before confirming the update. Retry in Settings → About or install the release DMG.",
        };
        Some(Self {
            first_launch,
            version: target.into(),
            message: format!("Bruhs is still on v{from} after the update to v{target}. {detail}"),
        })
    }
}

/// The child inherits this file as stdout. A killed helper leaves a pending
/// attempt, and a later attempt gets its own inode even if the first is still exiting.
fn restart_record(path: &Path, from: &str, target: &str) -> std::io::Result<std::fs::File> {
    let parent = path
        .parent()
        .ok_or_else(|| std::io::Error::other("Missing update state folder"))?;
    std::fs::create_dir_all(parent)?;
    let mut file = bruhs_os::temp::NamedTempFile::new_in(parent)?;
    writeln!(file, "{from}\n{target}")?;
    file.persist(path).map_err(|error| error.error)
}

/// The script that waits for `pid` to exit, re-runs `verify` (a shell
/// command) on the staged app, swaps it in, restores the old one if the swap
/// fails, relaunches, and cleans up. A failed check reopens the old app and
/// drops the stage.
pub(crate) fn swap_script(
    pid: u32,
    current_app: &Path,
    staged: &Path,
    stage: &Path,
    verify: &str,
) -> String {
    let quote = |p: &Path| shell_quote(&p.to_string_lossy());
    let (app, new, dir) = (quote(current_app), quote(staged), quote(stage));
    let backup = quote(&stage.join("previous.app"));
    format!(
        r#"while kill -0 {pid} 2>/dev/null; do sleep 0.2; done
failed() {{
    echo "$1"
    /usr/bin/open {app}
    exit 1
}}
if ! {verify}; then
    /bin/rm -rf {dir}
    failed signature
elif [ -e {backup} ] || [ -L {backup} ] || ! /bin/mv {app} {backup}; then
    failed replace
elif /bin/mv {new} {app}; then
    echo installed
    /bin/rm -rf {dir}
elif /bin/mv {backup} {app}; then
    failed replace
else
    echo restore
    /usr/bin/open -R {backup}
    exit 1
fi
/usr/bin/open {app}
"#
    )
}

/// Swap `staged` into `current_app` after this process exits, then reopen
/// it. The caller quits right after.
pub fn install_on_exit(
    current_app: &Path,
    staged: &Path,
    from: &str,
    target: &str,
    record_path: &Path,
) -> Result<(), String> {
    let stage = staging_dir(current_app).ok_or("The app's folder could not be found.")?;
    let team = signing_team_blocking(current_app)
        .ok_or("This copy of Bruhs is not signed with a Developer ID.")?;
    let verify = verify_command(staged, &team);
    let script = swap_script(std::process::id(), current_app, staged, &stage, &verify);
    let record = restart_record(record_path, from, target)
        .map_err(|error| format!("Bruhs could not save the update attempt: {error}"))?;
    let mut command = std::process::Command::new("/bin/sh");
    command
        .arg("-c")
        .arg(script)
        .stdin(Stdio::null())
        .stdout(record)
        .stderr(Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    command.spawn().map(drop).map_err(|error| {
        let _ = std::fs::remove_file(record_path);
        format!("The update could not be installed: {error}")
    })
}

#[cfg(test)]
mod tests;

/// End-to-end against a real signed build, served locally:
///
/// ```sh
/// scripts/bundle-macos.sh 0.1.0 --sign
/// (cd dist && python3 -m http.server 8124) &
/// BRUHS_TEST_APP=$PWD/dist/Bruhs.app BRUHS_TEST_ZIP_URL=http://127.0.0.1:8124/Bruhs-macOS-arm64.zip \
///   BRUHS_TEST_ZIP_SHA=$(shasum -a 256 dist/Bruhs-macOS-arm64.zip | cut -d' ' -f1) \
///   cargo test -p bruhs-core --lib stage_a_real_signed_update -- --ignored
/// ```
#[cfg(test)]
mod live;
