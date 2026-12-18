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
mod tests;
