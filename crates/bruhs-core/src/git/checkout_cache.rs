//! Reuse worktree files, a macOS Labs setting shared by the desktop and its
//! local task host.
//!
//! `git worktree add` writes every tracked file. On APFS Bruhs can instead
//! clone (clonefile(2)) a private copy of a checkout it wrote earlier and
//! give Git an index that already describes the clone. One requirement
//! governs every rule below: a reused worktree holds exactly the names, file
//! bytes, symlinks and permission bits that `git worktree add` would have
//! written, and the same hooks run with the same arguments. When Bruhs cannot
//! show that, it runs `git worktree add` itself.
//!
//! # Layout
//!
//! The setting is the file `worktree-reuse` in the data folder. It holds
//! `off`, or an epoch while reuse is on. Copies live in the cache folder:
//! `<cache>/worktree-reuse/<repository>/<profile>/<tree>/` holds `files/`
//! (a checkout written by `git read-tree -u` into a private index), `index`
//! and `fingerprint`.
//!
//! * `<repository>` is a SHA-256 of the canonical common Git directory. Config
//!   and objects belong to a repository, so copies are never shared across
//!   repositories.
//! * `<profile>` is the digest from `profile::profile` of everything outside
//!   the tree that decides what Git writes. Copies are only reused inside one
//!   profile, so a change to any of those inputs is a miss, never a wrong file.
//! * `<tree>` is the tree object name. Bruhs keys on the tree, not the commit:
//!   checkout output depends on the tree and the profile only.
//!
//! An exact tree match is cloned as is. Otherwise the copy in the same profile
//! with the fewest changed paths is cloned and Git applies the difference with
//! a two way `read-tree -m -u`, which writes only those paths.
//!
//! The fingerprint is a digest of the type, identity, mode, size and times of
//! everything under a stored copy. Any edit, replacement or added file
//! changes it without reading file contents, and symlinks are recorded, never
//! followed. It is checked before and after a copy is cloned: a copy whose
//! fingerprint no longer matches is deleted, and a copy changed while it was
//! cloned is never used.
//!
//! # Limits
//!
//! * After a checkout Bruhs stores a new copy unless one in the same profile
//!   is at most `NEAR_ENOUGH` (128) paths away.
//! * Pruning keeps `TREES_PER_PROFILE` copies per profile and
//!   `PROFILES_PER_REPOSITORY` profiles per repository, most recently used
//!   first, and removes repositories unused for three weeks unless their
//!   build lock is held.
//! * Bruhs reads at most `OUTPUT_LIMIT` (64 MiB) from one Git command or
//!   attributes file.
//!
//! # Turning reuse on and off
//!
//! A lock beside the setting orders turning reuse off against builds and
//! clones: builds and clones hold it shared, turning reuse off holds it
//! exclusively. Turning reuse off writes `off`, moves the copies aside while
//! holding the lock, so turning reuse back on starts from an empty folder,
//! and deletes them after releasing it. Turning reuse on again picks a new
//! epoch, so a build that started under an earlier epoch never stores into
//! the emptied folder.
//!
//! Within a repository a build lock admits one writer. A build writes into a
//! partial folder and renames it into place when finished, so readers only
//! see finished copies; partial folders left by a stopped build are deleted
//! by the next build, under the build lock.
//!
//! # Earlier releases
//!
//! Earlier releases named the setting `fast-worktree-checkout` and the copies
//! folder `worktree-checkouts`. Until this release writes its own setting it
//! consults the earlier one to keep the owner's choice; reuse defaults to on,
//! and a lock file without a setting file is how the oldest releases recorded
//! that the owner turned reuse off. Opening the lock records the current
//! choice under this release's name and deletes the earlier names. The
//! earlier copies, and folders an earlier release was deleting when it
//! stopped, are only a cache and are deleted; a symlink among them is
//! removed, never followed.
//!
//! # What decides the files Git writes
//!
//! Derived item by item from the Git manual pages; `profile` holds the
//! code.
//!
//! * The tree: names, blob contents and modes (`100644`, `100755`, `120000`,
//!   `160000`).
//! * Attributes. gitattributes(5) DESCRIPTION: `$GIT_DIR/info/attributes`,
//!   the `.gitattributes` files, the global file (`core.attributesFile`) and
//!   the system file. Their contents are in the profile (the paths come from
//!   `git var GIT_ATTR_GLOBAL` and `GIT_ATTR_SYSTEM`); in-tree files are part
//!   of the tree. Macros are defined only in those top level files
//!   (gitattributes(5) DEFINING MACRO ATTRIBUTES). git-config(1) `attr.tree`
//!   reads attributes from another tree: refused.
//! * Checkout conversions. gitattributes(5) "Checking-out and checking-in":
//!   `text`, `eol`, `working-tree-encoding` and `ident` are built into Git,
//!   so a private `read-tree -u` with the same attributes, config and Git
//!   build writes the same bytes. The Git build is in the profile because
//!   `text=auto` detection and encodings belong to it. `filter` runs a smudge
//!   or process program whose output Bruhs cannot reproduce; a path whose
//!   filter names a driver with a smudge or process command, or a required
//!   driver, is refused. A missing driver, or one with only a clean command,
//!   passes content through (gitattributes(5) "filter"), so it is allowed.
//!   `export-*`, `diff`, `merge`, `delta` and `whitespace` do not apply to a
//!   checkout.
//! * Config (git-config(1)), listed in `profile::CHECKOUT_KEYS`:
//!   `core.autocrlf` and `core.eol` (line endings when `eol` is unspecified,
//!   gitattributes(5) "eol"), `core.safecrlf` (checks conversions that modify
//!   work tree files), `core.symlinks` (symlinks become plain files when
//!   false), `core.fileMode` (whether the executable bit is honored),
//!   `core.ignoreCase`, `core.precomposeUnicode`, `core.protectHFS` and
//!   `core.protectNTFS` (path spelling workarounds and refused paths),
//!   `core.sharedRepository` (modes of files Git creates),
//!   `core.attributesFile` (the global attributes file), `attr.tree`,
//!   `core.worktree`, `core.sparseCheckout` and `core.sparseCheckoutCone`
//!   (refused when set, and kept in the digest so a change is never missed),
//!   `core.repositoryFormatVersion` (which `extensions.*` needs),
//!   `extensions.*` (the object format and per worktree config change the
//!   index and which config a new worktree reads) and
//!   `filter.<driver>.smudge`, `.process` and `.required`. Section and
//!   variable names are ASCII; only a subsection, such as a filter driver
//!   name, can hold other bytes. Git booleans follow git-config(1) "Values":
//!   case insensitive, a variable without `= value` is true, and any other
//!   spelling is unknown and treated as on. Settings that only
//!   tune speed (`checkout.workers`, `index.threads`), only affect check in
//!   (`filter.<driver>.clean`, `core.checkRoundtripEncoding`), or never touch
//!   files (`user.*`, `branch.*`, `remote.*`, `core.editor`) are left out so
//!   they do not empty the cache.
//! * Which paths are written. git-sparse-checkout(1): skip-worktree entries
//!   stay out of the work tree, and git-worktree(1) notes the setting can be
//!   shared with new worktrees: refused while `core.sparseCheckout` is on.
//!   git-worktree(1): `core.worktree` should never be shared; when set the
//!   files land elsewhere: refused.
//! * Submodules. `git worktree add` leaves each gitlink an empty folder even
//!   with `submodule.recurse` on, but git-config(1) lists `read-tree` among
//!   the commands that setting recurses. Private builds pass
//!   `--no-recurse-submodules`, and the index rewriter requires gitlink
//!   folders to be empty.
//! * Permission bits. Git creates files and folders with the process umask
//!   applied (mode 0666 or 0777 minus the bits the umask clears), and
//!   clonefile(2) keeps the mode of the copy. The umask is in the profile;
//!   Bruhs measures it by creating a probe file.
//! * Names on APFS. APFS compares names without regard to Unicode
//!   normalization, and the default variant without regard to case, while
//!   keeping the spelling it was given. Two tree paths that share one APFS
//!   name collide, and which spelling and bytes survive depends on write
//!   order. A tree with such a pair is refused (`profile::fold`). A two way
//!   update is refused when a path it removes or adds shares an APFS name
//!   with a differently spelled path of the target, so a spelling change is
//!   always written fresh by Git. Names must be UTF-8, which APFS requires.
//!   The spelling key (compatibility decomposition and a round trip through
//!   upper case) folds more than APFS does (`ß` and `ss`, the Kelvin sign and
//!   `k`), which only costs a cache miss.
//! * Attribute changes. During checkout Git reads `.gitattributes` from the
//!   index and then the work tree (gitattributes(5) DESCRIPTION). A two way
//!   update rewrites only changed blobs, so when an attributes file changes
//!   the unchanged files could keep bytes converted under the old rules. Any
//!   changed path whose last component folds to `.gitattributes` makes that
//!   copy unusable as a base.
//! * Ownership and ACLs. clonefile(2) sets ownership as for a newly created
//!   file and inherits the target folder's ACLs, as Git's own writes do.
//!   Times are outside the requirement: a clone keeps the stored copy's
//!   times, where files Git writes carry the time of the write.
//!
//! Checking every candidate by having Git write the target and comparing
//! bytes would cost a full checkout, which is what the cache avoids. What is
//! cheap is checking the index: after preparing a clone, `git write-tree` on
//! the prepared index must name the target tree (see `prepare`).
//!
//! # A portable index
//!
//! The stored index is written for a private folder and used in another
//! worktree. gitformat-index(5) and git-update-index(1) decide what that
//! takes; `PRIVATE_INDEX` holds the settings and `index` the checks:
//!
//! * Stat data (times, device, inode, owner) describes the private files.
//!   Git decides whether a work tree file still matches its index entry from
//!   that stat data (gitformat-index(5) INDEX ENTRY). A clone made with
//!   clonefile(2) keeps the contents, mode, size and modification time of its
//!   source, so any difference there means the file changed, but it gets a
//!   new inode, device and change time. `index::retarget` checks that every
//!   cloned path still is what its entry describes and records the clone's
//!   identity, so Git trusts the clone without reading it. Git does not
//!   compare stat data for a gitlink; it looks at the submodule instead.
//! * Every entry name must be a path Git can have written: no empty, `.` or
//!   `..` component, and no component APFS would treat as `.git`.
//! * Only the form the private build asks for is accepted: version 2, SHA-1
//!   object names, a real checksum, no conflicts and no assume-valid or
//!   extended entries. gitformat-index(5): object names and the checksum are
//!   SHA-1 sized only in SHA-1 repositories, so other object formats are
//!   refused. Version 2 pads each entry with 1 to 8 NUL bytes to a multiple
//!   of 8.
//! * Optional extensions (first byte `A` to `Z`) describe the private folder
//!   or are caches, so they are dropped. A required extension refuses the
//!   index.
//! * Split index mode (git-update-index(1) SPLIT INDEX) keeps entries in
//!   `$GIT_DIR/sharedindex.<hash>`, behind a `link` extension that
//!   gitformat-index(5) marks as required, so the index would not stand
//!   alone: turned off.
//! * Version 4 compresses names; version 2 keeps the fixed layout the
//!   rewriter edits in place.
//! * git-config(1) `core.fsmonitor` can name a hook program, and
//!   gitformat-index(5) FSMN stores a token from a monitor of the private
//!   folder: turned off.
//! * git-config(1) `index.skipHash` would drop the trailing checksum: kept
//!   off, so a damaged copy is detected before use.
//! * The untracked cache, file system monitor data and offset tables are
//!   optional extensions about the private folder. They are dropped, and Git
//!   rebuilds what it needs. The cache tree is dropped too and rebuilt by
//!   `git write-tree`, which doubles as the check of the prepared index.
//! * Sparse directory entries and skip-worktree bits need sparse checkout,
//!   which is refused.
//!
//! # Hooks
//!
//! githooks(5) `post-checkout` runs after `git worktree add` unless
//! `--no-checkout` is used, with the null ref, the new HEAD and `1`.
//! `post-index-change` runs when the index is written, with `1 0` when the
//! work tree was updated. Bruhs registers the worktree with `--no-checkout`
//! and writes the index itself, so neither runs; for trusted workspaces it
//! runs `post-index-change 1 0` and then `post-checkout`, in the new
//! worktree, as a stock checkout does. As with Git, a failing
//! `post-checkout` fails the command, leaving the worktree in place, and a
//! failing `post-index-change` does not. `reference-transaction` also runs during a stock checkout, possibly
//! several times and with updates on standard input that githooks(5) leaves
//! open, so it cannot be replayed: when it would run, Git checks out. Which
//! updates a checkout makes is not documented. A relative `core.hooksPath` is
//! resolved in the worktree the hook runs in (git-config(1)), so for a new
//! worktree its hooks are files of the target tree. Git ignores hooks
//! without the executable bit (githooks(5)). Untrusted workspaces run no
//! hooks either way. Private builds disable hooks: hooks such as
//! `post-index-change` belong to the owner's worktree and run once, for the
//! published worktree.
//!
//! # Publishing
//!
//! Bruhs registers the worktree in a private folder beside the destination,
//! swaps the prepared files in, and moves it to the destination, so Git only
//! learns of the destination once it is complete. Before the swap it checks
//! again that the branch, config and umask still describe the prepared
//! target. Whole folders are swapped so every file keeps the inode and ctime
//! the prepared index records. The index is copied rather than renamed,
//! because the Git directory can be on another volume than the worktree. The
//! move names the parent folder: Git moves into an existing folder by
//! appending the source name, so a folder created at the destination
//! meanwhile makes the move fail instead of nesting. On any failure the
//! registration is removed and Git checks out the destination itself, by
//! branch name, since the registration already created the branch. A
//! checkout no copy can serve creates nothing and falls back to Git.
mod index;
mod profile;

