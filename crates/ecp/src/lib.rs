//! The app's side of the Embroidery Connection Protocol (ECP): how ZigZag
//! pairs with a Wi-Fi USB stick, talks to it in sealed sessions, and
//! leaves a sealed design for one that's off. The protocol is the open one
//! in zigzag-connect › docs/embroidery-connection-protocol.md.
//!
//! Nothing here knows how bytes travel. A [`Carrier`] takes a request to
//! the stick, over the local network or through a relay, and the same
//! sealed bytes go either way: whoever carries them can't read a design,
//! a file name or a pairing code.

pub mod net;
mod noise;
mod spake2;
pub mod store;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use noise::{Cipher, Handshake, seal_once};

/// An upload's pieces.
const CHUNK: usize = 32 * 1024;
/// A queued design's pieces.
const JOB_CHUNK: usize = 64 * 1024;
/// A sealed message is at most this long, and a request's header this much of it.
const MAX_SEALED: usize = 65_535;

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

fn sha256(parts: &[&[u8]]) -> [u8; 32] {
    let mut h = Sha256::new();
    for p in parts {
        h.update(p);
    }
    h.finalize().into()
}

fn hmac(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    let mut block = [0u8; 64];
    if key.len() > 64 {
        block[..32].copy_from_slice(&sha256(&[key]));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let inner: Vec<u8> = block.iter().map(|b| b ^ 0x36).collect();
    let outer: Vec<u8> = block.iter().map(|b| b ^ 0x5c).collect();
    let mut h = Sha256::new();
    h.update(&inner);
    for p in parts {
        h.update(p);
    }
    let first: [u8; 32] = h.finalize().into();
    sha256(&[&outer, &first])
}

/// HKDF-SHA256 (RFC 5869). No salt is 32 zero bytes.
fn hkdf(salt: &[u8], ikm: &[u8], info: &[u8], out: &mut [u8]) {
    let prk = hmac(if salt.is_empty() { &[0u8; 32] } else { salt }, &[ikm]);
    let mut block: Vec<u8> = Vec::new();
    for (i, piece) in out.chunks_mut(32).enumerate() {
        block = hmac(&prk, &[&block, info, &[i as u8 + 1]]).to_vec();
        piece.copy_from_slice(&block[..piece.len()]);
    }
}

fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

fn random<const N: usize>() -> Result<[u8; N], Refused> {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).map_err(|_| Refused::new("no_random"))?;
    Ok(b)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// A stick's ID: the first 16 bytes of its key's SHA-256, in lowercase base32.
pub fn device_id(key: &[u8; 32]) -> String {
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz234567";
    let (mut bits, mut have, mut out) = (0u32, 0, String::new());
    for b in &sha256(&[key])[..16] {
        bits = (bits << 8) | *b as u32;
        have += 8;
        while have >= 5 {
            out.push(ALPHABET[((bits >> (have - 5)) & 31) as usize] as char);
            have -= 5;
        }
    }
    if have > 0 {
        out.push(ALPHABET[((bits << (5 - have)) & 31) as usize] as char);
    }
    out
}

/// The code as the stick compares it: its eight digits, however it was typed.
pub fn pairing_code(typed: &str) -> Option<String> {
    let digits: String = typed.chars().filter(|c| !c.is_whitespace() && *c != '-').collect();
    (digits.len() == 8 && digits.bytes().all(|b| b.is_ascii_digit())).then_some(digits)
}

/// This ZigZag's own key: what a stick knows it by once paired. Keep
/// `secret` where only this app can read it.
#[derive(Clone)]
pub struct AppKey {
    secret: [u8; 32],
    pub public: [u8; 32],
}

impl AppKey {
    pub fn new() -> Result<AppKey, Refused> {
        Ok(AppKey::from_secret(random()?))
    }

    pub fn from_secret(secret: [u8; 32]) -> AppKey {
        AppKey { secret, public: noise::public(&secret) }
    }

    pub fn secret(&self) -> &[u8; 32] {
        &self.secret
    }
}

fn field<'a>(v: &'a Value, name: &str) -> Result<&'a str, Refused> {
    v[name].as_str().ok_or_else(|| Refused::new("bad_reply"))
}

fn key_field(v: &Value, name: &str) -> Result<[u8; 32], Refused> {
    B64.decode(field(v, name)?).ok().and_then(|b| b.try_into().ok()).ok_or_else(|| Refused::new("bad_reply"))
}

/// A JSON request outside a session (pairing, and opening one).
fn plain(carrier: &dyn Carrier, path: &str, fields: Value) -> Result<Value, Refused> {
    let r = carrier.post(path, fields.to_string().as_bytes())?;
    let v: Value = serde_json::from_slice(&r.body).unwrap_or(Value::Null);
    if r.status != 200 {
        return Err(Refused {
            code: v["error"].as_str().map(str::to_owned).unwrap_or_else(|| r.status.to_string()),
            message: v["retry_after"].as_u64().map(|s| s.to_string()).unwrap_or_default(),
            relay: false,
        });
    }
    Ok(v)
}

