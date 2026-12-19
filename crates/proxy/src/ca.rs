mod public_cert;
pub use public_cert::read_public_cert;

use rcgen::KeyUsagePurpose;
use rcgen::{BasicConstraints, CertificateParams, DistinguishedName, DnType, IsCa, KeyPair};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use tracing::{info, warn};

const CA_DIR: &str = ".qianlier/ca";
const CA_CERT_FILE: &str = "root-ca.pem";
const CA_KEY_FILE: &str = "root-ca-key.pem";
const CA_ALGO_FILE: &str = "ca-algorithm.txt";
/// Advisory flock target serialising first-use generation across processes.
const CA_INIT_LOCK_FILE: &str = ".ca-init.lock";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaAlgorithm {
    Rsa2048,
    EcdsaP256,
}

impl CaAlgorithm {
    fn from_str(s: &str) -> Option<Self> {
        match s.trim() {
            "rsa2048" => Some(CaAlgorithm::Rsa2048),
            "ecdsa-p256" => Some(CaAlgorithm::EcdsaP256),
            _ => None,
        }
    }

    fn as_str(&self) -> &str {
        match self {
            CaAlgorithm::Rsa2048 => "rsa2048",
            CaAlgorithm::EcdsaP256 => "ecdsa-p256",
        }
    }
}

#[derive(Debug, Clone)]
pub struct RootCa {
    pub cert_pem: String,
    pub key_pem: String,
    pub algorithm: CaAlgorithm,
    ca_dir: PathBuf,
}

impl RootCa {
    pub fn ca_dir_path() -> PathBuf {
        dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(CA_DIR)
    }

    /// Expected on-disk certificate path without triggering generation.
    pub fn default_cert_path() -> PathBuf {
        Self::ca_dir_path().join(CA_CERT_FILE)
    }

    /// Expected on-disk private-key path without triggering generation.
    pub fn default_key_path() -> PathBuf {
        Self::ca_dir_path().join(CA_KEY_FILE)
    }

    pub fn load_or_create(algorithm: CaAlgorithm) -> Result<Self, anyhow::Error> {
        let ca_dir = Self::ca_dir_path();
        fs::create_dir_all(&ca_dir)?;

        // Serialise first-use generation: the status command and the proxy
        // start can race on a fresh machine and otherwise write two different
        // CAs into the same final paths.
        let _init_lock = CaInitLock::acquire(&ca_dir)?;

        let cert_path = ca_dir.join(CA_CERT_FILE);
        let key_path = ca_dir.join(CA_KEY_FILE);

        match (cert_path.exists(), key_path.exists()) {
            (true, true) => {
                info!("Loading existing Root CA from {:?}", ca_dir);
                let cert_pem = fs::read_to_string(&cert_path)?;
                let key_pem = fs::read_to_string(&key_path)?;
                let algo = Self::read_algorithm(&ca_dir).unwrap_or(algorithm);
                Ok(Self {
                    cert_pem,
                    key_pem,
                    algorithm: algo,
                    ca_dir,
                })
            }
            (cert_exists, key_exists) => {
                // A half-written pair (crash, manual deletion) must not silently
                // overwrite the surviving file: back it up first, since its
                // trust settings may still linger in the keychain.
                if cert_exists || key_exists {
                    Self::quarantine_partial_files(&ca_dir, &cert_path, &key_path)?;
                }
                info!("Generating new Root CA ({:?}) in {:?}", algorithm, ca_dir);
                let ca = Self::generate(algorithm, &ca_dir, &cert_path, &key_path)?;
                Ok(ca)
            }
        }
    }

    /// Move any surviving files of a partial cert/key pair aside with a
    /// `.partial-<unix-ts>` suffix so generation starts from a clean slate
    /// without destroying evidence (or the matching keychain trust record).
    fn quarantine_partial_files(
        ca_dir: &Path,
        cert_path: &Path,
        key_path: &Path,
    ) -> Result<(), anyhow::Error> {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        for path in [cert_path, key_path] {
            if path.exists() {
                let backup = path.with_file_name(format!(
                    "{}.partial-{stamp}",
                    path.file_name()
                        .and_then(|name| name.to_str())
                        .unwrap_or("ca-file"),
                ));
                fs::rename(path, &backup)?;
                warn!(
                    "Found partial CA state; moved surviving file {:?} aside to {:?}",
                    path, backup
                );
            }
        }
        let algo_path = ca_dir.join(CA_ALGO_FILE);
        if algo_path.exists() {
            let _ = fs::remove_file(algo_path);
        }
        Ok(())
    }

