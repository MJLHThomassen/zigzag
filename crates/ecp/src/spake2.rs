//! SPAKE2 (RFC 9382) on P-256, the app's side ("A"): both ends prove they
//! know the code on the stick's screen without sending it, and anyone
//! between them gets one guess per try.

use p256::elliptic_curve::Field;
use p256::elliptic_curve::PrimeField;
use p256::elliptic_curve::sec1::{FromSec1Point, ToSec1Point};
use p256::{AffinePoint, ProjectivePoint, Scalar};

use crate::{Refused, hkdf, hmac, random, sha256};

/// RFC 9382's M and N for P-256, compressed.
const M: [u8; 33] = [
    0x02, 0x88, 0x6e, 0x2f, 0x97, 0xac, 0xe4, 0x6e, 0x55, 0xba, 0x9d, 0xd7, 0x24, 0x25, 0x79, 0xf2, 0x99, 0x3b, 0x64, 0xe1, 0x6e, 0xf3, 0xdc, 0xab, 0x95,
    0xaf, 0xd4, 0x97, 0x33, 0x3d, 0x8f, 0xa1, 0x2f,
];
const N: [u8; 33] = [
    0x03, 0xd8, 0xbb, 0xd6, 0xc6, 0x39, 0xc6, 0x29, 0x37, 0xb0, 0x4d, 0x99, 0x7f, 0x38, 0xc3, 0x77, 0x07, 0x19, 0xc6, 0x29, 0xd7, 0x01, 0x4d, 0x49, 0xa2,
    0x4b, 0x4f, 0x98, 0xba, 0xa1, 0x29, 0x2b, 0x49,
];

fn point(bytes: &[u8]) -> Result<ProjectivePoint, Refused> {
    AffinePoint::from_sec1_bytes(bytes).map(ProjectivePoint::from).map_err(|_| Refused::new("bad_point"))
}

fn encode(p: &ProjectivePoint) -> Vec<u8> {
    p.to_affine().to_sec1_point(false).as_bytes().to_vec()
}

/// A big-endian number of any length, modulo the curve's order.
fn scalar(bytes: &[u8]) -> Scalar {
    let base = Scalar::from(256u64);
    bytes.iter().fold(Scalar::ZERO, |s, b| s * base + Scalar::from(*b as u64))
}

pub struct Start {
    w: Scalar,
    x: Scalar,
    share: Vec<u8>,
}

impl Start {
    pub fn new(code: &str) -> Result<Start, Refused> {
        let mut wide = [0u8; 48];
        hkdf(&[], code.as_bytes(), b"ECP v1 pairing code", &mut wide);
        let w = scalar(&wide);
        let x = scalar(&random::<48>()?);
        if bool::from(x.is_zero()) {
            return Err(Refused::new("no_random"));
        }
        let share = encode(&(point(&M)? * w + ProjectivePoint::GENERATOR * x));
        Ok(Start { w, x, share })
    }

    /// pA: what the app sends first.
    pub fn share(&self) -> &[u8] {
        &self.share
    }

    /// What we send to confirm, and what the stick must answer with.
    pub fn confirmations(&self, stick: &str, share_b: &[u8], app_key: &[u8; 32], stick_key: &[u8; 32]) -> Result<([u8; 32], [u8; 32]), Refused> {
        if share_b.len() != 65 || share_b[0] != 4 {
            return Err(Refused::new("bad_point"));
        }
        let shared = (point(share_b)? - point(&N)? * self.w) * self.x;
        if shared == ProjectivePoint::IDENTITY {
            return Err(Refused::new("bad_point"));
        }
        let (shared, w) = (encode(&shared), self.w.to_repr());
        let mut transcript = Vec::new();
        for part in [b"ecp-app".as_slice(), stick.as_bytes(), &self.share, share_b, &shared, w.as_slice()] {
            transcript.extend_from_slice(&(part.len() as u64).to_le_bytes());
            transcript.extend_from_slice(part);
        }
        let ka = &sha256(&[&transcript])[16..];
        let mut keys = [0u8; 32];
        hkdf(&[], ka, &[b"ConfirmationKeys".as_slice(), b"ECP v1", app_key, stick_key].concat(), &mut keys);
        Ok((hmac(&keys[..16], &[&transcript]), hmac(&keys[16..], &[&transcript])))
    }
}
