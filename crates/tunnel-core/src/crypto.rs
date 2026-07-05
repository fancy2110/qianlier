//! Noise IK handshake + transport encryption.
//!
//! Protocol: `Noise_IK_25519_ChaChaPoly_BLAKE2s`
//!
//! ```text
//!   Initiator (Mobile)                Responder (Desktop)
//!     → e, es, s, ss →
//!                                ← e, ee, se ←
//! ```

use snow::params::NoiseParams;
use snow::{Builder, Keypair as SnowKeypair, TransportState};

pub use snow::Error as CryptoError;

pub const PROTOCOL_NAME: &str = "Noise_IK_25519_ChaChaPoly_BLAKE2s";
pub const PUBLIC_KEY_LEN: usize = 32;
pub const PRIVATE_KEY_LEN: usize = 32;

#[derive(Clone)]
pub struct Keypair {
    public: Vec<u8>,
    private: Vec<u8>,
}

impl Keypair {
    pub fn public(&self) -> &[u8] {
        &self.public
    }
    pub fn private(&self) -> &[u8] {
        &self.private
    }
}

impl std::fmt::Debug for Keypair {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Keypair {{ public: {} }}", hex::encode(&self.public))
    }
}

pub fn generate_keypair() -> Result<Keypair, CryptoError> {
    let params: NoiseParams = PROTOCOL_NAME.parse().unwrap();
    let kp: SnowKeypair = Builder::new(params).generate_keypair()?;
    Ok(Keypair {
        public: kp.public.to_vec(),
        private: kp.private.to_vec(),
    })
}

pub struct NoiseHandshake {
    inner: snow::HandshakeState,
}

impl NoiseHandshake {
    pub fn new_initiator(
        static_keypair: &Keypair,
        remote_static: &[u8],
    ) -> Result<Self, CryptoError> {
        let params: NoiseParams = PROTOCOL_NAME.parse().unwrap();
        let h = Builder::new(params)
            .local_private_key(static_keypair.private())
            .remote_public_key(remote_static)
            .build_initiator()?;
        Ok(Self { inner: h })
    }

    pub fn new_responder(static_keypair: &Keypair) -> Result<Self, CryptoError> {
        let params: NoiseParams = PROTOCOL_NAME.parse().unwrap();
        let h = Builder::new(params)
            .local_private_key(static_keypair.private())
            .build_responder()?;
        Ok(Self { inner: h })
    }

    pub fn write_message(&mut self, payload: &[u8]) -> Result<Vec<u8>, CryptoError> {
        let mut buf = vec![0u8; payload.len() + 256];
        let len = self.inner.write_message(payload, &mut buf)?;
        buf.truncate(len);
        Ok(buf)
    }

    pub fn read_message(&mut self, message: &[u8]) -> Result<Vec<u8>, CryptoError> {
        let mut buf = vec![0u8; message.len() + 256];
        let len = self.inner.read_message(message, &mut buf)?;
        buf.truncate(len);
        Ok(buf)
    }

    pub fn is_handshake_finished(&self) -> bool {
        self.inner.is_handshake_finished()
    }
    pub fn get_remote_static(&self) -> Option<Vec<u8>> {
        self.inner.get_remote_static().map(|s| s.to_vec())
    }

    pub fn into_transport(self) -> Result<NoiseTransport, CryptoError> {
        let ts = self.inner.into_transport_mode()?;
        Ok(NoiseTransport { inner: ts })
    }
}

pub struct NoiseTransport {
    inner: TransportState,
}

impl NoiseTransport {
    pub fn encrypt(&mut self, plaintext: &[u8]) -> Result<Vec<u8>, CryptoError> {
        let mut buf = vec![0u8; plaintext.len() + 16];
        let len = self.inner.write_message(plaintext, &mut buf)?;
        buf.truncate(len);
        Ok(buf)
    }

    pub fn decrypt(&mut self, ciphertext: &[u8]) -> Result<Vec<u8>, CryptoError> {
        let mut buf = vec![0u8; ciphertext.len()];
        let len = self.inner.read_message(ciphertext, &mut buf)?;
        buf.truncate(len);
        Ok(buf)
    }

    pub fn rekey_outgoing(&mut self) {
        self.inner.rekey_outgoing()
    }
    pub fn rekey_incoming(&mut self) {
        self.inner.rekey_incoming()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generate_keypair_works() {
        let kp = generate_keypair().unwrap();
        assert_eq!(kp.public().len(), PUBLIC_KEY_LEN);
        assert_eq!(kp.private().len(), PRIVATE_KEY_LEN);
        assert_ne!(kp.public(), &[0u8; 32]);
    }

    #[test]
    fn noise_ik_full_handshake_roundtrip() {
        let desktop_kp = generate_keypair().unwrap();
        let mobile_kp = generate_keypair().unwrap();

        let mut init = NoiseHandshake::new_initiator(&mobile_kp, desktop_kp.public()).unwrap();
        let msg1 = init.write_message(b"").unwrap();
        assert!(!init.is_handshake_finished());

        let mut resp = NoiseHandshake::new_responder(&desktop_kp).unwrap();
        let resp_payload = resp.read_message(&msg1).unwrap();
        assert_eq!(resp_payload, b"");
        assert!(!resp.is_handshake_finished());
        let msg2 = resp.write_message(b"").unwrap();
        assert!(resp.is_handshake_finished());

        let init_payload = init.read_message(&msg2).unwrap();
        assert!(init.is_handshake_finished());
        assert_eq!(init_payload, b"");

        let mut init_t = init.into_transport().unwrap();
        let mut resp_t = resp.into_transport().unwrap();

        let ct = init_t.encrypt(b"hello from mobile").unwrap();
        assert_eq!(resp_t.decrypt(&ct).unwrap(), b"hello from mobile");

        let ct2 = resp_t.encrypt(b"hello from desktop").unwrap();
        assert_eq!(init_t.decrypt(&ct2).unwrap(), b"hello from desktop");
    }

    #[test]
    fn handshake_fails_with_wrong_public_key() {
        let desktop_kp = generate_keypair().unwrap();
        let wrong_kp = generate_keypair().unwrap();
        let mobile_kp = generate_keypair().unwrap();

        let mut init = NoiseHandshake::new_initiator(&mobile_kp, wrong_kp.public()).unwrap();
        let msg1 = init.write_message(b"").unwrap();

        let mut resp = NoiseHandshake::new_responder(&desktop_kp).unwrap();
        assert!(resp.read_message(&msg1).is_err());
    }

    #[test]
    fn rekey_works() {
        let d = generate_keypair().unwrap();
        let m = generate_keypair().unwrap();

        let mut i = NoiseHandshake::new_initiator(&m, d.public()).unwrap();
        let msg1 = i.write_message(b"").unwrap();
        let mut r = NoiseHandshake::new_responder(&d).unwrap();
        r.read_message(&msg1).unwrap();
        let msg2 = r.write_message(b"").unwrap();
        i.read_message(&msg2).unwrap();

        let mut it = i.into_transport().unwrap();
        let mut rt = r.into_transport().unwrap();

        it.rekey_outgoing();
        it.rekey_incoming();
        rt.rekey_outgoing();
        rt.rekey_incoming();

        assert_eq!(
            rt.decrypt(&it.encrypt(b"after rekey").unwrap()).unwrap(),
            b"after rekey"
        );
    }
}

/// Constant-time byte comparison — mitigates timing side-channels.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut result: u8 = 0;
    for (x, y) in a.iter().zip(b.iter()) {
        result |= x ^ y;
    }
    result == 0
}
