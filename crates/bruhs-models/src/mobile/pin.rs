//! Bruhs Connect host pin. A desktop serving phones on the local network
//! has no certificate a phone already trusts, so the pairing link carries
//! the SHA-256 of the desktop's TLS public key (its DER
//! SubjectPublicKeyInfo) and the phone accepts that key and no other.
use sha2::{Digest, Sha256};
use std::fmt;

/// Pairing-link fragment key for the one-use secret.
pub const PAIR_PARAM: &str = "pair";
/// The pairing-link fragment parameter that carries a [`HostPin`].
pub const PIN_PARAM: &str = "pin";
/// Repeated pairing-link parameter with the computer's current network addresses.
/// Phones use them when the `.local` name does not resolve; the pin still decides trust.
pub const ADDR_PARAM: &str = "addr";
/// Most address hints a pairing link carries.
pub const MAX_ADDRESS_HINTS: usize = 4;

/// SHA-256 of a TLS public key, written as 64 lowercase hex digits.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct HostPin([u8; 32]);

impl HostPin {
    /// The pin of a DER SubjectPublicKeyInfo.
    pub fn of_public_key(spki_der: &[u8]) -> Self {
        Self(Sha256::digest(spki_der).into())
    }

    /// Reads exactly 64 lowercase hex digits; anything else is not a pin.
    pub fn parse(text: &str) -> Option<Self> {
        let bytes = text.as_bytes();
        if bytes.len() != 64 {
            return None;
        }
        let mut pin = [0_u8; 32];
        for (index, [high, low]) in bytes.as_chunks::<2>().0.iter().enumerate() {
            pin[index] = (digit(*high)? << 4) | digit(*low)?;
        }
        Some(Self(pin))
    }

    /// Whether `spki_der` is the key this pin names.
    pub fn matches(&self, spki_der: &[u8]) -> bool {
        Self::of_public_key(spki_der) == *self
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

fn digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}

impl fmt::Display for HostPin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

impl fmt::Debug for HostPin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "HostPin({self})")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pin_round_trips_through_its_text() {
        let pin = HostPin::of_public_key(b"public key");
        let text = pin.to_string();
        assert_eq!(text.len(), 64);
        assert_eq!(HostPin::parse(&text), Some(pin));
        assert!(pin.matches(b"public key"));
        assert!(!pin.matches(b"another key"));
    }

    #[test]
    fn only_64_lowercase_hex_digits_are_a_pin() {
        let text = HostPin::of_public_key(b"k").to_string();
        for bad in [
            String::new(),
            text[..63].to_owned(),
            format!("{text}0"),
            text.to_uppercase(),
            format!("{}g", &text[..63]),
            format!(" {}", &text[1..]),
        ] {
            assert_eq!(HostPin::parse(&bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_pin_is_the_sha256_of_the_key() {
        // SHA-256("abc"), the FIPS 180-2 test vector.
        assert_eq!(
            HostPin::of_public_key(b"abc").to_string(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