use super::{clone_fs, git, register_checkout, GitCommand, GitError};
use bruhs_models::Uuid;
use bruhs_os::temp::NamedTempFile;
use profile::{AttributesFile, Inputs, Profile};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, Write},
    os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, SystemTime},
};

const SETTING: &str = "worktree-reuse";
const COPIES: &str = "worktree-reuse";
const EARLIER_SETTING: &str = "fast-worktree-checkout";
const EARLIER_COPIES: &str = "worktree-checkouts";
const EARLIER_RETIRED: &str = "retired-checkouts-";

const RETIRED: &str = ".worktree-reuse-retired-";
const PARTIAL: &str = ".partial-";
const BUILD_LOCK: &str = "build.lock";
const TREES_PER_PROFILE: usize = 4;
const PROFILES_PER_REPOSITORY: usize = 2;
const UNUSED_REPOSITORY: Duration = Duration::from_secs(21 * 24 * 60 * 60);
const NEAR_ENOUGH: usize = 128;
const OUTPUT_LIMIT: usize = 64 * 1024 * 1024;

const PRIVATE_INDEX: [&str; 10] = [
    "-c",
    "core.hooksPath=/dev/null",
    "-c",
    "core.fsmonitor=false",
    "-c",
    "core.splitIndex=false",
    "-c",
    "index.version=2",
    "-c",
    "index.skipHash=false",
];

