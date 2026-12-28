mod public_cert;
pub use public_cert::read_public_cert;

use rcgen::KeyUsagePurpose;
use rcgen::{
    BasicConstraints, CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, IsCa,
    KeyPair,
};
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

/// Leaf certificates are backdated one day for modest clock skew and live for
/// 365 days, staying inside the 398-day platform limit for publicly trusted
/// certificates (user-installed roots are exempt, but strict clients apply the
/// same ceiling).
const LEAF_BACKDATE_DAYS: i64 = 1;
const LEAF_VALIDITY_DAYS: i64 = 365;
/// Re-sign a cached leaf once it is within one day of expiry so a long-running
/// proxy never serves an expired certificate.
const LEAF_RENEWAL_MARGIN_SECS: i64 = 86_400;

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
        Self::load_or_create_in(Self::ca_dir_path(), algorithm)
    }

    fn load_or_create_in(ca_dir: PathBuf, algorithm: CaAlgorithm) -> Result<Self, anyhow::Error> {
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
        self.sign_host_cert_at(hostname, time::OffsetDateTime::now_utc())
    }

    fn sign_host_cert_at(
        &self,
        hostname: &str,
        now: time::OffsetDateTime,
    ) -> Result<GeneratedCert, anyhow::Error> {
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

        // TLS server leaf profile expected by Apple platforms and strict
        // clients: serverAuth EKU plus digitalSignature for handshake signing.
        // rcgen defaults both extensions to empty, which Safari/Chrome reject.
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];

        params.not_before = now - time::Duration::days(LEAF_BACKDATE_DAYS);
        params.not_after = params.not_before + time::Duration::days(LEAF_VALIDITY_DAYS);
        let not_after_unix = params.not_after.unix_timestamp();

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
            not_after_unix,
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
        self.get_or_sign_at(hostname, time::OffsetDateTime::now_utc())
    }

    fn get_or_sign_at(
        &self,
        hostname: &str,
        now: time::OffsetDateTime,
    ) -> Result<GeneratedCert, anyhow::Error> {
        let now_unix = now.unix_timestamp();
        {
            let mut cache = self
                .cache
                .lock()
                .map_err(|e| anyhow::anyhow!("Cert cache lock poisoned: {}", e))?;
            let stale = match cache.get(hostname) {
                Some(cert)
                    if now_unix.saturating_add(LEAF_RENEWAL_MARGIN_SECS) < cert.not_after_unix =>
                {
                    return Ok(cert.clone());
                }
                Some(_) => true,
                None => false,
            };
            if stale {
                cache.pop(hostname);
            }
        }

        let cert = self.ca.sign_host_cert_at(hostname, now)?;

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
    /// Unix timestamp when the leaf expires; drives cache renewal.
    not_after_unix: i64,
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

    fn cert_der(pem: &str) -> Vec<u8> {
        let (_, parsed) = x509_parser::pem::parse_x509_pem(pem.as_bytes()).unwrap();
        parsed.contents
    }

    fn parse_x509(der: &[u8]) -> x509_parser::certificate::X509Certificate<'_> {
        let (_, cert) = x509_parser::parse_x509_certificate(der).unwrap();
        cert
    }

    #[test]
    fn host_cert_has_server_auth_eku_and_expected_profile() {
        use x509_parser::extensions::GeneralName;

        let (ca, _dir) = generate_ca_in_temp(CaAlgorithm::EcdsaP256);
        let leaf_pem = ca.sign_host_cert("example.com").unwrap().cert_pem;
        let root_der = cert_der(&ca.cert_pem);
        let leaf_der = cert_der(&leaf_pem);
        let root = parse_x509(&root_der);
        let leaf = parse_x509(&leaf_der);

        // Server auth EKU is required by Apple platform TLS policy and other
        // strict clients; rcgen leaves EKU empty unless explicitly requested.
        let eku = leaf
            .extended_key_usage()
            .unwrap()
            .expect("leaf certificate must carry an ExtendedKeyUsage extension");
        assert!(eku.value.server_auth, "leaf must assert id-kp-serverAuth");
        assert!(!eku.value.client_auth, "leaf must not assert clientAuth");
        assert!(!eku.value.any, "leaf must not use anyExtendedKeyUsage");

        let key_usage = leaf
            .key_usage()
            .unwrap()
            .expect("leaf certificate must carry a KeyUsage extension");
        assert!(
            key_usage.value.digital_signature(),
            "leaf must allow digitalSignature for TLS handshake signing"
        );
        assert!(!key_usage.value.key_cert_sign(), "leaf must not be a CA");

        let san = leaf
            .subject_alternative_name()
            .unwrap()
            .expect("leaf must carry SAN");
        assert!(
            san.value
                .general_names
                .iter()
                .any(|name| matches!(name, GeneralName::DNSName(dns) if *dns == "example.com")),
            "SAN must contain the requested host, got {:?}",
            san.value.general_names
        );

        // Single leaf issued directly by the configured root; clients already
        // hold the self-signed root as the trust anchor.
        assert_eq!(
            leaf.issuer().to_string(),
            root.subject().to_string(),
            "leaf issuer must be the Qianlier root"
        );
        leaf.verify_signature(Some(root.public_key()))
            .expect("leaf must verify against the configured root key");

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        let not_before = leaf.validity().not_before.timestamp();
        let not_after = leaf.validity().not_after.timestamp();
        assert!(
            not_before <= now && not_before >= now - 2 * 86_400,
            "not_before {not_before} must start near now ({now})"
        );
        assert_eq!(
            not_after - not_before,
            365 * 86_400,
            "leaf lifetime must stay within the 398-day platform limit"
        );
        assert!(
            not_after > now + 300 * 86_400,
            "leaf must remain valid for the expected window"
        );

        // P-256 ECDSA leaf with SHA-256 signature.
        assert_eq!(
            leaf.public_key().algorithm.algorithm.to_id_string(),
            "1.2.840.10045.2.1",
            "leaf key must be EC"
        );
        assert_eq!(
            leaf.public_key()
                .algorithm
                .parameters
                .as_ref()
                .map(|p| p.as_oid().unwrap().to_id_string()),
            Some("1.2.840.10045.3.1.7".to_string()),
            "leaf key curve must be P-256"
        );
        assert_eq!(
            leaf.signature_algorithm.algorithm.to_id_string(),
            "1.2.840.10045.4.3.2",
            "leaf signature must be ecdsa-with-SHA256"
        );

        // IP literals go into the IP SAN form rather than a DNS name.
        let ip_leaf_pem = ca.sign_host_cert("127.0.0.1").unwrap().cert_pem;
        let ip_leaf_der = cert_der(&ip_leaf_pem);
        let ip_leaf = parse_x509(&ip_leaf_der);
        let ip_san = ip_leaf.subject_alternative_name().unwrap().unwrap();
        assert!(
            ip_san.value.general_names.iter().any(
                |name| matches!(name, GeneralName::IPAddress(bytes) if *bytes == [127, 0, 0, 1])
            ),
            "IP SAN must carry 127.0.0.1, got {:?}",
            ip_san.value.general_names
        );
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
    fn cert_cache_renews_before_expiry_and_keeps_lru_bound() {
        let (ca, _dir) = generate_ca_in_temp(CaAlgorithm::EcdsaP256);
        let cache = CertCache::new(ca, 2);
        let now = time::OffsetDateTime::now_utc();

        let first = cache.get_or_sign_at("example.com", now).unwrap();
        // Still inside the reuse window well before expiry.
        let reused = cache
            .get_or_sign_at("example.com", now + time::Duration::days(300))
            .unwrap();
        assert_eq!(first.cert_pem, reused.cert_pem);

        // Within one day of expiry the cached leaf is replaced.
        let near_expiry = now + time::Duration::days(364) - time::Duration::hours(12);
        let renewed = cache.get_or_sign_at("example.com", near_expiry).unwrap();
        assert_ne!(first.cert_pem, renewed.cert_pem);
        let renewed_der = cert_der(&renewed.cert_pem);
        let renewed_cert = parse_x509(&renewed_der);
        assert!(
            renewed_cert.validity().not_after.timestamp() > near_expiry.unix_timestamp(),
            "renewed leaf must be valid at the requested time"
        );

        // Capacity 2: signing a third host evicts the least recently used one.
        let a_first = cache.get_or_sign_at("a.test", now).unwrap();
        let b_first = cache.get_or_sign_at("b.test", now).unwrap();
        let _ = cache.get_or_sign_at("a.test", now).unwrap(); // refresh a
        let _ = cache.get_or_sign_at("c.test", now).unwrap(); // evicts b
        let a_again = cache.get_or_sign_at("a.test", now).unwrap();
        assert_eq!(a_first.cert_pem, a_again.cert_pem);
        let b_again = cache.get_or_sign_at("b.test", now).unwrap();
        assert_ne!(
            b_first.cert_pem, b_again.cert_pem,
            "evicted host must be signed afresh"
        );
    }

    #[test]
    fn root_rotation_reuses_existing_ca_and_signs_new_chain() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().to_path_buf();
        let ca_first = RootCa::load_or_create_in(path.clone(), CaAlgorithm::EcdsaP256).unwrap();
        let ca_second = RootCa::load_or_create_in(path.clone(), CaAlgorithm::EcdsaP256).unwrap();
        assert_eq!(
            ca_first.cert_pem, ca_second.cert_pem,
            "existing root CA must be reused, not regenerated"
        );

        let cache_first = CertCache::new(ca_first.clone(), 8);
        let old_leaf = cache_first.get_or_sign("example.com").unwrap();

        // Simulate the existing reset flow: delete the on-disk pair, then load.
        for file in [CA_CERT_FILE, CA_KEY_FILE, CA_ALGO_FILE] {
            let _ = fs::remove_file(path.join(file));
        }
        let ca_rotated = RootCa::load_or_create_in(path, CaAlgorithm::EcdsaP256).unwrap();
        assert_ne!(ca_first.cert_pem, ca_rotated.cert_pem);
        let cache_rotated = CertCache::new(ca_rotated.clone(), 8);
        let new_leaf = cache_rotated.get_or_sign("example.com").unwrap();
        assert_ne!(
            old_leaf.cert_pem, new_leaf.cert_pem,
            "a new root must produce a newly signed leaf"
        );

        let old_root_der = cert_der(&ca_first.cert_pem);
        let new_root_der = cert_der(&ca_rotated.cert_pem);
        let old_leaf_der = cert_der(&old_leaf.cert_pem);
        let new_leaf_der = cert_der(&new_leaf.cert_pem);
        let old_root = parse_x509(&old_root_der);
        let new_root = parse_x509(&new_root_der);
        let old_leaf = parse_x509(&old_leaf_der);
        let new_leaf = parse_x509(&new_leaf_der);
        old_leaf
            .verify_signature(Some(old_root.public_key()))
            .expect("old leaf must chain to the old root");
        new_leaf
            .verify_signature(Some(new_root.public_key()))
            .expect("new leaf must chain to the rotated root");
        assert!(
            old_leaf
                .verify_signature(Some(new_root.public_key()))
                .is_err()
        );
        assert!(
            new_leaf
                .verify_signature(Some(old_root.public_key()))
                .is_err()
        );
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
