//! Bruhs Connect identity: the desktop's lasting key and owner id.
//!
//! Phones pin the SHA-256 of this key's public half (carried in the pairing
//! link) instead of trusting a certificate authority, so same-network pairing
//! needs no certificate, proxy or tunnel. The owner id keeps paired devices
//! valid across desktop restarts; replacing the identity signs every phone out.
use super::{MobileError, MobileResult};
use bruhs_models::{base64, mobile::HostPin, Uuid};
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    path::Path,
    sync::Arc,
};
use tokio_rustls::rustls::{
    self,
    pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer},
    sign::{CertifiedKey, SigningKey},
};
use zeroize::Zeroizing;

const IDENTITY_BYTES: usize = 16 * 1024;
const IDENTITY_VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    version: u32,
    owner: Uuid,
    /// PKCS#8 ECDSA P-256 private key, standard base64.
    key: String,
}

/// The desktop's lasting Bruhs Connect key. Cloning shares the loaded key.
#[derive(Clone)]
pub struct MobileIdentity(Arc<Inner>);
struct Inner {
    owner: Uuid,
    key: Arc<dyn SigningKey>,
    spki: Vec<u8>,
    peer_key: Zeroizing<[u8; 32]>,
    pin: HostPin,
}

impl MobileIdentity {
    /// Loads the identity at `path`, creating it (0600, in a 0700 folder) on first use.
    /// A damaged file is an error, never silently replaced: phones would stop trusting it.
    pub fn load_or_create(path: &Path) -> MobileResult<Self> {
        let directory = path.parent().ok_or(MobileError::Storage)?;
        std::fs::create_dir_all(directory).map_err(|_| MobileError::Storage)?;
        if std::fs::symlink_metadata(directory)
            .map_err(|_| MobileError::Storage)?
            .file_type()
            .is_symlink()
        {
            return Err(MobileError::Storage);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(directory, std::fs::Permissions::from_mode(0o700))
                .map_err(|_| MobileError::Storage)?;
        }
        match read(path)? {
            Some(bytes) => Self::decode(&bytes),
            None => {
                let created = generate()?;
                let bytes =
                    Zeroizing::new(serde_json::to_vec(&created).map_err(|_| MobileError::Storage)?);
                let mut file = bruhs_os::temp::NamedTempFile::new_in(directory)
                    .map_err(|_| MobileError::Storage)?;
                file.write_all(&bytes)
                    .and_then(|()| file.flush())
                    .and_then(|()| file.as_file().sync_all())
                    .map_err(|_| MobileError::Storage)?;
                if file.persist_noclobber(path).is_err() {
                    // Another window created it first: use that one.
                    let bytes = read(path)?.ok_or(MobileError::Storage)?;
                    return Self::decode(&bytes);
                }
                #[cfg(unix)]
                std::fs::File::open(directory)
                    .and_then(|directory| directory.sync_all())
                    .map_err(|_| MobileError::Storage)?;
                Self::from_stored(&created)
            }
        }
    }
    /// Deletes the identity so the next start makes a new key and owner.
    /// Every paired phone must pair again afterwards.
    pub fn reset(path: &Path) -> MobileResult<()> {
        match std::fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(MobileError::Storage),
        }
    }
    fn decode(bytes: &[u8]) -> MobileResult<Self> {
        let stored: Stored = serde_json::from_slice(bytes).map_err(|_| damaged())?;
        if stored.version != IDENTITY_VERSION {
            return Err(MobileError::Invalid(
                "This Bruhs Connect key was made by a newer Bruhs. Update Bruhs to use it.".into(),
            ));
        }
        Self::from_stored(&stored)
    }
    fn from_stored(stored: &Stored) -> MobileResult<Self> {
        let der = Zeroizing::new(
            base64::STANDARD
                .decode(stored.key.as_bytes())
                .map_err(|_| damaged())?,
        );
        let provider = rustls::crypto::ring::default_provider();
        let key = provider
            .key_provider
            .load_private_key(PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(der.to_vec())))
            .map_err(|_| damaged())?;
        if key.algorithm() != rustls::SignatureAlgorithm::ECDSA {
            return Err(damaged());
        }
        let spki = key.public_key().ok_or_else(damaged)?.as_ref().to_vec();
        let mut peer_key = Zeroizing::new([0; 32]);
        let salt = ring::hkdf::Salt::new(ring::hkdf::HKDF_SHA256, b"bruhs-connect-v1");
        salt.extract(&der)
            .expand(&[b"iroh host Ed25519 seed"], ring::hkdf::HKDF_SHA256)
            .and_then(|key| key.fill(&mut *peer_key))
            .map_err(|_| damaged())?;
        Ok(Self(Arc::new(Inner {
            peer_key,
            owner: stored.owner,
            pin: HostPin::of_public_key(&spki),
            spki,
            key,
        })))
    }
    pub(super) fn peer_key(&self) -> &[u8; 32] {
        &self.0.peer_key
    }
    /// Stable id that paired devices are bound to.
    pub fn owner(&self) -> Uuid {
        self.0.owner
    }
    /// What a phone pins: SHA-256 of the public key's SubjectPublicKeyInfo.
    pub fn pin(&self) -> HostPin {
        self.0.pin
    }
    /// DER SubjectPublicKeyInfo of the public key.
    pub fn public_key(&self) -> &[u8] {
        &self.0.spki
    }
    /// TLS 1.3 server config presenting only this raw public key (RFC 7250).
    pub(super) fn server_config(&self) -> MobileResult<rustls::ServerConfig> {
        let certified = CertifiedKey::new(
            vec![CertificateDer::from(self.0.spki.clone())],
            self.0.key.clone(),
        );
        Ok(rustls::ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|_| MobileError::Storage)?
        .with_no_client_auth()
        .with_cert_resolver(Arc::new(
            rustls::server::AlwaysResolvesServerRawPublicKeys::new(Arc::new(certified)),
        )))
    }
}
impl std::fmt::Debug for MobileIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MobileIdentity")
            .field("owner", &self.0.owner)
            .field("pin", &self.0.pin)
            .finish_non_exhaustive()
    }
}