fn project_dirs() -> io::Result<bruhs_os::ProjectDirs> {
    bruhs_os::ProjectDirs::from("dev", "bruhs", "bruhs-ai")
        .ok_or_else(|| io::Error::other("The Bruhs data folder is unavailable."))
}

fn private_dir(path: &Path) -> io::Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
}

const SHA1_HEX_LEN: usize = 40;
const SHA256_HEX_LEN: usize = 64;

fn hex_name(name: &[u8], len: usize) -> bool {
    name.len() == len && name.iter().all(u8::is_ascii_hexdigit)
}

#[derive(Clone)]
struct Store {
    setting: PathBuf,
    copies: PathBuf,
}

impl Store {
    fn local() -> io::Result<Self> {
        let dirs = project_dirs()?;
        Ok(Self {
            setting: dirs.data_dir().join(SETTING),
            copies: dirs.cache_dir().join(COPIES),
        })
    }

    fn parent(path: &Path) -> io::Result<&Path> {
        path.parent()
            .ok_or_else(|| io::Error::other("The worktree reuse folder has no parent."))
    }

    fn epoch(&self) -> Option<Uuid> {
        match fs::read_to_string(&self.setting) {
            Ok(text) => Uuid::parse_str(text.trim()).ok(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => self.earlier_choice(),
            Err(_) => None,
        }
    }

    fn earlier_choice(&self) -> Option<Uuid> {
        let earlier = Self::parent(&self.setting).ok()?.join(EARLIER_SETTING);
        match fs::read_to_string(&earlier) {
            Ok(text) => Uuid::parse_str(text.trim()).ok().map(|_| Uuid::nil()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                match earlier.with_extension("lock").try_exists() {
                    Ok(false) => Some(Uuid::nil()),
                    _ => None,
                }
            }
            Err(_) => None,
        }
    }

    fn write_setting(&self, value: &str, replace: bool) -> io::Result<()> {
        let mut pending = NamedTempFile::new_in(Self::parent(&self.setting)?)?;
        pending.write_all(value.as_bytes())?;
        pending.as_file().sync_all()?;
        if replace {
            pending.persist(&self.setting)?;
        } else if let Err(error) = pending.persist_noclobber(&self.setting) {
            if error.error.kind() != io::ErrorKind::AlreadyExists {
                return Err(error.error);
            }
        }
        Ok(())
    }

    fn lock(&self) -> io::Result<File> {
        let folder = Self::parent(&self.setting)?;
        private_dir(folder)?;
        if !self.setting.try_exists()? {
            let value = self
                .earlier_choice()
                .map_or_else(|| "off".to_owned(), |epoch| epoch.to_string());
            self.write_setting(&value, false)?;
            let earlier = folder.join(EARLIER_SETTING);
            for path in [earlier.with_extension("lock"), earlier] {
                match fs::remove_file(path) {
                    Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                    _ => {}
                }
            }
        }
        File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.setting.with_extension("lock"))
    }