/// Pairs with the stick whose ID is `stick`, using the code on its screen.
/// Returns the stick's key, to keep with its ID. `bad_code` is a wrong
/// code (the stick allows five tries), `pairing_closed` no code showing.
///
/// The code itself is never sent: each side proves it knows it (SPAKE2),
/// and the proof covers both keys, so nobody between them can swap one.
pub fn pair(carrier: &dyn Carrier, key: &AppKey, stick: &str, code: &str, name: &str) -> Result<[u8; 32], Refused> {
    let start = spake2::Start::new(code)?;
    let reply = plain(carrier, "/v1/pair", json!({"pA": B64.encode(start.share()), "app_key": B64.encode(key.public), "name": name}))?;
    let share_b = B64.decode(field(&reply, "pB")?).map_err(|_| Refused::new("bad_reply"))?;
    let stick_key = key_field(&reply, "stick_key")?;
    let (mine, theirs) = start.confirmations(stick, &share_b, &key.public, &stick_key)?;
    let reply = plain(carrier, "/v1/pair", json!({"confirm": B64.encode(mine)}))?;
    let confirm = B64.decode(field(&reply, "confirm")?).map_err(|_| Refused::new("bad_reply"))?;
    if !same(&confirm, &theirs) {
        return Err(Refused::new("stick_not_confirmed"));
    }
    if device_id(&stick_key) != stick {
        return Err(Refused::new("wrong_stick"));
    }
    Ok(stick_key)
}

/// A sealed session with a paired stick. It ends after a minute idle
/// (`no_session`): open another.
pub struct Session<'a> {
    carrier: &'a dyn Carrier,
    id: String,
    tx: Cipher,
    rx: Cipher,
    next: u64,
}

/// A session set down between requests, to be taken up again: opening one
/// is most of what a request costs a stick.
pub struct Kept {
    id: String,
    tx: Cipher,
    rx: Cipher,
    next: u64,
}

impl<'a> Session<'a> {
    pub fn keep(self) -> Kept {
        Kept { id: self.id, tx: self.tx, rx: self.rx, next: self.next }
    }

