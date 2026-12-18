//! The capture daemon's per-launch bearer token: where the daemon writes it
//! and what it looks like. The daemon (`bruhs-capture`) writes a fresh token
//! at every launch; native clients (`bruhs-core`, `bruhs-desktop`) read it and
//! send `Authorization: Bearer <token>`. Browsers never see it.

/// Overrides the token file location for the daemon and every client.
pub const TOKEN_FILE_ENV: &str = "BRUHS_CAPTURE_TOKEN_FILE";
/// Directory under the app's local data directory
/// (`~/Library/Application Support/dev.bruhs.bruhs-ai` on macOS).
pub const TOKEN_DIR: &str = "capture";
/// File name inside [`TOKEN_DIR`].
pub const TOKEN_FILE: &str = "daemon-token";
/// 32 random bytes, hex encoded.
pub const TOKEN_HEX_LEN: usize = 64;

/// The token as read from its file, if it has the expected shape
/// (64 lowercase hex digits, surrounding whitespace ignored).
pub fn parse_token(contents: &str) -> Option<&str> {
    let token = contents.trim();
    (token.len() == TOKEN_HEX_LEN
        && token
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)))
    .then_some(token)
}

#[cfg(test)]
mod tests;