    fn set(&self, on: bool) -> io::Result<()> {
        let lock = self.lock()?;
        lock.lock()?;
        if on {
            if self.epoch().is_none() {
                self.write_setting(&Uuid::new_v4().to_string(), true)?;
            }
            return Ok(());
        }
        self.write_setting("off", true)?;
        let retired = move_aside(&self.copies)?;
        drop(lock);
        if let Some(path) = retired {
            clone_fs::remove_partial(&path)?;
        }
        forget_earlier_copies(Self::parent(&self.copies)?)
    }
}

fn move_aside(path: &Path) -> io::Result<Option<PathBuf>> {
    if path.symlink_metadata().is_err() {
        return Ok(None);
    }
    let holder = bruhs_os::temp::Builder::new()
        .prefix(RETIRED)
        .tempdir_in(Store::parent(path)?)?
        .keep();
    fs::rename(path, holder.join("retired"))?;
    Ok(Some(holder))
}

fn forget_earlier_copies(cache: &Path) -> io::Result<()> {
    let mut doomed = vec![cache.join(EARLIER_COPIES)];
    let listing = match fs::read_dir(cache) {
        Ok(listing) => listing,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    for item in listing.flatten() {
        let stale = item
            .metadata()
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|time| time.elapsed().ok())
            .is_some_and(|age| age > Duration::from_secs(24 * 60 * 60));
        if stale
            && item
                .file_name()
                .as_bytes()
                .starts_with(EARLIER_RETIRED.as_bytes())
        {
            doomed.push(item.path());
        }
    }
    for path in doomed {
        if let Some(holder) = move_aside(&path)? {
            clone_fs::remove_partial(&holder)?;
        }
    }
    Ok(())
}

static EARLIER_COPIES_CHECKED: AtomicBool = AtomicBool::new(false);

pub fn enabled() -> bool {
    Store::local().is_ok_and(|store| store.epoch().is_some())
}

/// Turn reuse on or off. Turning it off waits for running builds and clones
/// and then deletes every copy. The blocking file lock runs off the async
/// executor so those jobs can finish.
pub async fn set_enabled(on: bool) -> io::Result<()> {
    tokio::task::spawn_blocking(move || Store::local()?.set(on))
        .await
        .map_err(io::Error::other)?
}

async fn stdout(dir: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let out = GitCommand::new(dir, args)
        .cap_stdout(OUTPUT_LIMIT)
        .run()
        .await
        .ok()?;
    out.success().then_some(out.stdout)
}

async fn text(dir: &Path, args: &[&str]) -> Option<String> {
    let bytes = stdout(dir, args).await?;
    let text = String::from_utf8(bytes).ok()?;
    Some(text.trim_end_matches('\n').to_owned())
}

async fn private_git(repo: &Path, copy: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let mut all = PRIVATE_INDEX.to_vec();
    all.extend_from_slice(args);
    let out = GitCommand::new(repo, &all)
        .env("GIT_INDEX_FILE", copy.join("index"))
        .env("GIT_WORK_TREE", copy.join("files"))
        .cap_stdout(OUTPUT_LIMIT)
        .run()
        .await
        .ok()?;
    out.success().then_some(out.stdout)
}

