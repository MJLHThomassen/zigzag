//! Noise (noiseprotocol.org, revision 34) with X25519, ChaCha20-Poly1305
//! and SHA-256: the initiator's side of `KK`, which opens a session, and
//! of the one-way `K`, which seals a queued design's header.

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::ChaCha20Poly1305;
use x25519_dalek::{PublicKey, StaticSecret};

use crate::{hkdf, sha256};

pub const KK: &[u8] = b"Noise_KK_25519_ChaChaPoly_SHA256";
pub const K: &[u8] = b"Noise_K_25519_ChaChaPoly_SHA256";

pub fn public(secret: &[u8; 32]) -> [u8; 32] {
    PublicKey::from(&StaticSecret::from(*secret)).to_bytes()
}

fn dh(secret: &[u8; 32], public: &[u8; 32]) -> [u8; 32] {
    StaticSecret::from(*secret).diffie_hellman(&PublicKey::from(*public)).to_bytes()
}

pub fn seal_once(key: &[u8; 32], nonce: &[u8; 12], plain: &[u8], ad: &[u8]) -> Vec<u8> {
    ChaCha20Poly1305::new(key.into()).encrypt(nonce.into(), Payload { msg: plain, aad: ad }).expect("a message this size seals")
}

pub fn open_once(key: &[u8; 32], nonce: &[u8; 12], sealed: &[u8], ad: &[u8]) -> Option<Vec<u8>> {
    ChaCha20Poly1305::new(key.into()).decrypt(nonce.into(), Payload { msg: sealed, aad: ad }).ok()
}

/// One direction's key and its count of messages, which is the nonce.
pub struct Cipher {
    key: [u8; 32],
    n: u64,
}

impl Cipher {
    fn nonce(&mut self) -> [u8; 12] {
        let mut nonce = [0u8; 12];
        nonce[4..].copy_from_slice(&self.n.to_le_bytes());
        self.n += 1;
        nonce
    }

    pub fn seal(&mut self, plain: &[u8], ad: &[u8]) -> Vec<u8> {
        let nonce = self.nonce();
        seal_once(&self.key, &nonce, plain, ad)
    }

    /// `None` for a message that was changed, repeated or out of order.
    /// The count moves on only for one that opens.
    pub fn open(&mut self, sealed: &[u8], ad: &[u8]) -> Option<Vec<u8>> {
        let mut nonce = [0u8; 12];
        nonce[4..].copy_from_slice(&self.n.to_le_bytes());
        let plain = open_once(&self.key, &nonce, sealed, ad)?;
        self.n += 1;
        Some(plain)
    }
}

pub struct Handshake {
    h: [u8; 32],
    ck: [u8; 32],
    cipher: Option<Cipher>,
    s: [u8; 32],
    rs: [u8; 32],
    e: [u8; 32],
}

impl Handshake {
    /// Both patterns start the same: each side already knows the other's key.
    pub fn new(name: &[u8], prologue: &[u8], secret: &[u8; 32], remote: &[u8; 32]) -> Handshake {
        // (A name of 32 bytes or fewer is used as it is, padded with zeros.)
        let mut h = [0u8; 32];
        h[..name.len()].copy_from_slice(name);
        let mut hs = Handshake { h, ck: h, cipher: None, s: *secret, rs: *remote, e: [0; 32] };
        hs.mix_hash(prologue);
        hs.mix_hash(&public(secret));
        hs.mix_hash(remote);
        hs
    }

    fn mix_hash(&mut self, data: &[u8]) {
        self.h = sha256(&[&self.h, data]);
    }

    fn mix_key(&mut self, secret: &[u8; 32], public: &[u8; 32]) {
        let mut out = [0u8; 64];
        hkdf(&self.ck, &dh(secret, public), b"", &mut out);
        self.ck.copy_from_slice(&out[..32]);
        self.cipher = Some(Cipher { key: out[32..].try_into().unwrap(), n: 0 });
    }

    /// The first message, `e, es, ss`, with `payload` sealed in it.
    /// `ephemeral` is 32 fresh random bytes.
    pub fn write(&mut self, ephemeral: &[u8; 32], payload: &[u8]) -> Vec<u8> {
        self.e = *ephemeral;
        let mut message = public(&self.e).to_vec();
        self.mix_hash(&message);
        let (e, s, rs) = (self.e, self.s, self.rs);
        self.mix_key(&e, &rs);
        self.mix_key(&s, &rs);
        let h = self.h;
        let sealed = self.cipher.as_mut().unwrap().seal(payload, &h);
        self.mix_hash(&sealed);
        message.extend_from_slice(&sealed);
        message
    }

    /// KK's answer, `e, ee, se`: the session's two ciphers, ours first.
    /// `None` if it isn't from the stick whose key we hold.
    pub fn read(mut self, message: &[u8]) -> Option<(Cipher, Cipher)> {
        let re: [u8; 32] = message.get(..32)?.try_into().ok()?;
        self.mix_hash(&re);
        let (e, s) = (self.e, self.s);
        self.mix_key(&e, &re);
        self.mix_key(&s, &re);
        let h = self.h;
        self.cipher.as_mut()?.open(&message[32..], &h)?;
        let mut out = [0u8; 64];
        hkdf(&self.ck, b"", b"", &mut out);
        Some((Cipher { key: out[..32].try_into().unwrap(), n: 0 }, Cipher { key: out[32..].try_into().unwrap(), n: 0 }))
    }
}