    fn generate(
        algorithm: CaAlgorithm,
        ca_dir: &Path,
        cert_path: &Path,
        key_path: &Path,
    ) -> Result<Self, anyhow::Error> {
        let mut params = CertificateParams::default();

        let mut dn = DistinguishedName::new();
        dn.push(DnType::CommonName, "Qianlier Proxy Root CA");
        dn.push(DnType::OrganizationName, "Qianlier");
        dn.push(DnType::OrganizationalUnitName, "Qianlier HTTPS Proxy");
        params.distinguished_name = dn;

        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.key_usages = vec![
            KeyUsagePurpose::KeyCertSign,
            KeyUsagePurpose::CrlSign,
            KeyUsagePurpose::DigitalSignature,
        ];

        params.not_before = time::OffsetDateTime::now_utc();
        params.not_after = params.not_before + time::Duration::days(3650);

        let key_pair = match algorithm {
            CaAlgorithm::Rsa2048 => {
                KeyPair::generate_rsa_for(&rcgen::PKCS_RSA_SHA256, rcgen::RsaKeySize::_2048)?
            }
            CaAlgorithm::EcdsaP256 => KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256)?,
        };

        let cert = params.self_signed(&key_pair)?;

        let cert_pem = cert.pem();
        let key_pem = key_pair.serialize_pem();

        // Write via sibling temp files + rename so a crash can never leave a
        // half-written pair, and the key is born with 0600 instead of being
        // chmod-ed after a world-readable window.
        write_file_atomic(cert_path, cert_pem.as_bytes())?;
        write_secret_file_atomic(key_path, key_pem.as_bytes())?;
        write_file_atomic(&ca_dir.join(CA_ALGO_FILE), algorithm.as_str().as_bytes())?;

        info!("Root CA generated successfully");

        Ok(Self {
            cert_pem,
            key_pem,
            algorithm,
            ca_dir: ca_dir.to_path_buf(),
        })
    }

    fn read_algorithm(ca_dir: &Path) -> Option<CaAlgorithm> {
        let path = ca_dir.join(CA_ALGO_FILE);
        fs::read_to_string(&path)
            .ok()
            .and_then(|s| CaAlgorithm::from_str(&s))
    }

    pub fn ca_dir(&self) -> &Path {
        &self.ca_dir
    }

    pub fn cert_path(&self) -> PathBuf {
        self.ca_dir.join(CA_CERT_FILE)
    }

    pub fn key_path(&self) -> PathBuf {
        self.ca_dir.join(CA_KEY_FILE)
    }

    pub fn export_pem(&self) -> Vec<u8> {
        self.cert_pem.as_bytes().to_vec()
    }

    pub fn sign_host_cert(&self, hostname: &str) -> Result<GeneratedCert, anyhow::Error> {
        let root_key = rcgen::KeyPair::from_pem(&self.key_pem)
            .map_err(|e| anyhow::anyhow!("Failed to parse CA key: {}", e))?;

        let root_cert_params = rcgen::CertificateParams::from_ca_cert_pem(&self.cert_pem)
            .map_err(|e| anyhow::anyhow!("Failed to parse CA cert: {}", e))?
            .self_signed(&root_key)
            .map_err(|e| anyhow::anyhow!("Failed to load CA cert: {}", e))?;

        let mut params = rcgen::CertificateParams::new(vec![hostname.to_string()])
            .map_err(|e| anyhow::anyhow!("Failed to create cert params: {}", e))?;

        let mut dn = DistinguishedName::new();
        dn.push(DnType::CommonName, hostname);
        params.distinguished_name = dn;

        params.not_before = time::OffsetDateTime::now_utc() - time::Duration::days(1);
        params.not_after = params.not_before + time::Duration::days(365);

        let leaf_key = KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256)?;
        let leaf_cert = params
            .signed_by(&leaf_key, &root_cert_params, &root_key)
            .map_err(|e| anyhow::anyhow!("Failed to sign host cert: {}", e))?;

        let cert_pem = leaf_cert.pem();
        let key_pem = leaf_key.serialize_pem();

        Ok(GeneratedCert {
            cert_pem,
            key_pem,
            hostname: hostname.to_string(),
        })
    }
}

