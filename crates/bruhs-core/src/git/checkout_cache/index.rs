use sha1::{Digest, Sha1};
use std::{
    ffi::OsStr,
    fs,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::Path,
};

const HEADER: usize = 12;
const CHECKSUM: usize = 20;
const V2_SHA1_ENTRY_FIXED_LEN: usize = 62;

const OFFSET_CTIME: usize = 0;
const OFFSET_CTIME_NS: usize = 4;
const OFFSET_MTIME: usize = 8;
const OFFSET_MTIME_NS: usize = 12;
const OFFSET_DEV: usize = 16;
const OFFSET_INO: usize = 20;
const OFFSET_MODE: usize = 24;
const OFFSET_UID: usize = 28;
const OFFSET_GID: usize = 32;
const OFFSET_SIZE: usize = 36;
const OFFSET_FLAGS: usize = 60;

const ASSUME_VALID: u16 = 0x8000;
const EXTENDED: u16 = 0x4000;
const STAGE: u16 = 0x3000;
const NAME_LENGTH: u16 = 0x0fff;

const REGULAR: u32 = 0o100_644;
const EXECUTABLE: u32 = 0o100_755;
const SYMLINK: u32 = 0o120_000;
const GITLINK: u32 = 0o160_000;

fn read_u32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(
        bytes.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}

fn low32(value: u64) -> u32 {
    u32::try_from(value & u64::from(u32::MAX)).unwrap_or_default()
}

fn low32_signed(value: i64) -> u32 {
    low32(u64::from_ne_bytes(value.to_ne_bytes()))
}

fn is_path_git_can_write(name: &[u8]) -> bool {
    !name.is_empty()
        && name.split(|&b| b == b'/').all(|part| {
            !part.is_empty() && part != b"." && part != b".." && !part.eq_ignore_ascii_case(b".git")
        })
}

pub(super) fn retarget(index: &[u8], files: &Path) -> Option<Vec<u8>> {
    let body_end = index.len().checked_sub(CHECKSUM)?;
    let (body, checksum) = index.split_at(body_end);
    if body.get(..4)? != b"DIRC" || read_u32(body, 4)? != 2 || Sha1::digest(body)[..] != *checksum {
        return None;
    }
    let count = read_u32(body, 8)?;
    let mut out = body.get(..HEADER)?.to_vec();
    let mut at = HEADER;
    for _ in 0..count {
        let fixed = body.get(at..at.checked_add(V2_SHA1_ENTRY_FIXED_LEN)?)?;
        let flags = u16::from_be_bytes(fixed.get(OFFSET_FLAGS..OFFSET_FLAGS + 2)?.try_into().ok()?);
        if flags & (ASSUME_VALID | EXTENDED | STAGE) != 0 {
            return None;
        }
        let name_start = at + V2_SHA1_ENTRY_FIXED_LEN;
        let name_len = match flags & NAME_LENGTH {
            NAME_LENGTH => body.get(name_start..)?.iter().position(|&b| b == 0)?,
            short => usize::from(short),
        };
        let name = body.get(name_start..name_start + name_len)?;
        let entry_len = nul_padded_v2_entry_len(name_len);
        let padding = body.get(name_start + name_len..at + entry_len)?;
        if !is_path_git_can_write(name) || padding.iter().any(|&b| b != 0) {
            return None;
        }
        let mut entry = body.get(at..at + entry_len)?.to_vec();
        let path = files.join(OsStr::from_bytes(name));
        let stat = fs::symlink_metadata(&path).ok()?;
        let mode = read_u32(&entry, OFFSET_MODE)?;
        let matches_kind = match mode {
            GITLINK => stat.is_dir() && fs::read_dir(&path).ok()?.next().is_none(),
            SYMLINK => stat.is_symlink(),
            REGULAR | EXECUTABLE => {
                stat.is_file() && (stat.mode() & 0o100 != 0) == (mode == EXECUTABLE)
            }
            _ => false,
        };
        if !matches_kind {
            return None;
        }
        if mode != GITLINK {
            if read_u32(&entry, OFFSET_SIZE)? != low32(stat.size())
                || read_u32(&entry, OFFSET_MTIME)? != low32_signed(stat.mtime())
                || read_u32(&entry, OFFSET_MTIME_NS)? != low32_signed(stat.mtime_nsec())
            {
                return None;
            }
            for (field, value) in [
                (OFFSET_CTIME, low32_signed(stat.ctime())),
                (OFFSET_CTIME_NS, low32_signed(stat.ctime_nsec())),
                (OFFSET_DEV, low32(stat.dev())),
                (OFFSET_INO, low32(stat.ino())),
                (OFFSET_UID, stat.uid()),
                (OFFSET_GID, stat.gid()),
            ] {
                entry[field..field + 4].copy_from_slice(&value.to_be_bytes());
            }
        }
        out.extend_from_slice(&entry);
        at += entry_len;
    }
    while at < body.len() {
        let signature = body.get(at..at + 4)?;
        let size = usize::try_from(read_u32(body, at + 4)?).ok()?;
        if !signature[0].is_ascii_uppercase() {
            return None;
        }
        at = at.checked_add(8)?.checked_add(size)?;
    }
    if at != body.len() {
        return None;
    }
    let sum = Sha1::digest(&out);
    out.extend_from_slice(&sum);
    Some(out)
}