/// Fixed Bruhs Connect port, so a phone's saved address survives restarts.
pub const CONNECT_PORT: u16 = 7411;

/// `https://<this computer's Bonjour name>.local:<port>/`. The name survives
/// address changes on the network; phones resolve it with multicast DNS.
pub fn same_network_origin(port: u16) -> MobileResult<url::Url> {
    let name = local_host_name().ok_or_else(|| {
        MobileError::Invalid(
            "This computer has no local network name. Set one in System Settings → General → Sharing."
                .into(),
        )
    })?;
    url::Url::parse(&format!("https://{name}.local:{port}/")).map_err(|_| {
        MobileError::Invalid("This computer's local network name is not a valid address.".into())
    })
}
/// This computer's address on its default-route network, for pairing-link hints.
/// Opening a UDP socket toward a documentation address sends nothing; it only
/// asks the system which local address it would use.
pub(super) fn network_addresses() -> Vec<std::net::IpAddr> {
    let probe = || {
        let socket = std::net::UdpSocket::bind((std::net::Ipv4Addr::UNSPECIFIED, 0)).ok()?;
        socket
            .connect((std::net::Ipv4Addr::new(192, 0, 2, 1), 9))
            .ok()?;
        let address = socket.local_addr().ok()?.ip();
        (!address.is_loopback() && !address.is_unspecified()).then_some(address)
    };
    probe().into_iter().collect()
}
fn local_host_name() -> Option<String> {
    #[cfg(target_os = "macos")]
    let raw = std::process::Command::new("/usr/sbin/scutil")
        .args(["--get", "LocalHostName"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok());
    #[cfg(not(target_os = "macos"))]
    let raw = std::fs::read_to_string("/proc/sys/kernel/hostname")
        .ok()
        .or_else(|| std::env::var("HOSTNAME").ok());
    let name = raw?.trim().trim_end_matches(".local").to_ascii_lowercase();
    (!name.is_empty()
        && name.len() <= 63
        && !name.starts_with('-')
        && !name.ends_with('-')
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
    .then_some(name)
}

fn damaged() -> MobileError {
    MobileError::Invalid(
        "The Bruhs Connect key is damaged. Reset Bruhs Connect to make a new one, then pair your phones again."
            .into(),
    )
}
fn generate() -> MobileResult<Stored> {
    let rng = ring::rand::SystemRandom::new();
    let document = ring::signature::EcdsaKeyPair::generate_pkcs8(
        &ring::signature::ECDSA_P256_SHA256_ASN1_SIGNING,
        &rng,
    )
    .map_err(|_| MobileError::Storage)?;
    Ok(Stored {
        version: IDENTITY_VERSION,
        owner: Uuid::new_v4(),
        key: base64::STANDARD.encode(document.as_ref()),
    })
}
fn read(path: &Path) -> MobileResult<Option<Zeroizing<Vec<u8>>>> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = match options.open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(MobileError::Storage),
    };
    let meta = file.metadata().map_err(|_| MobileError::Storage)?;
    if !meta.is_file() {
        return Err(MobileError::Storage);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o077 != 0 {
            return Err(MobileError::Invalid(
                "Other users can read the Bruhs Connect key. Reset Bruhs Connect to make a private one."
                    .into(),
            ));
        }
    }
    let mut bytes = Zeroizing::new(Vec::new());
    file.take(u64::try_from(IDENTITY_BYTES).unwrap_or(u64::MAX) + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| MobileError::Storage)?;
    if bytes.len() > IDENTITY_BYTES {
        return Err(damaged());
    }
    Ok(Some(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_network_origin_is_a_local_https_origin() {
        let origin = same_network_origin(CONNECT_PORT).unwrap();
        assert_eq!(origin.scheme(), "https");
        assert_eq!(origin.port(), Some(CONNECT_PORT));
        assert_eq!(origin.path(), "/");
        assert!(origin.host_str().unwrap().ends_with(".local"));
    }

    #[test]
    fn identity_is_created_private_and_reloads_the_same_key() {
        let root = bruhs_os::temp::tempdir().unwrap();
        let path = root.path().join("mobile/identity.json");
        let first = MobileIdentity::load_or_create(&path).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let again = MobileIdentity::load_or_create(&path).unwrap();
        assert_eq!(first.pin(), again.pin());
        assert_eq!(first.owner(), again.owner());
        assert!(first.0.pin.matches(first.public_key()));
        MobileIdentity::reset(&path).unwrap();
        let fresh = MobileIdentity::load_or_create(&path).unwrap();
        assert_ne!(first.pin(), fresh.pin());
        assert_ne!(first.owner(), fresh.owner());
    }

    #[test]
    fn damaged_or_shared_identity_is_refused_not_replaced() {
        let root = bruhs_os::temp::tempdir().unwrap();
        let path = root.path().join("mobile/identity.json");
        MobileIdentity::load_or_create(&path).unwrap();
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .truncate(true)
            .open(&path)
            .unwrap();
        file.write_all(b"{\"version\":1}").unwrap();
        drop(file);
        assert!(MobileIdentity::load_or_create(&path).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"{\"version\":1}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            MobileIdentity::reset(&path).unwrap();
            MobileIdentity::load_or_create(&path).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert!(MobileIdentity::load_or_create(&path).is_err());
        }
    }
}
