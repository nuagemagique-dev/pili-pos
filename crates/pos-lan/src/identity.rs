//! The till's certificate: made once, kept in `<data_dir>/handheld/`. The
//! handhelds pin its fingerprint, so losing the file unpairs them all.

use std::fs::{self, DirBuilder, File, OpenOptions, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;

use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use sha2::{Digest, Sha256};

/// The private key and the certificate, in one file: never one without the
/// other.
const FILE: &str = "identity.pem";

#[derive(Debug, thiserror::Error)]
pub(crate) enum IdentityError {
    #[error("certificate file: {0}")]
    Io(#[from] io::Error),
    #[error("certificate not made: {0}")]
    Make(#[from] rcgen::Error),
    #[error("certificate file not readable: {0}")]
    Pem(#[from] rustls::pki_types::pem::Error),
}

pub(crate) struct Identity {
    pub(crate) certificate: CertificateDer<'static>,
    pub(crate) key: PrivateKeyDer<'static>,
}

impl Identity {
    /// Lowercase hex SHA-256 of the certificate DER.
    pub(crate) fn fingerprint(&self) -> String {
        hex::encode(Sha256::digest(&self.certificate))
    }

    fn from_pem(pem: &[u8]) -> Result<Self, IdentityError> {
        Ok(Self {
            certificate: CertificateDer::from_pem_slice(pem)?,
            key: PrivateKeyDer::from_pem_slice(pem)?,
        })
    }
}

/// The identity under `data_dir`, made when there is none. A damaged file is
/// replaced: nothing can use it any more, and the handhelds pair again.
pub(crate) fn load_or_make(data_dir: &Path) -> Result<Identity, IdentityError> {
    let dir = data_dir.join("handheld");
    let path = dir.join(FILE);
    match fs::read(&path) {
        Ok(pem) => match Identity::from_pem(&pem) {
            Ok(identity) => {
                fs::set_permissions(&path, Permissions::from_mode(0o600))?;
                return Ok(identity);
            }
            Err(error) => {
                tracing::error!(%error, "handheld certificate damaged: a new one, pair the handhelds again");
            }
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let pem = make()?;
    let identity = Identity::from_pem(pem.as_bytes())?;
    DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
    save(&dir, &path, pem.as_bytes())?;
    tracing::info!(fingerprint = %identity.fingerprint(), "handheld certificate made");
    Ok(identity)
}

fn make() -> Result<String, rcgen::Error> {
    let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256)?;
    let mut params = rcgen::CertificateParams::new(vec!["pili-pos".to_owned()])?;
    // The client checks the fingerprint, not the dates: a till with a wrong
    // clock still works.
    params.not_before = rcgen::date_time_ymd(2020, 1, 1);
    params.not_after = rcgen::date_time_ymd(2120, 1, 1);
    let certificate = params.self_signed(&key)?;
    Ok(format!("{}{}", key.serialize_pem(), certificate.pem()))
}

/// Whole or not at all, and never readable by others.
fn save(dir: &Path, path: &Path, pem: &[u8]) -> io::Result<()> {
    let part = dir.join(format!("{FILE}.part"));
    match fs::remove_file(&part) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&part)?;
    file.write_all(pem)?;
    file.sync_all()?;
    fs::rename(&part, path)?;
    File::open(dir)?.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn the_same_certificate_each_time_and_only_for_the_owner() {
        let dir = tempfile::tempdir().unwrap();
        let first = load_or_make(dir.path()).unwrap();
        let path = dir.path().join("handheld").join(FILE);
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(path.parent().unwrap()), 0o700);
        assert_eq!(first.fingerprint().len(), 64);

        fs::set_permissions(&path, Permissions::from_mode(0o644)).unwrap();
        let again = load_or_make(dir.path()).unwrap();
        assert_eq!(again.fingerprint(), first.fingerprint());
        assert_eq!(mode(&path), 0o600);
    }

    #[test]
    fn a_damaged_file_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let first = load_or_make(dir.path()).unwrap();
        let path = dir.path().join("handheld").join(FILE);
        fs::write(&path, "-----BEGIN").unwrap();
        // Left by a till that stopped while it wrote.
        fs::write(path.with_extension("pem.part"), "x").unwrap();
        let next = load_or_make(dir.path()).unwrap();
        assert_ne!(next.fingerprint(), first.fingerprint());
        assert_eq!(
            load_or_make(dir.path()).unwrap().fingerprint(),
            next.fingerprint()
        );
        assert_eq!(mode(&path), 0o600);
    }
}