    /// The session again. If the stick has let it go since, the next
    /// request says `no_session`, having done nothing.
    pub fn resume(carrier: &'a dyn Carrier, kept: Kept) -> Session<'a> {
        Session { carrier, id: kept.id, tx: kept.tx, rx: kept.rx, next: kept.next }
    }

    /// `refused` means the stick doesn't know this app's key (pair again);
    /// `locked` that it's had too many of those and is waiting a minute.
    pub fn open(carrier: &'a dyn Carrier, key: &AppKey, stick: &str, stick_key: &[u8; 32]) -> Result<Session<'a>, Refused> {
        let prologue = [b"ECP v1".as_slice(), stick.as_bytes()].concat();
        let mut hs = Handshake::new(noise::KK, &prologue, &key.secret, stick_key);
        let first = hs.write(&random()?, b"");
        let reply = plain(carrier, "/v1/session", json!({"app_key": B64.encode(key.public), "msg": B64.encode(first)}))?;
        let msg = B64.decode(field(&reply, "msg")?).map_err(|_| Refused::new("bad_reply"))?;
        let (tx, rx) = hs.read(&msg).ok_or_else(|| Refused::new("stick_not_confirmed"))?;
        Ok(Session { carrier, id: field(&reply, "session")?.to_owned(), tx, rx, next: 0 })
    }

    /// Several requests in one trip. Each is its fields and the bytes that
    /// follow them; each answer is the stick's JSON, which may be an error.
    pub fn ask_many(&mut self, requests: &[(Value, &[u8])]) -> Result<Vec<Value>, Refused> {
        let mut body = Vec::new();
        let first = self.next + 1;
        for (fields, raw) in requests {
            self.next += 1;
            let mut fields = fields.clone();
            fields["id"] = json!(self.next);
            let header = fields.to_string();
            let mut plain = (header.len() as u16).to_be_bytes().to_vec();
            plain.extend_from_slice(header.as_bytes());
            plain.extend_from_slice(raw);
            let sealed = self.tx.seal(&plain, b"");
            if header.len() > u16::MAX as usize || sealed.len() > MAX_SEALED {
                return Err(Refused::new("too_large"));
            }
            body.extend_from_slice(&(sealed.len() as u16).to_be_bytes());
            body.extend_from_slice(&sealed);
        }
        let r = self.carrier.post(&format!("/v1/session/{}", self.id), &body)?;
        if r.status != 200 {
            return Err(Refused::new("no_session"));
        }
        let (mut data, mut replies) = (&r.body[..], Vec::new());
        while data.len() >= 2 {
            let n = u16::from_be_bytes([data[0], data[1]]) as usize;
            if data.len() < 2 + n {
                break;
            }
            let plain = self.rx.open(&data[2..2 + n], b"").ok_or_else(|| Refused::new("no_session"))?;
            data = &data[2 + n..];
            let h = plain.get(..2).map(|b| u16::from_be_bytes([b[0], b[1]]) as usize).unwrap_or(usize::MAX);
            let reply: Value = plain.get(2..2usize.saturating_add(h)).and_then(|b| serde_json::from_slice(b).ok()).ok_or_else(|| Refused::new("bad_reply"))?;
            if reply["id"].as_u64() != Some(first + replies.len() as u64) {
                return Err(Refused::new("wrong_reply"));
            }
            replies.push(reply);
        }
        if replies.len() != requests.len() {
            return Err(Refused::new("no_session"));
        }
        Ok(replies)
    }

    /// One request (`status`, `list`, `delete`, `apps`…), or why the stick said no.
    pub fn ask(&mut self, op: &str, mut fields: Value, raw: &[u8]) -> Result<Value, Refused> {
        fields["op"] = json!(op);
        let reply = self.ask_many(&[(fields, raw)])?.remove(0);
        refusal(reply)
    }

    /// [`ask`](Self::ask), again while the drive is busy: the machine may
    /// be reading it. `wait` is called before each retry (two seconds is
    /// right) and stops them by returning false.
    pub fn patiently(&mut self, op: &str, fields: Value, raw: &[u8], wait: &mut dyn FnMut() -> bool) -> Result<Value, Refused> {
        loop {
            match self.ask(op, fields.clone(), raw) {
                Err(e) if e.code == "busy" && wait() => {}
                r => return r,
            }
        }
    }

    /// Sends a file. It's written only once every byte has arrived and
    /// its SHA-256 matches, under a name that's free: `path`, or
    /// `Name-2`…`Name-9` when that's taken. Returns the name used.
    /// `sent` is told how many bytes have gone.
    pub fn send(&mut self, path: &str, data: &[u8], wait: &mut dyn FnMut() -> bool, sent: &mut dyn FnMut(usize)) -> Result<String, Refused> {
        let (stem, ext) = match path.rfind('.') {
            Some(dot) => (&path[..dot], &path[dot..]),
            None => (path, ""),
        };
        for attempt in 1..10 {
            let name = if attempt == 1 { path.to_owned() } else { format!("{stem}-{attempt}{ext}") };
            match self.put(&name, data, wait, sent) {
                Err(e) if e.code == "exists" => continue,
                r => return r.map(|()| name),
            }
        }
        Err(Refused { code: "exists".into(), message: "Name-2 to Name-9 are taken too".into(), relay: false })
    }

    /// Sends a file under exactly this name: `exists` if it's taken.
    pub fn put(&mut self, name: &str, data: &[u8], wait: &mut dyn FnMut() -> bool, sent: &mut dyn FnMut(usize)) -> Result<(), Refused> {
        let digest = hex(&sha256(&[data]));
        let upload = self.patiently("put.begin", json!({"path": name, "size": data.len(), "sha256": digest}), b"", wait)?["upload"].clone();
        // As many pieces to a trip as the carrier takes: all of them on the local network.
        let per = self.carrier.limit().map(|l| (l.saturating_sub(1024) / (CHUNK + 256)).max(1)).unwrap_or(usize::MAX);
        let pieces: Vec<(usize, &[u8])> = data.chunks(CHUNK).enumerate().map(|(i, c)| (i * CHUNK, c)).collect();
        let mut gone = 0;
        for trip in pieces.chunks(per.min(pieces.len().max(1))) {
            let requests: Vec<(Value, &[u8])> = trip.iter().map(|(at, c)| (json!({"op": "put.chunk", "upload": upload, "offset": at}), *c)).collect();
            for reply in self.ask_many(&requests)? {
                refusal(reply)?;
            }
            gone += trip.iter().map(|(_, c)| c.len()).sum::<usize>();
            sent(gone);
        }
        // A busy stick keeps the bytes, so only the commit is repeated.
        self.patiently("put.commit", json!({"upload": upload}), b"", wait)?;
        Ok(())
    }
}

fn refusal(reply: Value) -> Result<Value, Refused> {
    match reply["error"].as_str() {
        Some(code) => Err(Refused { code: code.into(), message: reply["message"].as_str().unwrap_or_default().into(), relay: false }),
        None => Ok(reply),
    }
}

/// A design sealed for a stick that's off, to leave with a relay.
pub struct Job {
    /// What the relay holds: it can read none of it.
    pub bytes: Vec<u8>,
    /// Opens the stick's receipt ([`open_receipt`]). Keep it until then.
    pub key: [u8; 32],
    pub number: u64,
}

/// A job's number: the time in milliseconds, or one more than this app's
/// last for this stick, whichever is larger. A stick takes each only once.
pub fn job_number(now_ms: u64, last: u64) -> u64 {
    now_ms.max(last + 1)
}

/// Seals `data` as `path` for the stick. Only that stick can open it, and
/// it can tell which paired app it's from.
pub fn make_job(key: &AppKey, stick: &str, stick_key: &[u8; 32], path: &str, data: &[u8], number: u64) -> Result<Job, Refused> {
    let file_key: [u8; 32] = random()?;
    let header = json!({"job": number, "path": path, "size": data.len(), "sha256": hex(&sha256(&[data])), "key": B64.encode(file_key)}).to_string();
    let prologue = [b"ECP v1 job".as_slice(), stick.as_bytes()].concat();
    let sealed = Handshake::new(noise::K, &prologue, &key.secret, stick_key).write(&random()?, header.as_bytes());
    let mut bytes = b"ECPJ\x01".to_vec();
    bytes.extend_from_slice(&key.public);
    bytes.extend_from_slice(&(sealed.len() as u16).to_be_bytes());
    bytes.extend_from_slice(&sealed);
    let count = data.len().div_ceil(JOB_CHUNK);
    for (i, piece) in data.chunks(JOB_CHUNK).enumerate() {
        let mut nonce = [0u8; 12];
        nonce[3..11].copy_from_slice(&(i as u64).to_be_bytes());
        nonce[11] = (i + 1 == count) as u8;
        bytes.extend_from_slice(&seal_once(&file_key, &nonce, piece, b""));
    }
    Ok(Job { bytes, key: file_key, number })
}

/// The stick's own word on a job: `{"job", "ok": true, "path"}` or
/// `{"job", "error"}`. `None` if the stick didn't seal it, or it's for
/// another job: show a design as sent only for a receipt that opens.
pub fn open_receipt(job_key: &[u8; 32], stick: &str, number: u64, sealed: &[u8]) -> Option<Value> {
    let mut key = [0u8; 32];
    hkdf(&[], job_key, b"ECP v1 receipt", &mut key);
    let ad = [b"ECP v1 receipt".as_slice(), stick.as_bytes()].concat();
    let v: Value = serde_json::from_slice(&noise::open_once(&key, &[0u8; 12], sealed, &ad)?).ok()?;
    (v["job"].as_u64() == Some(number)).then_some(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hkdf_matches_rfc_5869() {
        let mut okm = [0u8; 42];
        let ikm = [0x0b; 22];
        let salt: Vec<u8> = (0..13).collect();
        let info: Vec<u8> = (0xf0..0xfa).collect();
        hkdf(&salt, &ikm, &info, &mut okm);
        assert_eq!(hex(&okm), "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865");
    }

    #[test]
    fn ids_and_codes() {
        assert_eq!(device_id(&[0; 32]).len(), 26);
        assert_eq!(pairing_code("1234 5678").as_deref(), Some("12345678"));
        assert_eq!(pairing_code("1234-567"), None);
        assert_eq!(pairing_code("1234567a"), None);
        assert_eq!(job_number(10, 10), 11);
        assert_eq!(job_number(50, 10), 50);
    }

    #[test]
    fn a_job_is_framed_and_its_receipt_opens_only_with_its_key() {
        let (app, stick) = (AppKey::new().unwrap(), AppKey::new().unwrap());
        let id = device_id(&stick.public);
        let data = vec![7u8; JOB_CHUNK + 5];
        let job = make_job(&app, &id, &stick.public, "a.pes", &data, 42).unwrap();
        assert_eq!(&job.bytes[..5], b"ECPJ\x01");
        assert_eq!(&job.bytes[5..37], &app.public);
        let header = u16::from_be_bytes([job.bytes[37], job.bytes[38]]) as usize;
        assert_eq!(job.bytes.len(), 39 + header + data.len() + 2 * 16);
        assert!(!job.bytes.windows(5).any(|w| w == b"a.pes"));

        // A receipt as the stick seals it.
        let mut key = [0u8; 32];
        hkdf(&[], &job.key, b"ECP v1 receipt", &mut key);
        let ad = [b"ECP v1 receipt".as_slice(), id.as_bytes()].concat();
        let sealed = seal_once(&key, &[0; 12], br#"{"job":42,"ok":true,"path":"a.pes"}"#, &ad);
        assert_eq!(open_receipt(&job.key, &id, 42, &sealed).unwrap()["path"], "a.pes");
        assert!(open_receipt(&job.key, &id, 43, &sealed).is_none());
        assert!(open_receipt(&[1; 32], &id, 42, &sealed).is_none());
        assert!(open_receipt(&job.key, "another", 42, &sealed).is_none());
    }
}