fn creation_mask() -> io::Result<u32> {
    let probe = bruhs_os::temp::tempdir()?;
    let path = probe.path().join("probe");
    File::options()
        .write(true)
        .create_new(true)
        .mode(0o777)
        .open(&path)?;
    Ok(!path.symlink_metadata()?.mode() & 0o777)
}

fn read_attributes(path: &Path) -> Option<AttributesFile> {
    if !path.is_absolute() {
        return None;
    }
    if path == Path::new("/dev/null") {
        return Some(AttributesFile::Present(Vec::new()));
    }
    match fs::metadata(path) {
        Ok(meta)
            if meta.is_file()
                && usize::try_from(meta.len()).is_ok_and(|len| len <= OUTPUT_LIMIT) =>
        {
            fs::read(path).ok().map(AttributesFile::Present)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Some(AttributesFile::Missing),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Target {
    tree: String,
    repository: PathBuf,
    profile: Profile,
}

impl Target {
    fn shelf(&self) -> PathBuf {
        self.repository.join(&self.profile.digest)
    }

    fn entry(&self) -> PathBuf {
        self.shelf().join(&self.tree)
    }
}

async fn describe(store: &Store, dir: &Path, start: &str) -> Option<Target> {
    let spec = format!("{start}^{{tree}}");
    let found = text(
        dir,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--git-common-dir",
            "--git-path",
            "info/attributes",
            &spec,
        ],
    )
    .await?;
    let mut lines = found.lines();
    let common = Path::new(lines.next()?).canonicalize().ok()?;
    let info = PathBuf::from(lines.next()?);
    let tree = lines.next()?.to_owned();
    if lines.next().is_some() || !hex_name(tree.as_bytes(), SHA1_HEX_LEN) {
        return None;
    }
    let (config, system, global, version) = tokio::join!(
        stdout(dir, &["config", "--null", "--list"]),
        text(dir, &["var", "GIT_ATTR_SYSTEM"]),
        text(dir, &["var", "GIT_ATTR_GLOBAL"]),
        stdout(dir, &["version"]),
    );
    let mut attributes = Vec::new();
    for path in [
        Some(info),
        Some(PathBuf::from(global?)),
        Some(PathBuf::from(system?)),
    ]
    .into_iter()
    .flatten()
    .filter(|path| !path.as_os_str().is_empty())
    {
        let file = read_attributes(&path)?;
        attributes.push((path, file));
    }
    let inputs = Inputs {
        git_version: version?,
        creation_mask: creation_mask().ok()?,
        config: config?,
        attributes,
    };
    let profile = profile::profile(&inputs)?;
    let repository = store.copies.join(format!(
        "{:x}",
        Sha256::digest(common.as_os_str().as_bytes())
    ));
    Some(Target {
        tree,
        repository,
        profile,
    })
}

async fn spellings(repo: &Path, target: &Target) -> Option<HashMap<String, String>> {
    let listing = stdout(
        repo,
        &["ls-tree", "--full-tree", "-r", "-t", "-z", &target.tree],
    )
    .await?;
    let mut names = HashMap::new();
    let mut files = Vec::new();
    for line in listing.split(|&b| b == 0).filter(|line| !line.is_empty()) {
        let tab = line.iter().position(|&b| b == b'\t')?;
        let path = std::str::from_utf8(&line[tab + 1..]).ok()?;
        if names.insert(profile::fold(path), path.to_owned()).is_some() {
            return None;
        }
        if line.starts_with(b"100") || line.starts_with(b"120") {
            files.extend_from_slice(path.as_bytes());
            files.push(0);
        }
    }
    if target.profile.active_filters.is_empty() {
        return Some(names);
    }
    let source = format!("--source={}", target.tree);
    let out = GitCommand::new(repo, &["check-attr", &source, "-z", "--stdin", "filter"])
        .stdin(files)
        .cap_stdout(OUTPUT_LIMIT)
        .run()
        .await
        .ok()?;
    let runs_program =
        check_attr_values(&out.stdout).any(|value| target.profile.active_filters.contains(value));
    (out.success() && !runs_program).then_some(names)
}

fn check_attr_values(nul_separated_path_attribute_value: &[u8]) -> impl Iterator<Item = &[u8]> {
    nul_separated_path_attribute_value
        .split(|&b| b == 0)
        .skip(2)
        .step_by(3)
}

async fn distance(
    repo: &Path,
    base: &str,
    target: &Target,
    names: &HashMap<String, String>,
) -> Option<usize> {
    let changed = stdout(
        repo,
        &[
            "diff-tree",
            "-r",
            "--no-renames",
            "--name-only",
            "-z",
            base,
            &target.tree,
        ],
    )
    .await?;
    let mut count = 0;
    for path in changed.split(|&b| b == 0).filter(|path| !path.is_empty()) {
        let path = std::str::from_utf8(path).ok()?;
        if profile::is_attributes_file(path) {
            return None;
        }
        let ends = path
            .match_indices('/')
            .map(|(at, _)| at)
            .chain([path.len()]);
        for end in ends {
            let prefix = &path[..end];
            if names
                .get(&profile::fold(prefix))
                .is_some_and(|spelling| spelling != prefix)
            {
                return None;
            }
        }
        count += 1;
    }
    Some(count)
}

fn shelf_entries_most_recent_first(shelf: &Path) -> io::Result<Vec<(String, PathBuf)>> {
    let mut found = Vec::new();
    for item in fs::read_dir(shelf)? {
        let item = item?;
        let name = item.file_name();
        if hex_name(name.as_bytes(), SHA1_HEX_LEN) && item.file_type()?.is_dir() {
            let used = item.metadata()?.modified()?;
            found.push((used, name.to_string_lossy().into_owned(), item.path()));
        }
    }
    found.sort_unstable_by_key(|item| std::cmp::Reverse(item.0));
    Ok(found
        .into_iter()
        .map(|(_, tree, path)| (tree, path))
        .collect())
}

fn touch(paths: &[&Path]) {
    let now = SystemTime::now();
    for path in paths {
        let _ = File::open(path).and_then(|folder| folder.set_modified(now));
    }
}

fn fingerprint(entry: &Path) -> io::Result<String> {
    let mut hash = Sha256::new();
    let mut queue = vec![PathBuf::from("files"), PathBuf::from("index")];
    while let Some(relative) = queue.pop() {
        let path = entry.join(&relative);
        let meta = path.symlink_metadata()?;
        let name = relative.as_os_str().as_bytes();
        hash.update(u64::try_from(name.len()).unwrap_or(u64::MAX).to_le_bytes());
        hash.update(name);
        for value in [
            meta.dev(),
            meta.ino(),
            u64::from(meta.mode()),
            meta.nlink(),
            meta.size(),
            u64::from_ne_bytes(meta.mtime().to_ne_bytes()),
            u64::from_ne_bytes(meta.mtime_nsec().to_ne_bytes()),
            u64::from_ne_bytes(meta.ctime().to_ne_bytes()),
            u64::from_ne_bytes(meta.ctime_nsec().to_ne_bytes()),
        ] {
            hash.update(value.to_le_bytes());
        }
        if meta.is_dir() {
            let mut children = fs::read_dir(&path)?
                .map(|item| item.map(|item| relative.join(item.file_name())))
                .collect::<io::Result<Vec<_>>>()?;
            children.sort_unstable();
            queue.extend(children);
        }
    }
    Ok(format!("{:x}", hash.finalize()))
}

fn prune(store: &Store, target: &Target) {
    if let Ok(entries) = shelf_entries_most_recent_first(&target.shelf()) {
        for (_, path) in entries.into_iter().skip(TREES_PER_PROFILE) {
            let _ = clone_fs::remove_partial(&path);
        }
    }
    let mut profiles = Vec::new();
    for item in fs::read_dir(&target.repository)
        .into_iter()
        .flatten()
        .flatten()
    {
        if hex_name(item.file_name().as_bytes(), SHA256_HEX_LEN) {
            if let Ok(used) = item.metadata().and_then(|meta| meta.modified()) {
                profiles.push((used, item.path()));
            }
        }
    }
    profiles.sort_unstable_by_key(|item| std::cmp::Reverse(item.0));
    for (_, path) in profiles.into_iter().skip(PROFILES_PER_REPOSITORY) {
        if path != target.shelf() {
            let _ = clone_fs::remove_partial(&path);
        }
    }
    for item in fs::read_dir(&store.copies).into_iter().flatten().flatten() {
        let unused = item
            .metadata()
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|time| time.elapsed().ok())
            .is_some_and(|age| age > UNUSED_REPOSITORY);
        if !unused || !hex_name(item.file_name().as_bytes(), SHA256_HEX_LEN) {
            continue;
        }
        if !build_in_progress(&item.path()) {
            let _ = clone_fs::remove_partial(&item.path());
        }
    }
}

fn build_in_progress(repository: &Path) -> bool {
    File::options()
        .write(true)
        .open(repository.join(BUILD_LOCK))
        .is_ok_and(|lock| lock.try_lock().is_err())
}

fn remove_partial_copies_of_stopped_builds(shelf: &Path) -> Option<()> {
    for item in fs::read_dir(shelf).ok()?.flatten() {
        if item.file_name().as_bytes().starts_with(PARTIAL.as_bytes()) {
            let _ = clone_fs::remove_partial(&item.path());
        }
    }
    Some(())
}

async fn store_copy(store: Store, epoch: Uuid, worktree: PathBuf) -> Option<()> {
    let lock = store.lock().ok()?;
    lock.try_lock_shared().ok()?;
    if store.epoch() != Some(epoch) {
        return None;
    }
    let target = describe(&store, &worktree, "HEAD").await?;
    let shelf = target.shelf();
    private_dir(&shelf).ok()?;
    let build = File::options()
        .create(true)
        .write(true)
        .truncate(false)
        .open(target.repository.join(BUILD_LOCK))
        .ok()?;
    build.try_lock().ok()?;
    if target.entry().is_dir() {
        touch(&[&target.entry(), &shelf, &target.repository]);
        return None;
    }
    let names = spellings(&worktree, &target).await?;
    for (base, _) in shelf_entries_most_recent_first(&shelf).ok()? {
        if distance(&worktree, &base, &target, &names)
            .await
            .is_some_and(|count| count <= NEAR_ENOUGH)
        {
            return None;
        }
    }
    remove_partial_copies_of_stopped_builds(&shelf)?;
    let partial = bruhs_os::temp::Builder::new()
        .prefix(PARTIAL)
        .tempdir_in(&shelf)
        .ok()?;
    fs::create_dir(partial.path().join("files")).ok()?;
    private_git(
        &worktree,
        partial.path(),
        &[
            "read-tree",
            "--reset",
            "-u",
            "--no-recurse-submodules",
            &target.tree,
        ],
    )
    .await?;
    let built = partial.path().to_owned();
    let stamp = tokio::task::spawn_blocking(move || fingerprint(&built))
        .await
        .ok()?
        .ok()?;
    fs::write(partial.path().join("fingerprint"), stamp).ok()?;
    fs::rename(partial.path(), target.entry()).ok()?;
    let _ = partial.keep();
    touch(&[&shelf, &target.repository]);
    prune(&store, &target);
    Some(())
}

pub(super) fn warm_after_checkout(worktree: &Path) {
    let Ok(store) = Store::local() else { return };
    if !EARLIER_COPIES_CHECKED.swap(true, Ordering::Relaxed) {
        if let Ok(cache) = Store::parent(&store.copies).map(Path::to_owned) {
            tokio::task::spawn_blocking(move || {
                if let Err(error) = forget_earlier_copies(&cache) {
                    tracing::debug!(%error, "Could not delete earlier worktree copies");
                }
            });
        }
    }
    let Some(epoch) = store.epoch() else {
        return;
    };
    let worktree = worktree.to_owned();
    tokio::spawn(async move {
        store_copy(store, epoch, worktree).await;
    });
}

fn clone_copy(entry: &Path, stage: &Path) -> Option<()> {
    let stamp = fs::read_to_string(entry.join("fingerprint")).ok()?;
    if stamp != fingerprint(entry).ok()? {
        let _ = clone_fs::remove_partial(entry);
        return None;
    }
    clone_fs::clone_path(&entry.join("files"), &stage.join("files")).ok()?;
    let cached = fs::read(entry.join("index")).ok()?;
    let index = index::retarget(&cached, &stage.join("files"))?;
    fs::write(stage.join("index"), index).ok()?;
    (stamp == fingerprint(entry).ok()?).then_some(())
}

async fn prepare(repo: &Path, target: &Target, stage: &Path) -> Option<()> {
    let exact = target.entry();
    let (entry, base) = if exact.join("fingerprint").is_file() {
        (exact, None)
    } else {
        let names = spellings(repo, target).await?;
        let mut nearest: Option<(usize, PathBuf, String)> = None;
        for (base, path) in shelf_entries_most_recent_first(&target.shelf()).ok()? {
            let Some(count) = distance(repo, &base, target, &names).await else {
                continue;
            };
            if nearest.as_ref().is_none_or(|(best, ..)| count < *best) {
                nearest = Some((count, path, base));
            }
        }
        let (_, path, base) = nearest?;
        (path, Some(base))
    };
    let (source, into) = (entry.clone(), stage.to_owned());
    tokio::task::spawn_blocking(move || clone_copy(&source, &into))
        .await
        .ok()??;
    if let Some(base) = &base {
        private_git(
            repo,
            stage,
            &[
                "read-tree",
                "-m",
                "-u",
                "--no-recurse-submodules",
                base,
                &target.tree,
            ],
        )
        .await?;
    }
    if !index_names_target_tree(repo, stage, target).await? {
        return None;
    }
    touch(&[&entry, &target.shelf(), &target.repository]);
    Some(())
}

async fn index_names_target_tree(repo: &Path, stage: &Path, target: &Target) -> Option<bool> {
    let written = private_git(repo, stage, &["write-tree"]).await?;
    Some(written.trim_ascii_end() == target.tree.as_bytes())
}

const UNREPLAYABLE_HOOKS: [&str; 1] = ["reference-transaction"];

async fn runs_unreplayable_hook(repo: &Path, target: &Target) -> Option<bool> {
    if !crate::workspace_trust::is_trusted(repo) {
        return Some(false);
    }
    let configured = GitCommand::new(repo, &["config", "--get", "core.hooksPath"])
        .respect_trusted_hooks()
        .run()
        .await
        .ok()?;
    let configured = String::from_utf8(configured.stdout)
        .ok()?
        .trim_end_matches('\n')
        .to_owned();
    let relative = Path::new(&configured);
    if !configured.is_empty() && relative.is_relative() && !configured.starts_with('~') {
        if relative.components().any(|part| {
            !matches!(
                part,
                std::path::Component::Normal(_) | std::path::Component::CurDir
            )
        }) {
            return Some(true);
        }
        for hook in UNREPLAYABLE_HOOKS {
            let path = relative.join(hook);
            let listed = stdout(
                repo,
                &[
                    "ls-tree",
                    "--full-tree",
                    "-z",
                    &target.tree,
                    "--",
                    path.to_str()?,
                ],
            )
            .await?;
            if !listed.is_empty() {
                return Some(true);
            }
        }
        return Some(false);
    }
    let out = GitCommand::new(
        repo,
        &["rev-parse", "--path-format=absolute", "--git-path", "hooks"],
    )
    .respect_trusted_hooks()
    .run()
    .await
    .ok()?;
    let folder = PathBuf::from(String::from_utf8(out.stdout).ok()?.trim_end_matches('\n'));
    Some(
        UNREPLAYABLE_HOOKS
            .iter()
            .any(|hook| is_executable_file(&folder.join(hook))),
    )
}

fn is_executable_file(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.mode() & 0o111 != 0)
}

