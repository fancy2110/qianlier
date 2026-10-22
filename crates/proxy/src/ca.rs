use rcgen::KeyUsagePurpose;
use rcgen::{BasicConstraints, CertificateParams, DistinguishedName, DnType, IsCa, KeyPair};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tracing::info;

const CA_DIR: &str = ".qianlier/ca";
const CA_CERT_FILE: &str = "root-ca.pem";
const CA_KEY_FILE: &str = "root-ca-key.pem";
const CA_ALGO_FILE: &str = "ca-algorithm.txt";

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
    fn ca_dir_path() -> PathBuf {
        dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(CA_DIR)
    }

    pub fn load_or_create(algorithm: CaAlgorithm) -> Result<Self, anyhow::Error> {
        let ca_dir = Self::ca_dir_path();
        fs::create_dir_all(&ca_dir)?;

        let cert_path = ca_dir.join(CA_CERT_FILE);
        let key_path = ca_dir.join(CA_KEY_FILE);

        if cert_path.exists() && key_path.exists() {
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
        } else {
            info!("Generating new Root CA ({:?}) in {:?}", algorithm, ca_dir);
            let ca = Self::generate(algorithm, &ca_dir, &cert_path, &key_path)?;
            Ok(ca)
        }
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

        fs::write(cert_path, &cert_pem)?;
        fs::write(key_path, &key_pem)?;
        fs::write(ca_dir.join(CA_ALGO_FILE), algorithm.as_str())?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(key_path, fs::Permissions::from_mode(0o600));
        }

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

    /// PEM of an already-generated root CA, without creating one.
    ///
    /// The proxy serves this at `GET /cert` so devices on the same network can
    /// install the CA during manual proxy setup. It deliberately does not
    /// generate key material: the CA only exists once the user enabled HTTPS
    /// inspection or installed it.
    pub fn existing_cert_pem() -> Option<String> {
        let path = Self::ca_dir_path().join(CA_CERT_FILE);
        fs::read_to_string(path)
            .ok()
            .filter(|pem| !pem.trim().is_empty())
    }

    pub fn key_path(&self) -> PathBuf {
        self.ca_dir.join(CA_KEY_FILE)
    }

    pub fn export_pem(&self) -> Vec<u8> {
        self.cert_pem.as_bytes().to_vec()
    }

    pub fn export_der(&self) -> Result<Vec<u8>, anyhow::Error> {
        let lines: Vec<&str> = self.cert_pem.lines().collect();
        let base64_data: String = lines
            .iter()
            .filter(|l| !l.starts_with("-----"))
            .map(|l| *l)
            .collect::<Vec<_>>()
            .join("");
        use base64::Engine;
        base64::engine::general_purpose::STANDARD
            .decode(&base64_data)
            .map_err(|e| anyhow::anyhow!("Failed to decode DER from PEM: {}", e))
    }

    pub fn export_p12(&self, password: &str) -> Result<Vec<u8>, anyhow::Error> {
        let cert_path = self.cert_path();
        let key_path = self.key_path();
        let out_path = self.ca_dir.join("temp.p12");

        let status = std::process::Command::new("openssl")
            .arg("pkcs12")
            .arg("-export")
            .arg("-in")
            .arg(&cert_path)
            .arg("-inkey")
            .arg(&key_path)
            .arg("-out")
            .arg(&out_path)
            .arg("-passout")
            .arg(format!("pass:{}", password))
            .arg("-name")
            .arg("Qianlier Root CA")
            .status();

        match status {
            Ok(s) if s.success() => {
                let data = fs::read(&out_path)?;
                let _ = fs::remove_file(&out_path);
                Ok(data)
            }
            _ => {
                anyhow::bail!("openssl command failed. Is openssl installed?");
            }
        }
    }

    pub fn install_to_system_trust_store(&self) -> Result<(), anyhow::Error> {
        let cert_path = self.cert_path();

        #[cfg(target_os = "macos")]
        {
            let status = std::process::Command::new("security")
                .arg("add-trusted-cert")
                .arg("-d")
                .arg("-r")
                .arg("trustRoot")
                .arg("-k")
                .arg("/Library/Keychains/System.keychain")
                .arg(&cert_path)
                .status();

            match status {
                Ok(s) if s.success() => {
                    info!("Root CA installed to macOS System Keychain");
                    Ok(())
                }
                Ok(s) => {
                    anyhow::bail!("security command exited with status: {}", s);
                }
                Err(e) => {
                    anyhow::bail!("Failed to run security command: {}", e);
                }
            }
        }

        #[cfg(not(target_os = "macos"))]
        {
            anyhow::bail!("System trust store installation is only supported on macOS");
        }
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
    fn test_export_der() {
        let (ca, _dir) = generate_ca_in_temp(CaAlgorithm::Rsa2048);
        let der = ca.export_der().unwrap();
        assert!(!der.is_empty());
        assert!(der.len() > 100);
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
}
