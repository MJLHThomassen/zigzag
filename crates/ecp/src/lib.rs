//! The app's side of the Embroidery Connection Protocol (ECP): how ZigZag
//! pairs with a Wi-Fi USB stick, talks to it in sealed sessions, and
//! leaves a sealed design for one that's off. The protocol is the open one
//! in zigzag-connect › docs/embroidery-connection-protocol.md.
//!
//! Nothing here knows how bytes travel. A [`Carrier`] takes a request to
//! the stick, over the local network or through a relay, and the same
//! sealed bytes go either way: whoever carries them can't read a design,
//! a file name or a pairing code.

//!
//! Everything that seals is behind the `sealed` feature. Without it this
//! only finds the sticks on a network, and has no encryption in it: that's
//! what the builds for the app stores get.

pub mod net;
#[cfg(feature = "sealed")]
mod noise;
#[cfg(feature = "sealed")]
mod sealed;
#[cfg(feature = "sealed")]
mod spake2;
#[cfg(feature = "sealed")]
pub mod store;
#[cfg(feature = "sealed")]
pub use sealed::*;

/// A stick, a relay or this code said no. `code` is the protocol's word
/// for why (`bad_code`, `busy`, `exists`, `offline`…).
#[derive(Debug, Clone, PartialEq)]
pub struct Refused {
    pub code: String,
    pub message: String,
    /// The relay's own answer, not the stick's.
    pub relay: bool,
}

impl Refused {
    pub fn new(code: &str) -> Refused {
        Refused { code: code.into(), message: String::new(), relay: false }
    }
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.message.is_empty() { write!(f, "{}", self.code) } else { write!(f, "{}: {}", self.code, self.message) }
    }
}

/// A stick's answer to one request.
pub struct Reply {
    pub status: u16,
    pub body: Vec<u8>,
}

/// What carries requests to one stick. `path` is the protocol's own
/// (`/v1/pair`, `/v1/session`, `/v1/session/<id>`); a carrier that goes
/// through a relay puts the stick's ID in front. An answer that isn't the
/// stick's (the relay's `offline`, no connection at all) is an `Err`.
pub trait Carrier {
    fn post(&self, path: &str, body: &[u8]) -> Result<Reply, Refused>;
    /// The longest body it takes, if there's a limit (128 KiB through a relay).
    fn limit(&self) -> Option<usize> {
        None
    }
}

/// The code as the stick compares it: its eight digits, however it was typed.
pub fn pairing_code(typed: &str) -> Option<String> {
    let digits: String = typed.chars().filter(|c| !c.is_whitespace() && *c != '-').collect();
    (digits.len() == 8 && digits.bytes().all(|b| b.is_ascii_digit())).then_some(digits)
}
