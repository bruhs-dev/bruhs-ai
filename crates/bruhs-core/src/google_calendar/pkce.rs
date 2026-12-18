//! PKCE verifier/challenge generation per RFC 7636.
//!
//! Verifier: 43–128 chars from the URL-safe set `[A-Za-z0-9-._~]`.
//! Challenge: BASE64URL-NO-PAD(SHA256(verifier)).
//!
//! We generate 128-char verifiers — the maximum allowed — for maximum
//! entropy. The state token is generated the same way but only needs to
//! be unique and unguessable; 32 chars is plenty.

use bruhs_models::base64::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};

const VERIFIER_LEN: usize = 128;
const STATE_LEN: usize = 32;
const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~";

/// Random URL-safe string of `len` characters drawn from the RFC 7636
/// unreserved set.
fn random_unreserved(len: usize) -> String {
    (0..len)
        .map(|_| char::from(ALPHABET[bruhs_random::below(ALPHABET.len())]))
        .collect()
}

/// Returns `(verifier, challenge)`. Verifier is plain text; challenge is
/// BASE64URL(SHA256(verifier)) without padding.
pub fn generate_verifier_and_challenge() -> (String, String) {
    let verifier = random_unreserved(VERIFIER_LEN);
    let challenge = challenge_for_verifier(&verifier);
    (verifier, challenge)
}

/// Pure derivation step — exposed so the OAuth code can re-derive the
/// challenge for log/debug without holding onto it separately.
pub fn challenge_for_verifier(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

/// Random URL-safe state token. Single-use, TTL'd by the PendingPkceCache.
pub fn generate_state() -> String {
    random_unreserved(STATE_LEN)
}

#[cfg(test)]
mod tests;