#[derive(Debug)]
pub struct CertCache {
    ca: RootCa,
    cache: Mutex<lru::LruCache<String, GeneratedCert>>,
}

impl CertCache {
    pub fn new(ca: RootCa, capacity: usize) -> Self {
        Self {
            ca,
            cache: Mutex::new(lru::LruCache::new(
                std::num::NonZeroUsize::new(capacity.max(1)).unwrap(),
            )),
        }
    }

    pub fn get_or_sign(&self, hostname: &str) -> Result<GeneratedCert, anyhow::Error> {
        {
            let mut cache = self
                .cache
                .lock()
                .map_err(|e| anyhow::anyhow!("Cert cache lock poisoned: {}", e))?;
            if let Some(cert) = cache.get(hostname) {
                return Ok(cert.clone());
            }
        }

        let cert = self.ca.sign_host_cert(hostname)?;

        {
            let mut cache = self
                .cache
                .lock()
                .map_err(|e| anyhow::anyhow!("Cert cache lock poisoned: {}", e))?;
            cache.put(hostname.to_string(), cert.clone());
        }

        Ok(cert)
    }

    pub fn ca(&self) -> &RootCa {
        &self.ca
    }
}

#[derive(Debug, Clone)]
pub struct GeneratedCert {
    pub cert_pem: String,
    pub key_pem: String,
    pub hostname: String,
}

/// Advisory cross-process lock held while the CA pair is generated. The flock
/// is released when the underlying file descriptor closes on drop.
struct CaInitLock {
    #[cfg(unix)]
    file: fs::File,
}

impl CaInitLock {
    #[cfg(unix)]
    fn acquire(ca_dir: &Path) -> io::Result<Self> {
        use std::os::unix::fs::OpenOptionsExt;
        use std::os::unix::io::AsRawFd;

        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(ca_dir.join(CA_INIT_LOCK_FILE))?;
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { file })
    }

    #[cfg(not(unix))]
    fn acquire(_ca_dir: &Path) -> io::Result<Self> {
        Ok(Self {})
    }
}

#[cfg(unix)]
impl Drop for CaInitLock {
    fn drop(&mut self) {
        use std::os::unix::io::AsRawFd;
        // Closing the fd also unlocks, but release explicitly so the semantics
        // don't rely on drop order.
        let _ = unsafe { libc::flock(self.file.as_raw_fd(), libc::LOCK_UN) };
    }
}

/// Write `contents` to a sibling temp file, then atomically rename it into
/// place, so readers never observe a partially written file.
fn write_file_atomic(path: &Path, contents: &[u8]) -> io::Result<()> {
    write_temp_and_rename(path, contents, false)
}

/// Same as [`write_file_atomic`], but the temp file is created with 0600
/// permissions so a private key is never briefly world-readable.
fn write_secret_file_atomic(path: &Path, contents: &[u8]) -> io::Result<()> {
    write_temp_and_rename(path, contents, true)
}

