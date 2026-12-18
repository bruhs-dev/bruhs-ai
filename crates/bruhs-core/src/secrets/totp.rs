//! One-time codes from a Saved login's setup (RFC 6238), made at fill
//! time (D13).

use super::storage::StoredTotp;
use bruhs_models::vault::TotpAlgorithm;
use hmac::{Hmac, Mac};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use zeroize::{Zeroize as _, Zeroizing};

/// A code with less than this left in its period isn't used: the next
/// period's code is, after waiting for it, so a site never gets a code
/// that expires in flight.
const LAST_MILLIS: u64 = 2_000;

/// The code for `unix_secs`: HMAC of the big-endian counter, dynamic
/// truncation, modulo `10^digits`, zero-padded. A setup outside D6's rules
/// never panics here; the keychain blob reader refuses one first.
pub(super) fn totp_code(setup: &StoredTotp, unix_secs: u64) -> String {
    let counter = (unix_secs / setup.period.max(1)).to_be_bytes();
    let digest = match setup.algorithm {
        TotpAlgorithm::Sha1 => mac::<Hmac<sha1::Sha1>>(&setup.secret, &counter),
        TotpAlgorithm::Sha256 => mac::<Hmac<sha2::Sha256>>(&setup.secret, &counter),
        TotpAlgorithm::Sha512 => mac::<Hmac<sha2::Sha512>>(&setup.secret, &counter),
    };
    let offset = usize::from(digest.last().copied().unwrap_or_default() & 0x0f);
    let mut word = [0u8; 4];
    word.copy_from_slice(&digest[offset..offset + 4]);
    let binary = u32::from_be_bytes(word) & 0x7fff_ffff;
    // 10^9 is the largest power of ten a u32 holds.
    let digits = setup.digits.clamp(1, 9);
    let code = binary % 10_u32.pow(digits);
    let width = usize::try_from(digits).unwrap_or(9);
    format!("{code:0width$}")
}

/// The code to type now. With less than 2 s left in the period, wait for
/// the next one (at most 2 s) and use it.
pub(super) async fn totp_now(setup: &StoredTotp) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let now = u64::try_from(now.as_millis()).unwrap_or(u64::MAX);
    let (wait, at) = code_time(now, setup.period);
    if wait > 0 {
        tokio::time::sleep(Duration::from_millis(wait)).await;
    }
    totp_code(setup, at)
}

/// How long to wait (ms) and which second's code to make, at `now_ms`.
fn code_time(now_ms: u64, period: u64) -> (u64, u64) {
    let period_ms = period.max(1).saturating_mul(1_000);
    let left = period_ms - now_ms % period_ms;
    if left < LAST_MILLIS {
        (left, now_ms.saturating_add(left) / 1_000)
    } else {
        (0, now_ms / 1_000)
    }
}

/// An HMAC tag, wiped on drop: it determines the code. HMAC takes a key
/// of any length.
fn mac<M: Mac + hmac::digest::KeyInit>(key: &[u8], message: &[u8]) -> Zeroizing<Vec<u8>> {
    let mut mac =
        <M as hmac::digest::KeyInit>::new_from_slice(key).expect("HMAC takes a key of any length");
    mac.update(message);
    let mut tag = mac.finalize().into_bytes();
    let copy = Zeroizing::new(tag.to_vec());
    tag.as_mut_slice().zeroize();
    copy
}

#[cfg(test)]
mod tests;