fn nul_padded_v2_entry_len(name_len: usize) -> usize {
    (V2_SHA1_ENTRY_FIXED_LEN + name_len + 1).next_multiple_of(8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::clone_fs;
    use std::fs::File;
    use std::os::unix::fs::{symlink, PermissionsExt};
    use std::process::Command;

    fn entry(files: &Path, name: &str, mode: u32) -> Vec<u8> {
        let stat = fs::symlink_metadata(files.join(name)).unwrap();
        let mut bytes = Vec::new();
        for value in [
            low32_signed(stat.ctime()),
            low32_signed(stat.ctime_nsec()),
            low32_signed(stat.mtime()),
            low32_signed(stat.mtime_nsec()),
            low32(stat.dev()),
            low32(stat.ino()),
            mode,
            stat.uid(),
            stat.gid(),
            if mode == GITLINK {
                0
            } else {
                low32(stat.size())
            },
        ] {
            bytes.extend_from_slice(&value.to_be_bytes());
        }
        bytes.extend_from_slice(&[0xab; 20]);
        let len = u16::try_from(name.len()).unwrap();
        bytes.extend_from_slice(&len.to_be_bytes());
        bytes.extend_from_slice(name.as_bytes());
        let padded = (V2_SHA1_ENTRY_FIXED_LEN + name.len() + 1).next_multiple_of(8);
        bytes.resize(padded, 0);
        bytes
    }

    fn index(entries: &[Vec<u8>], extensions: &[u8]) -> Vec<u8> {
        let mut bytes = b"DIRC".to_vec();
        bytes.extend_from_slice(&2u32.to_be_bytes());
        bytes.extend_from_slice(&u32::try_from(entries.len()).unwrap().to_be_bytes());
        for entry in entries {
            bytes.extend_from_slice(entry);
        }
        bytes.extend_from_slice(extensions);
        let sum = Sha1::digest(&bytes);
        bytes.extend_from_slice(&sum);
        bytes
    }

    fn extension(signature: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut bytes = signature.to_vec();
        bytes.extend_from_slice(&u32::try_from(data.len()).unwrap().to_be_bytes());
        bytes.extend_from_slice(data);
        bytes
    }

    struct Fixture {
        _dir: bruhs_os::temp::TempDir,
        source: std::path::PathBuf,
        clone: std::path::PathBuf,
        entries: Vec<Vec<u8>>,
    }

    fn fixture() -> Fixture {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let source = dir.path().join("source");
        fs::create_dir_all(source.join("bin")).unwrap();
        fs::create_dir(source.join("module")).unwrap();
        fs::write(source.join("README"), "hello\n").unwrap();
        fs::write(source.join("bin/run"), "#!/bin/sh\n").unwrap();
        fs::set_permissions(source.join("bin/run"), fs::Permissions::from_mode(0o755)).unwrap();
        symlink("README", source.join("link")).unwrap();
        let entries = vec![
            entry(&source, "README", REGULAR),
            entry(&source, "bin/run", EXECUTABLE),
            entry(&source, "link", SYMLINK),
            entry(&source, "module", GITLINK),
        ];
        let clone = dir.path().join("clone");
        clone_fs::clone_path(&source, &clone).unwrap();
        Fixture {
            _dir: dir,
            source,
            clone,
            entries,
        }
    }

    fn field(entry: &[u8], at: usize) -> u32 {
        read_u32(entry, at).unwrap()
    }

    #[test]
    fn checkout_cache_retarget_records_the_clone_identity() {
        let f = fixture();
        let out = retarget(&index(&f.entries, &[]), &f.clone).expect("clone matches");
        let (body, sum) = out.split_at(out.len() - CHECKSUM);
        assert_eq!(Sha1::digest(body)[..], *sum);
        let mut at = HEADER;
        for (name, before) in [("README", &f.entries[0]), ("bin/run", &f.entries[1])] {
            let after = &body[at..at + before.len()];
            let clone = fs::symlink_metadata(f.clone.join(name)).unwrap();
            assert_eq!(field(after, OFFSET_INO), low32(clone.ino()), "{name}");
            assert_eq!(
                field(after, OFFSET_CTIME),
                low32_signed(clone.ctime()),
                "{name}"
            );
            assert_eq!(
                field(after, OFFSET_CTIME_NS),
                low32_signed(clone.ctime_nsec()),
                "{name}"
            );
            assert_ne!(
                field(after, OFFSET_INO),
                field(before, OFFSET_INO),
                "{name} is a new inode"
            );
            for kept in [OFFSET_MTIME, OFFSET_MTIME_NS, OFFSET_MODE, OFFSET_SIZE] {
                assert_eq!(field(after, kept), field(before, kept), "{name} {kept}");
            }
            assert_eq!(
                after[OFFSET_SIZE + 4..],
                before[OFFSET_SIZE + 4..],
                "{name} name and object"
            );
            at += before.len();
        }
    }

    type DescribedCloneEditAfterIndex = (&'static str, fn(&Path));

    #[test]
    fn checkout_cache_retarget_refuses_a_clone_that_differs() {
        let changes: [DescribedCloneEditAfterIndex; 6] = [
            ("content size", |c| {
                fs::write(c.join("README"), "changed\n!").unwrap()
            }),
            ("modification time", |c| {
                File::options()
                    .write(true)
                    .open(c.join("README"))
                    .unwrap()
                    .set_modified(std::time::SystemTime::UNIX_EPOCH)
                    .unwrap();
            }),
            ("executable bit", |c| {
                fs::set_permissions(c.join("README"), fs::Permissions::from_mode(0o755)).unwrap();
            }),
            ("file replaced by a symlink", |c| {
                fs::remove_file(c.join("README")).unwrap();
                symlink("bin/run", c.join("README")).unwrap();
            }),
            ("populated gitlink", |c| {
                fs::write(c.join("module/x"), "").unwrap()
            }),
            ("missing file", |c| {
                fs::remove_file(c.join("bin/run")).unwrap()
            }),
        ];
        for (what, change) in changes {
            let f = fixture();
            let original = index(&f.entries, &[]);
            assert!(retarget(&original, &f.clone).is_some(), "{what}");
            change(&f.clone);
            assert!(retarget(&original, &f.clone).is_none(), "{what}");
        }
    }

    #[test]
    fn checkout_cache_retarget_refuses_indexes_it_cannot_vouch_for() {
        let f = fixture();
        let good = index(&f.entries, &[]);
        let mut damaged = good.clone();
        let last = damaged.len() - 1;
        damaged[last] ^= 1;
        let mut version_3 = good.clone();
        version_3[7] = 3;
        let with_flag = |flag: u16| {
            let mut entries = f.entries.clone();
            let flags = u16::from_be_bytes(
                entries[0][OFFSET_FLAGS..OFFSET_FLAGS + 2]
                    .try_into()
                    .unwrap(),
            );
            entries[0][OFFSET_FLAGS..OFFSET_FLAGS + 2]
                .copy_from_slice(&(flags | flag).to_be_bytes());
            index(&entries, &[])
        };
        let mut unknown_mode = f.entries.clone();
        unknown_mode[0][OFFSET_MODE..OFFSET_MODE + 4].copy_from_slice(&0o100_664u32.to_be_bytes());
        for (what, bytes) in [
            ("bad checksum", damaged),
            ("version 3", version_3),
            ("assume valid", with_flag(ASSUME_VALID)),
            ("conflict stage", with_flag(0x1000)),
            ("unknown mode", index(&unknown_mode, &[])),
            (
                "split index link",
                index(&f.entries, &extension(b"link", &[0; 20])),
            ),
            ("truncated", good[..good.len() - 30].to_vec()),
        ] {
            assert!(retarget(&bytes, &f.clone).is_none(), "{what}");
        }
        for name in [".git/config", "a/../README", "x/.GIT/y", "a//b", "./README"] {
            let mut bad = entry(&f.source, "README", REGULAR);
            let len = u16::try_from(name.len()).unwrap();
            bad[OFFSET_FLAGS..OFFSET_FLAGS + 2].copy_from_slice(&len.to_be_bytes());
            bad.truncate(V2_SHA1_ENTRY_FIXED_LEN);
            bad.extend_from_slice(name.as_bytes());
            bad.resize(
                (V2_SHA1_ENTRY_FIXED_LEN + name.len() + 1).next_multiple_of(8),
                0,
            );
            assert!(retarget(&index(&[bad], &[]), &f.clone).is_none(), "{name}");
        }
    }

    #[test]
    fn checkout_cache_retarget_drops_optional_extensions() {
        let f = fixture();
        let extensions = [
            extension(b"TREE", b"\x001 0\n"),
            extension(b"UNTR", b"anything"),
            extension(b"FSMN", b"token"),
        ]
        .concat();
        let out = retarget(&index(&f.entries, &extensions), &f.clone).unwrap();
        let entries_end = HEADER + f.entries.iter().map(Vec::len).sum::<usize>();
        assert_eq!(out.len(), entries_end + CHECKSUM, "only entries remain");
    }

    #[test]
    fn checkout_cache_retarget_lets_git_trust_the_clone_unread() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let repo = dir.path().join("repo");
        let source = dir.path().join("source");
        fs::create_dir_all(source.join("src")).unwrap();
        fs::write(source.join("src/lib.rs"), "fn main() {}\n").unwrap();
        fs::write(source.join("tool"), "#!/bin/sh\n").unwrap();
        fs::set_permissions(source.join("tool"), fs::Permissions::from_mode(0o755)).unwrap();
        symlink("tool", source.join("alias")).unwrap();
        let git = |work: &Path, index: &Path, args: &[&str]| {
            Command::new("git")
                .args(["-c", "index.version=2", "-c", "core.splitIndex=false"])
                .args(args)
                .current_dir(work)
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_DIR", &repo)
                .env("GIT_WORK_TREE", work)
                .env("GIT_INDEX_FILE", index)
                .status()
                .unwrap()
        };
        assert!(Command::new("git")
            .args(["init", "-q", "--bare"])
            .arg(&repo)
            .status()
            .unwrap()
            .success());
        let source_index = dir.path().join("source-index");
        assert!(git(&source, &source_index, &["add", "-A"]).success());
        let past_the_racy_index_window = std::time::Duration::from_millis(20);
        std::thread::sleep(past_the_racy_index_window);
        assert!(git(&source, &source_index, &["update-index", "--refresh", "-q"]).success());
        let clone = dir.path().join("clone");
        clone_fs::clone_path(&source, &clone).unwrap();
        let clone_index = dir.path().join("clone-index");
        fs::copy(&source_index, &clone_index).unwrap();
        let copied_index_matches_clone =
            git(&clone, &clone_index, &["diff-files", "--quiet"]).success();
        assert!(!copied_index_matches_clone);
        let out = retarget(&fs::read(&source_index).unwrap(), &clone).unwrap();
        fs::write(&clone_index, out).unwrap();
        assert!(git(&clone, &clone_index, &["diff-files", "--quiet"]).success());
    }
}