fn write_temp_and_rename(path: &Path, contents: &[u8], secret: bool) -> io::Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let temp_path = parent.join(format!(
        ".{}.tmp-{}-{}",
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("ca-file"),
        std::process::id(),
        nanos
    ));

    let result = {
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(if secret { 0o600 } else { 0o644 })
                .open(&temp_path)
        }
        #[cfg(not(unix))]
        {
            let _ = secret;
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp_path)
        }
    };
    let file = result?;
    let outcome: io::Result<()> = (|| {
        use std::io::Write;
        let mut writer = io::BufWriter::new(file);
        writer.write_all(contents)?;
        writer.flush()?;
        #[cfg(unix)]
        {
            use std::os::unix::io::AsRawFd;
            // Durability of the temp body before the rename points at it.
            let _ = unsafe { libc::fsync(writer.get_ref().as_raw_fd()) };
        }
        Ok(())
    })();
    if let Err(error) = outcome {
        let _ = fs::remove_file(&temp_path);
        return Err(error);
    }
    fs::rename(&temp_path, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn generate_ca_in_temp(algo: CaAlgorithm) -> (RootCa, TempDir) {
        let ca_dir = TempDir::new().unwrap();
        let cert_path = ca_dir.path().join(CA_CERT_FILE);
        let key_path = ca_dir.path().join(CA_KEY_FILE);
        let ca = RootCa::generate(algo, ca_dir.path(), &cert_path, &key_path).unwrap();
        (ca, ca_dir)
    }

    #[test]
    fn test_generate_rsa2048_ca() {
        let (ca, _dir) = generate_ca_in_temp(CaAlgorithm::Rsa2048);
        assert!(!ca.cert_pem.is_empty());
        assert!(!ca.key_pem.is_empty());
        assert!(ca.cert_pem.contains("BEGIN CERTIFICATE"));
        assert!(ca.key_pem.contains("BEGIN PRIVATE KEY"));
        assert_eq!(ca.algorithm, CaAlgorithm::Rsa2048);
    }

    #[test]
    fn test_generate_ecdsa_p256_ca() {
        let (ca, _dir) = generate_ca_in_temp(CaAlgorithm::EcdsaP256);
        assert!(!ca.cert_pem.is_empty());
        assert!(!ca.key_pem.is_empty());
        assert_eq!(ca.algorithm, CaAlgorithm::EcdsaP256);
    }

    #[test]
    fn test_sign_host_cert() {
        let (ca, _dir) = generate_ca_in_temp(CaAlgorithm::EcdsaP256);
        let cert = ca.sign_host_cert("example.com").unwrap();
        assert!(cert.cert_pem.contains("BEGIN CERTIFICATE"));
        assert!(cert.key_pem.contains("BEGIN PRIVATE KEY"));
        assert_eq!(cert.hostname, "example.com");
    }

    #[test]
    fn test_cert_cache() {
        let (ca, _dir) = generate_ca_in_temp(CaAlgorithm::EcdsaP256);
        let cache = CertCache::new(ca, 10);
        let c1 = cache.get_or_sign("example.com").unwrap();
        let c2 = cache.get_or_sign("example.com").unwrap();
        assert_eq!(c1.cert_pem, c2.cert_pem);
    }

    #[test]
    fn test_export_pem() {
        let (ca, _dir) = generate_ca_in_temp(CaAlgorithm::EcdsaP256);
        let pem = ca.export_pem();
        assert!(!pem.is_empty());
        assert!(
            std::str::from_utf8(&pem)
                .unwrap()
                .contains("BEGIN CERTIFICATE")
        );
    }

    #[test]
    fn test_ca_algorithm_roundtrip() {
        assert_eq!(
            CaAlgorithm::from_str("rsa2048").unwrap(),
            CaAlgorithm::Rsa2048
        );
        assert_eq!(
            CaAlgorithm::from_str("ecdsa-p256").unwrap(),
            CaAlgorithm::EcdsaP256
        );
        assert_eq!(CaAlgorithm::Rsa2048.as_str(), "rsa2048");
        assert_eq!(CaAlgorithm::from_str("unknown"), None);
    }

    #[cfg(unix)]
    #[test]
    fn generated_private_key_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let (_ca, dir) = generate_ca_in_temp(CaAlgorithm::EcdsaP256);
        let mode = fs::metadata(dir.path().join(CA_KEY_FILE))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "unexpected key mode {mode:o}");
    }

    #[test]
    fn partial_pair_surviving_files_are_quarantined() {
        let dir = TempDir::new().unwrap();
        let cert_path = dir.path().join(CA_CERT_FILE);
        let key_path = dir.path().join(CA_KEY_FILE);
        fs::write(&cert_path, "stale cert").unwrap();

        RootCa::quarantine_partial_files(dir.path(), &cert_path, &key_path).unwrap();

        assert!(!cert_path.exists(), "stale cert must be moved aside");
        let backups: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert!(
            backups
                .iter()
                .any(|name| name.starts_with("root-ca.pem.partial-")),
            "expected a quarantined backup, got {backups:?}"
        );
    }

    #[test]
    fn atomic_write_roundtrips_and_cleans_temp_files() {
        let dir = TempDir::new().unwrap();
        let target = dir.path().join("payload.txt");
        write_file_atomic(&target, b"hello").unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "hello");
        let leftovers: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains(".tmp-"))
            .collect();
        assert!(leftovers.is_empty(), "temp files leaked: {leftovers:?}");
    }
}
