//! Millisecond timestamps and the pure time helpers every surface shares.
//!
//! [`EpochMs`] is the one timestamp type for new wire and storage fields. It
//! holds whole milliseconds since the Unix epoch and is confined to the range
//! an `f64` represents exactly (`±(2^53 - 1)`, JavaScript's
//! `Number.MAX_SAFE_INTEGER`), so converting to and from the browser's `f64`
//! clock never loses precision.

use std::fmt;

use serde::{de, Deserialize, Deserializer, Serialize, Serializer};

use crate::num::ToIntSaturating;

/// Largest magnitude an [`EpochMs`] may have: `2^53 - 1`, the largest integer
/// an `f64` represents exactly. About 285,000 years either side of 1970.
pub const MAX_EPOCH_MS: i64 = 9_007_199_254_740_991;

/// [`MAX_EPOCH_MS`] as an `f64` (exact).
const MAX_EPOCH_MS_F64: f64 = 9_007_199_254_740_991.0;

/// Why a number could not become an [`EpochMs`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum EpochMsError {
    /// `NaN` or an infinity.
    #[error("timestamp is not a finite number")]
    NotFinite,
    /// Outside `±MAX_EPOCH_MS`, where `f64` can no longer hold every value.
    #[error("timestamp is outside the range an f64 holds exactly")]
    OutOfRange,
    /// Has a fractional millisecond; [`EpochMs::from_f64_floor`] accepts it.
    #[error("timestamp has a fractional millisecond")]
    Fractional,
}

/// Whole milliseconds since the Unix epoch, within `±MAX_EPOCH_MS`.
///
/// Serializes as a JSON integer. Deserializes from an integer or an integral
/// float (`1700000000000.0`, which `serde_json` writes for an `f64`); a
/// fractional float is floored, matching how the surfaces used to truncate
/// `f64` clocks into `i64` fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct EpochMs(i64);

impl EpochMs {
    /// 1970-01-01T00:00:00Z.
    pub const UNIX_EPOCH: Self = Self(0);

    /// The system clock. Native only: `SystemTime::now()` panics on
    /// `wasm32-unknown-unknown`, where callers read the browser clock. A clock
    /// set before 1970 reads as the epoch.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn now() -> Self {
        let ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| {
                i64::try_from(elapsed.as_millis()).unwrap_or(MAX_EPOCH_MS)
            });
        Self(ms.min(MAX_EPOCH_MS))
    }

    /// `ms` milliseconds since the epoch.
    pub const fn new(ms: i64) -> Result<Self, EpochMsError> {
        if ms > MAX_EPOCH_MS || ms < -MAX_EPOCH_MS {
            Err(EpochMsError::OutOfRange)
        } else {
            Ok(Self(ms))
        }
    }

    /// A JavaScript clock reading (`Date.now()`), flooring any fractional
    /// millisecond. Rejects `NaN`, infinities and out-of-range values.
    pub fn from_f64_floor(ms: f64) -> Result<Self, EpochMsError> {
        if !ms.is_finite() {
            return Err(EpochMsError::NotFinite);
        }
        let floored = ms.floor();
        if floored.abs() > MAX_EPOCH_MS_F64 {
            return Err(EpochMsError::OutOfRange);
        }
        // In range and integral, so the conversion is exact.
        Ok(Self(floored.to_i64_saturating()))
    }

    /// An `f64` clock reading or timestamp field that must become a
    /// timestamp no matter what: floors any fractional millisecond, clamps
    /// to `±MAX_EPOCH_MS`, and reads `NaN` as the epoch.
    ///
    /// Same result as the `ms as i64` it replaces for every non-negative
    /// timestamp below 2^53 (all real clocks); a pre-1970 fraction floors
    /// rather than truncating toward zero.
    pub fn saturating_from_f64(ms: f64) -> Self {
        if ms.is_nan() {
            return Self::UNIX_EPOCH;
        }
        let clamped = ms.floor().clamp(-MAX_EPOCH_MS_F64, MAX_EPOCH_MS_F64);
        Self(clamped.to_i64_saturating())
    }

    /// An `i64` epoch-milliseconds value (a `bruhs_time` timestamp, a stored
    /// field) that must become a timestamp no matter what: clamps to
    /// `±MAX_EPOCH_MS`, which every real clock reading is far inside.
    pub const fn saturating_from_i64(ms: i64) -> Self {
        if ms > MAX_EPOCH_MS {
            Self(MAX_EPOCH_MS)
        } else if ms < -MAX_EPOCH_MS {
            Self(-MAX_EPOCH_MS)
        } else {
            Self(ms)
        }
    }

    /// Milliseconds since the epoch.
    pub const fn as_millis(self) -> i64 {
        self.0
    }

    /// The same instant as a JavaScript `f64`; exact for every `EpochMs`.
    #[expect(
        clippy::cast_precision_loss,
        reason = "an EpochMs is confined to ±(2^53 - 1), which f64 holds exactly"
    )]
    pub const fn as_f64(self) -> f64 {
        self.0 as f64
    }

    /// `self - earlier` in milliseconds. Cannot overflow: both sides are
    /// within `±2^53`.
    pub const fn millis_since(self, earlier: Self) -> i64 {
        self.0 - earlier.0
    }
}

impl TryFrom<i64> for EpochMs {
    type Error = EpochMsError;

