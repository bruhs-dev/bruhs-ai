//! Semantic Versioning 2.0.0 versions: parsing, display and precedence.
//!
//! Replaces `semver::Version` from the `semver` 1.x crate for the update
//! and registry checks, accepting and rejecting exactly what it does:
//!
//! - `MAJOR.MINOR.PATCH`, each a `u64` without leading zeros;
//! - an optional `-` pre-release and `+` build part, each one or more
//!   dot-separated non-empty identifiers of `[0-9A-Za-z-]`; numeric
//!   pre-release identifiers have no leading zeros (build ones may);
//! - nothing else: no `v` prefix, no whitespace, no trailing text.
//!
//! [`Version::cmp_precedence`] orders by the spec: numbers, then a release
//! above its pre-releases, then pre-release identifiers field by field
//! (numeric ones by value and below alphanumeric ones, which compare in
//! ASCII order; more fields win a tie). Build metadata is ignored.

use std::cmp::Ordering;
use std::fmt;
use std::str::FromStr;

/// A parsed version. Displays as it was written.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Prerelease,
    pub build: BuildMetadata,
}

/// The pre-release part after `-`, empty for a release.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Prerelease(String);

/// The build part after `+`, empty when absent.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct BuildMetadata(String);

impl Prerelease {
    pub fn as_str(&self) -> &str {
        &self.0
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl BuildMetadata {
    pub fn as_str(&self) -> &str {
        &self.0
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// The text is not a semantic version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Error;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("not a semantic version")
    }
}

impl std::error::Error for Error {}

impl Version {
    /// Parses `MAJOR.MINOR.PATCH[-PRE][+BUILD]`.
    pub fn parse(text: &str) -> Result<Self, Error> {
        let (major, rest) = number(text)?;
        let (minor, rest) = number(rest.strip_prefix('.').ok_or(Error)?)?;
        let (patch, rest) = number(rest.strip_prefix('.').ok_or(Error)?)?;
        let (pre, rest) = match rest.strip_prefix('-') {
            Some(rest) => identifiers(rest, true)?,
            None => ("", rest),
        };
        let (build, rest) = match rest.strip_prefix('+') {
            Some(rest) => identifiers(rest, false)?,
            None => ("", rest),
        };
        if !rest.is_empty() {
            return Err(Error);
        }
        Ok(Self {
            major,
            minor,
            patch,
            pre: Prerelease(pre.to_owned()),
            build: BuildMetadata(build.to_owned()),
        })
    }

    /// Precedence per SemVer 2.0.0 §11 (build metadata does not count).
    pub fn cmp_precedence(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => cmp_prerelease(self.pre.as_str(), other.pre.as_str()),
            })
    }
}

impl FromStr for Version {
    type Err = Error;
    fn from_str(text: &str) -> Result<Self, Error> {
        Self::parse(text)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut text = format!("{}.{}.{}", self.major, self.minor, self.patch);
        if !self.pre.is_empty() {
            text.push('-');
            text.push_str(self.pre.as_str());
        }
        if !self.build.is_empty() {
            text.push('+');
            text.push_str(self.build.as_str());
        }
        f.pad(&text)
    }
}

/// A leading `u64` with no leading zero, and the rest.
fn number(text: &str) -> Result<(u64, &str), Error> {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let (number, rest) = text.split_at(digits);
    if number.is_empty() || (number.len() > 1 && number.starts_with('0')) {
        return Err(Error);
    }
    Ok((number.parse().map_err(|_| Error)?, rest))
}

/// A non-empty run of dot-separated identifiers, and the rest of the text
/// from the first byte that cannot continue it.
fn identifiers(text: &str, pre: bool) -> Result<(&str, &str), Error> {
    let allowed = |b: &u8| b.is_ascii_alphanumeric() || *b == b'-';
    let mut end = 0;
    loop {
        let len = text[end..].bytes().take_while(allowed).count();
        let identifier = &text[end..end + len];
        let numeric_with_leading_zero = identifier.len() > 1
            && identifier.starts_with('0')
            && identifier.bytes().all(|b| b.is_ascii_digit());
        if identifier.is_empty() || (pre && numeric_with_leading_zero) {
            return Err(Error);
        }
        end += len;
        if text.as_bytes().get(end) == Some(&b'.') {
            end += 1;
        } else {
            return Ok(text.split_at(end));
        }
    }
}

fn cmp_prerelease(a: &str, b: &str) -> Ordering {
    let numeric = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    let mut b_parts = b.split('.');
    for a in a.split('.') {
        let Some(b) = b_parts.next() else {
            return Ordering::Greater;
        };
        let order = match (numeric(a), numeric(b)) {
            // No leading zeros, so the longer number is the larger.
            (true, true) => a.len().cmp(&b.len()).then_with(|| a.cmp(b)),
            (true, false) => Ordering::Less,
            (false, true) => Ordering::Greater,
            (false, false) => a.cmp(b),
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    if b_parts.next().is_some() {
        Ordering::Less
    } else {
        Ordering::Equal
    }
}

#[cfg(test)]
mod tests;