async fn run_hook(dest: &Path, hook: &str, args: &[&str]) -> Result<(), GitError> {
    let mut all = vec!["hook", "run", "--ignore-missing", hook, "--"];
    all.extend_from_slice(args);
    let out = GitCommand::new(dest, &all)
        .respect_trusted_hooks()
        .run()
        .await?;
    if out.success() {
        Ok(())
    } else {
        Err(out.failure())
    }
}

async fn publish(
    store: &Store,
    repo: &Path,
    dest: &Path,
    stage: &Path,
    target: &Target,
    new_branch: Option<&str>,
    start: &str,
) -> Result<(), GitError> {
    let parent = dest
        .parent()
        .ok_or_else(|| GitError::Failed("The worktree folder has no parent.".into()))?;
    let name = dest
        .file_name()
        .ok_or_else(|| GitError::Failed("The worktree folder has no name.".into()))?;
    let private = stage.join("registration");
    fs::create_dir(&private)?;
    let registration = private.join(name);
    let registered = registration
        .to_str()
        .ok_or_else(|| GitError::Failed("The worktree path is not valid text.".into()))?;
    register_checkout(repo, registered, new_branch, start, true).await?;
    let finish = async {
        if describe(store, &registration, "HEAD").await.as_ref() != Some(target) {
            return Err(GitError::Failed(
                "The checkout settings or starting commit changed.".into(),
            ));
        }
        let index = text(
            &registration,
            &["rev-parse", "--path-format=absolute", "--git-path", "index"],
        )
        .await
        .ok_or_else(|| GitError::Failed("The Git index path is unavailable.".into()))?;
        let files = stage.join("files");
        fs::copy(registration.join(".git"), files.join(".git"))?;
        swap_folders(&files, &registration)?;
        fs::copy(stage.join("index"), index)?;
        if dest.symlink_metadata().is_ok() {
            return Err(GitError::Failed(
                "The worktree folder already exists.".to_owned(),
            ));
        }
        let moved = git(
            repo,
            &[
                "worktree",
                "move",
                "--",
                registered,
                &parent.to_string_lossy(),
            ],
        )
        .await?;
        if moved.success() {
            Ok(())
        } else {
            Err(moved.failure())
        }
    }
    .await;
    if let Err(error) = finish {
        let removed = git(repo, &["worktree", "remove", "--force", "--", registered]).await?;
        if !removed.success() || dest.symlink_metadata().is_ok() {
            return Err(error);
        }
        tracing::debug!(%error, "Checking out the worktree with Git");
        return register_checkout(
            repo,
            &dest.to_string_lossy(),
            None,
            new_branch.unwrap_or(start),
            false,
        )
        .await;
    }
    if !crate::workspace_trust::is_trusted(repo) {
        return Ok(());
    }
    let head = text(dest, &["rev-parse", "HEAD"])
        .await
        .ok_or_else(|| GitError::Failed("Git HEAD is unavailable.".into()))?;
    if let Err(error) = run_hook(dest, "post-index-change", &["1", "0"]).await {
        tracing::debug!(%error, "post-index-change failed");
    }
    run_hook(
        dest,
        "post-checkout",
        &[&"0".repeat(head.len()), &head, "1"],
    )
    .await
}