    fn try_from(ms: i64) -> Result<Self, Self::Error> {
        Self::new(ms)
    }
}

/// Lossless: rejects `NaN`, infinities, out-of-range values and fractional
/// milliseconds. Use [`EpochMs::from_f64_floor`] to drop the fraction.
impl TryFrom<f64> for EpochMs {
    type Error = EpochMsError;

    fn try_from(ms: f64) -> Result<Self, Self::Error> {
        if ms.is_finite() && ms.fract() != 0.0 {
            return Err(EpochMsError::Fractional);
        }
        Self::from_f64_floor(ms)
    }
}

impl From<EpochMs> for i64 {
    fn from(ms: EpochMs) -> Self {
        ms.0
    }
}

impl From<EpochMs> for f64 {
    fn from(ms: EpochMs) -> Self {
        ms.as_f64()
    }
}

impl fmt::Display for EpochMs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl Serialize for EpochMs {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_i64(self.0)
    }
}

impl<'de> Deserialize<'de> for EpochMs {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(EpochMsVisitor { legacy: false })
    }
}

/// Reads a timestamp that older records stored as a string. Accepts every
/// shape [`EpochMs`] does, plus numeric strings (`"1700000000000"`, written
/// by the web's `Date.now().to_string()`) and any other string (`"now"`,
/// written by the desktop), which reads as [`EpochMs::UNIX_EPOCH`] so the
/// record sorts as oldest, the way the web sidebar already treated it.
///
/// Use with `#[serde(deserialize_with = "bruhs_models::time::deserialize_legacy")]`.
pub fn deserialize_legacy<'de, D: Deserializer<'de>>(deserializer: D) -> Result<EpochMs, D::Error> {
    deserializer.deserialize_any(EpochMsVisitor { legacy: true })
}

struct EpochMsVisitor {
    legacy: bool,
}

impl<'de> de::Visitor<'de> for EpochMsVisitor {
    type Value = EpochMs;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.legacy {
            f.write_str("epoch milliseconds as a number or string")
        } else {
            f.write_str("epoch milliseconds as a number")
        }
    }

    fn visit_i64<E: de::Error>(self, v: i64) -> Result<EpochMs, E> {
        EpochMs::new(v).map_err(E::custom)
    }

    fn visit_u64<E: de::Error>(self, v: u64) -> Result<EpochMs, E> {
        i64::try_from(v)
            .map_err(|_| E::custom(EpochMsError::OutOfRange))
            .and_then(|v| self.visit_i64(v))
    }

    fn visit_f64<E: de::Error>(self, v: f64) -> Result<EpochMs, E> {
        EpochMs::from_f64_floor(v).map_err(E::custom)
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<EpochMs, E> {
        if !self.legacy {
            return Err(E::invalid_type(de::Unexpected::Str(v), &self));
        }
        Ok(v.trim()
            .parse::<f64>()
            .ok()
            .and_then(|ms| EpochMs::from_f64_floor(ms).ok())
            .unwrap_or(EpochMs::UNIX_EPOCH))
    }
}

/// Number of days in `month` (1 = January … 12 = December) of the proleptic
/// Gregorian `year`; `None` for a month outside `1..=12`.
pub const fn days_in_month(year: i32, month: u32) -> Option<u32> {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => Some(31),
        4 | 6 | 9 | 11 => Some(30),
        2 if is_leap_year(year) => Some(29),
        2 => Some(28),
        _ => None,
    }
}

/// Gregorian leap-year rule.
pub const fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

/// Which relative-time vocabulary [`format_relative_ms`] speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelativeTimeStyle {
    /// Sidebar cards: `now`, `5m`, `3h`, `2d`, `5w`.
    Compact,
    /// Background-task rows: `now`, `5m`, `3h`, `40d` (no weeks).
    CompactDays,
    /// Sync status: `just now`, `12s ago`, `5m ago`, `3h ago`, `2d ago`.
    Ago,
}

/// How long before `now` the instant `then` was, in `style`. Instants in the
/// future read as `now` / `just now`. Every unit is floored.
pub fn format_relative_ms(then: EpochMs, now: EpochMs, style: RelativeTimeStyle) -> String {
    const MINUTE: i64 = 60;
    const HOUR: i64 = 60 * MINUTE;
    const DAY: i64 = 24 * HOUR;
    const WEEK: i64 = 7 * DAY;

    let secs = now.millis_since(then) / 1000;
    match style {
        RelativeTimeStyle::Compact | RelativeTimeStyle::CompactDays => {
            let secs = secs.max(0);
            if secs < MINUTE {
                "now".to_string()
            } else if secs < HOUR {
                format!("{}m", secs / MINUTE)
            } else if secs < DAY {
                format!("{}h", secs / HOUR)
            } else if style == RelativeTimeStyle::CompactDays || secs < WEEK {
                format!("{}d", secs / DAY)
            } else {
                format!("{}w", secs / WEEK)
            }
        }
        RelativeTimeStyle::Ago => {
            if secs < 5 {
                "just now".to_string()
            } else if secs < MINUTE {
                format!("{secs}s ago")
            } else if secs < HOUR {
                format!("{}m ago", secs / MINUTE)
            } else if secs < DAY {
                format!("{}h ago", secs / HOUR)
            } else {
                format!("{}d ago", secs / DAY)
            }
        }
    }
}

#[cfg(test)]
mod tests;
