use base64::{Engine, engine::general_purpose::STANDARD};
use std::{
    fs::OpenOptions,
    io::{self, Read},
    path::Path,
};

const LIMIT: u64 = 64 * 1024;

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid public certificate")
}

/// Read a single public X.509 PEM without invoking CA initialization.
/// Validate the same bounded bytes returned to the caller. This checks file
/// format only. It does not establish trust, validity dates or key ownership.
pub fn read_public_cert(path: &Path) -> io::Result<Vec<u8>> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // Reject leaf symlinks atomically and never block opening a FIFO.
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_NOCTTY);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x0020_0000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    read_opened(options.open(path)?)
}

fn read_opened(file: std::fs::File) -> io::Result<Vec<u8>> {
    let metadata = file.metadata()?;
    if !metadata.is_file() || !(1..=LIMIT).contains(&metadata.len()) {
        return Err(invalid());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.nlink() != 1 {
            return Err(invalid());
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            // FILE_ATTRIBUTE_REPARSE_POINT
            return Err(invalid());
        }
    }
    let mut pem = Vec::with_capacity(metadata.len() as usize);
    file.take(LIMIT + 1).read_to_end(&mut pem)?;
    if pem.len() as u64 != metadata.len() {
        return Err(invalid());
    }
    // A permissive PEM iterator can skip arbitrary text, including private
    // keys. Account for every input byte before allowing a download.
    let mut lines = std::str::from_utf8(&pem).map_err(|_| invalid())?.lines();
    if lines.next() != Some("-----BEGIN CERTIFICATE-----")
        || lines.next_back() != Some("-----END CERTIFICATE-----")
    {
        return Err(invalid());
    }
    let mut encoded = String::new();
    for line in lines {
        if line.is_empty() {
            return Err(invalid());
        }
        encoded.push_str(line);
    }
    let der = STANDARD.decode(encoded).map_err(|_| invalid())?;
    let (rest, cert) = x509_parser::parse_x509_certificate(&der).map_err(|_| invalid())?;
    if !rest.is_empty()
        || cert.signature_value.data.is_empty()
        || cert.public_key().parsed().is_err()
    {
        return Err(invalid());
    }
    Ok(pem)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn single_public_pem_only_and_no_creation_or_reuse() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("public.pem");
        assert_eq!(
            read_public_cert(&path).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        assert!(!path.exists());
        assert!(read_public_cert(dir.path()).is_err());
        let key = rcgen::KeyPair::generate().unwrap();
        let cert = rcgen::CertificateParams::default()
            .self_signed(&key)
            .unwrap();
        let pem = cert.pem();
        fs::write(&path, &pem).unwrap();
        let snapshot = read_public_cert(&path).unwrap();
        assert_eq!(snapshot, pem.as_bytes());
        let private = key.serialize_pem();
        let mut extra = cert.der().to_vec();
        extra.extend_from_slice(b"unrelated");
        for input in [
            String::new(),
            private.clone(),
            format!("{private}{pem}"),
            format!("{pem}{private}"),
            format!("{pem}{pem}"),
            format!("{pem}unrelated"),
            format!("unrelated{pem}"),
            "x".repeat(LIMIT as usize + 1),
            "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n".into(),
            format!(
                "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n",
                STANDARD.encode(extra)
            ),
        ] {
            fs::write(&path, &input).unwrap();
            let error = read_public_cert(&path).err().unwrap();
            assert_eq!(error.to_string(), "Invalid public certificate");
            assert!(fs::read(&path).unwrap() == input.as_bytes());
        }
        assert_eq!(snapshot, pem.as_bytes());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn opened_certificate_cannot_be_redirected_by_a_path_replacement() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("certificate");
        let key = rcgen::KeyPair::generate().unwrap();
        let pem = rcgen::CertificateParams::default()
            .self_signed(&key)
            .unwrap()
            .pem();
        fs::write(&path, &pem).unwrap();
        let opened = fs::File::open(&path).unwrap();
        fs::rename(&path, dir.path().join("original")).unwrap();
        fs::write(&path, key.serialize_pem()).unwrap();
        assert!(read_opened(opened).unwrap() == pem.as_bytes());
        assert!(read_public_cert(&path).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn refuses_links_even_with_valid_public_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file");
        let link = dir.path().join("link");
        let key = rcgen::KeyPair::generate().unwrap();
        let pem = rcgen::CertificateParams::default()
            .self_signed(&key)
            .unwrap()
            .pem();
        fs::write(&path, pem).unwrap();
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert!(read_public_cert(&link).is_err());
        fs::remove_file(&link).unwrap();
        fs::hard_link(&path, &link).unwrap();
        assert!(read_public_cert(&link).is_err());
    }
}