fn swap_folders(from: &Path, to: &Path) -> io::Result<()> {
    let from = std::ffi::CString::new(from.as_os_str().as_bytes()).map_err(io::Error::other)?;
    let to = std::ffi::CString::new(to.as_os_str().as_bytes()).map_err(io::Error::other)?;
    // SAFETY: both NUL-terminated paths outlive the call.
    if unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_SWAP) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

async fn use_copy(
    store: &Store,
    repo: &Path,
    dest: &Path,
    new_branch: Option<&str>,
    start: &str,
) -> Result<bool, GitError> {
    if !dest.is_absolute() || store.epoch().is_none() {
        return Ok(false);
    }
    let Ok(lock) = store.lock() else {
        return Ok(false);
    };
    if lock.try_lock_shared().is_err() || store.epoch().is_none() {
        return Ok(false);
    }
    let Some(root) = super::cow::toplevel(repo).await else {
        return Ok(false);
    };
    let repo = root.as_path();
    let Some(target) = describe(store, repo, start).await else {
        return Ok(false);
    };
    if !target.shelf().is_dir() || runs_unreplayable_hook(repo, &target).await != Some(false) {
        return Ok(false);
    }
    let Some(parent) = dest.parent() else {
        return Ok(false);
    };
    let Ok(stage) = bruhs_os::temp::Builder::new()
        .prefix(".bruhs-worktree-")
        .tempdir_in(parent)
    else {
        return Ok(false);
    };
    if prepare(repo, &target, stage.path()).await.is_none() {
        return Ok(false);
    }
    Box::pin(publish(
        store,
        repo,
        dest,
        stage.path(),
        &target,
        new_branch,
        start,
    ))
    .await?;
    Ok(true)
}

pub(super) async fn try_checkout(
    repo: &Path,
    dest: &Path,
    new_branch: Option<&str>,
    start: &str,
) -> Result<bool, GitError> {
    let Ok(store) = Store::local() else {
        return Ok(false);
    };
    use_copy(&store, repo, dest, new_branch, start).await
}

#[cfg(test)]
mod tests;
