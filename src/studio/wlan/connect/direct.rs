//! Straight to a stick on this network, sealed end to end: no account
//! and no server between. A stick paired here answers the same calls the
//! server does, so sending and the file list don't care which they have.
use super::*;
use std::collections::BTreeMap;
use zigzag_ecp::{self as ecp, Carrier, Refused, Session, net, store::Store};

/// The app's own way out (the system's curl), for the protocol's requests.
struct Out;

impl net::Http for Out {
    fn send(&self, method: &str, url: &str, headers: &[(&str, &str)], body: Option<&[u8]>, max_time: Duration) -> Result<(u16, Vec<u8>), String> {
        let content = headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("content-type")).map_or("application/octet-stream", |(_, v)| v);
        cloud::send(&cloud::Request {
            method: method.into(),
            url: url.into(),
            headers: headers.iter().filter(|(k, _)| !k.eq_ignore_ascii_case("content-type")).map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            body: body.map(|b| (content.to_owned(), b.to_vec())),
            max_time,
        })
    }
}

/// A stick that answered on this network.
#[derive(Clone)]
pub(super) struct Near {
    pub(super) info: net::Info,
    address: String,
    /// This ZigZag holds its key.
    pub(super) paired: bool,
}

#[derive(Default)]
struct State {
    store: Option<Store>,
    near: BTreeMap<String, Near>,
    /// The server's name for a stick, to the stick's own.
    alias: BTreeMap<String, String>,
    /// What each stick confirmed, newest first.
    done: BTreeMap<String, Vec<Value>>,
    /// The session open with each stick, and when it was last used.
    kept: BTreeMap<String, (ecp::Kept, Instant)>,
}

thread_local! {
    /// The stick had let go of the session this request was made in.
    static LOST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

static STATE: std::sync::LazyLock<Mutex<State>> = std::sync::LazyLock::new(Mutex::default);

fn file() -> Option<PathBuf> {
    (!cfg!(test)).then(|| crate::dock::config_file("connect-key.json")).flatten()
}

impl State {
    /// This ZigZag's key and the sticks it's paired with. Made the first
    /// time it's needed; a file that can't be read is left alone.
    fn store(&mut self) -> Result<&mut Store, String> {
        if self.store.is_none() {
            let saved = file().filter(|p| p.exists());
            self.store = Some(match saved {
                Some(path) => std::fs::read_to_string(path).ok().and_then(|t| Store::from_json(&t)).ok_or_else(bad_reply)?,
                None => Store::new().map_err(|e| e.to_string())?,
            });
        }
        Ok(self.store.as_mut().unwrap())
    }

    fn save(&mut self) -> Result<(), String> {
        let (Some(path), Some(store)) = (file(), &self.store) else {
            return Ok(());
        };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        crate::session::write_private(&path, &store.to_json()).map_err(|e| e.to_string())
    }
}

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The server's `id` for a stick is now known to be the stick `ecp`,
/// which the account calls `label`: it keeps that name without one too.
pub(super) fn same(id: &str, ecp: &str, label: &str) {
    let mut s = state();
    s.alias.insert(id.to_owned(), ecp.to_owned());
    if let Ok(store) = s.store()
        && let Some(p) = store.stick_mut(ecp)
        && p.label.as_deref() != Some(label)
    {
        p.label = Some(label.chars().take(64).collect());
        let _ = s.save();
    }
}

/// The sticks on this network now: those that announce themselves, and
/// the paired ones still at the address they had.
pub(super) fn look(wait: Duration) -> Vec<Near> {
    // (A test never asks the network.)
    let mut addresses = if cfg!(test) { Vec::new() } else { net::discover(wait) };
    let known: Vec<(String, String)> = {
        let mut s = state();
        s.store().map(|st| st.sticks.iter().filter_map(|p| Some((p.id.clone(), p.address.clone()?))).collect()).unwrap_or_default()
    };
    for (_, address) in &known {
        if !addresses.contains(address) {
            addresses.push(address.clone());
        }
    }
    let asked: Vec<_> = addresses
        .into_iter()
        .map(|address| std::thread::spawn(move || net::describe(&Out, &address).ok().map(|info| (info, address))))
        .collect();
    let found: Vec<(net::Info, String)> = asked.into_iter().filter_map(|t| t.join().ok().flatten()).collect();
    let mut s = state();
    let mut near = BTreeMap::new();
    let mut moved = false;
    for (info, address) in found {
        let paired = match s.store().ok().and_then(|st| st.stick_mut(&info.id)) {
            Some(p) => {
                if p.address.as_deref() != Some(&address) {
                    p.address = Some(address.clone());
                    moved = true;
                }
                true
            }
            None => false,
        };
        near.entry(info.id.clone()).or_insert(Near { info, address, paired });
    }
    if moved {
        let _ = s.save();
    }
    s.near = near.clone();
    near.into_values().collect()
}

/// This ZigZag's sticks, each by its own name and the one it announces,
/// and its firmware when it's on this network now.
pub(super) fn paired(wait: Duration) -> Vec<(String, String, String, Option<String>)> {
    let near = look(wait);
    let mut s = state();
    let Ok(store) = s.store() else {
        return Vec::new();
    };
    let firmware = |id: &str| near.iter().find(|n| n.info.id == id).map(|n| n.info.firmware.clone());
    store.sticks.iter().map(|p| (p.id.clone(), p.name.clone(), p.label.clone().unwrap_or_else(|| p.name.clone()), firmware(&p.id))).collect()
}

/// Whether this ZigZag is paired with any stick itself.
pub(super) fn any() -> bool {
    state().store().is_ok_and(|s| !s.sticks.is_empty())
}

fn said(e: Refused) -> String {
    match e.code.as_str() {
        "bad_code" => tr("That code isn't the one on the stick. Check it and try again.").into(),
        "pairing_closed" => tr("The stick isn't showing a code. Hold its button for two seconds and try again.").into(),
        "locked" | "rate_limited" => tr("Too many tries. Wait a minute, then try the code the stick shows now.").into(),
        "unreachable" => unreachable(),
        _ => e.to_string(),
    }
}

fn unreachable() -> String {
    tr("Couldn't reach the stick on this network.").into()
}

/// The eight digits a stick shows, however they were typed.
pub(super) fn code(typed: &str) -> Option<String> {
    ecp::pairing_code(typed)
}

/// Pairs with the stick on this network that's showing a code, and
/// returns its own name and the one it announces. The code never leaves
/// this computer.
pub(super) fn pair(code: &str) -> Result<(String, String, String), String> {
    let open: Vec<Near> = look(Duration::from_millis(1500)).into_iter().filter(|n| n.info.pairing_open).collect();
    let stick = match open.as_slice() {
        [one] => one.clone(),
        [] => return Err(tr("No stick on this network is showing a code. Connect this computer to the same Wi-Fi as the stick.").into()),
        _ => return Err(tr("More than one stick is showing a code. Pair them one at a time.").into()),
    };
    let key = state().store()?.key.clone();
    let carrier = net::Local { http: &Out, address: stick.address.clone() };
    let theirs = ecp::pair(&carrier, &key, &stick.info.id, code, "ZigZag").map_err(said)?;
    let mut s = state();
    s.store()?.paired(&stick.info.id, theirs, &stick.info.name, Some(stick.address.clone()));
    s.save()?;
    let paired = Near { paired: true, ..stick };
    s.near.insert(paired.info.id.clone(), paired.clone());
    Ok((paired.info.id, paired.info.name, paired.info.firmware))
}

/// The stick called `id` (by the server, or by itself), when it's paired
/// here and on this network: its calls then go straight to it.
pub(super) fn api(id: &str) -> Option<Api> {
    let mut s = state();
    let ecp = s.alias.get(id).cloned().unwrap_or_else(|| id.to_owned());
    let near = s.near.get(&ecp).filter(|n| n.paired)?.clone();
    let store = s.store().ok()?;
    let stick = Stick { key: store.key.clone(), id: ecp.clone(), theirs: store.stick(&ecp)?.key, address: near.address };
    Some(Api::through("http://stick", Arc::new(stick)))
}

/// One paired stick, answering what the server would for it.
struct Stick {
    key: ecp::AppKey,
    id: String,
    theirs: [u8; 32],
    address: String,
}

fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < b.len() {
        let hex = |n: usize| b.get(n).and_then(|c| (*c as char).to_digit(16));
        if b[i] == b'%' && let (Some(h), Some(l)) = (hex(i + 1), hex(i + 2)) {
            out.push((h * 16 + l) as u8);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A drive the machine or computer is reading is asked again every two
/// seconds, for a minute and a half: a computer can read a stick that's
/// just changed for most of a minute.
fn patience() -> impl FnMut() -> bool {
    let mut left = 45;
    move || {
        left -= 1;
        std::thread::sleep(Duration::from_secs(2));
        left > 0
    }
}

fn refuse(status: u16, code: &str, message: String) -> (u16, Vec<u8>) {
    (status, json!({"error": {"code": code, "message": message}}).to_string().into_bytes())
}

pub(super) fn file_listing(reply: &Value) -> Value {
    json!({"files": reply["files"], "sizedDelete": reply["sized_delete"] == true})
}

impl Stick {
    /// What the stick said no with, as the server would put it. `sure`
    /// is whether nothing can have been written.
    fn refused(&self, e: Refused, sure: bool) -> (u16, Vec<u8>) {
        if e.code == "no_session" {
            LOST.set(true);
        }
        let message: String = match e.code.as_str() {
            "full" => tr("The stick is full. Free up space and try again.").into(),
            "too_large" => tr("Too big to be a machine file.").into(),
            "refused" => tr("The stick no longer knows this computer. Pair it again.").into(),
            "unreachable" => return refuse(if sure { 404 } else { 503 }, "offline", unreachable()),
            _ if e.message.is_empty() => e.code.clone(),
            _ => e.message.clone(),
        };
        let status = match e.code.as_str() {
            "busy" | "exists" => 409,
            "digest_mismatch" | "not_found" => 412,
            _ if sure => 400,
            _ => 502,
        };
        refuse(status, &e.code, message)
    }

    fn answer(&self, req: &cloud::Request) -> (u16, Vec<u8>) {
        let path = req.url.strip_prefix("http://stick").unwrap_or(&req.url);
        let (path, query) = path.split_once('?').unwrap_or((path, ""));
        let field = |name: &str| query.split('&').find_map(|kv| kv.split_once('=').filter(|(k, _)| *k == name).map(|(_, v)| decode(v)));
        let what = path.strip_prefix(DEVICES).and_then(|p| p.strip_prefix('/')).map(|p| p.split_once('/').map_or("", |(_, rest)| rest));
        if (req.method.as_str(), what) == ("GET", Some("")) {
            let done = state().done.get(&self.id).cloned().unwrap_or_default();
            return (200, json!({"jobs": done}).to_string().into_bytes());
        }
        // A session is kept between requests: opening one is most of the
        // second a request used to take. One the stick has let go of says
        // so without doing anything, and the request is made again.
        let carrier = net::Local { http: &Out, address: self.address.clone() };
        let kept = state().kept.remove(&self.id).filter(|(_, at)| at.elapsed() < Duration::from_secs(45));
        if let Some((kept, _)) = kept {
            LOST.set(false);
            let mut session = Session::resume(&carrier as &dyn Carrier, kept);
            let reply = self.act(&mut session, req, what, &field);
            if !LOST.get() {
                state().kept.insert(self.id.clone(), (session.keep(), Instant::now()));
                return reply;
            }
        }
        let mut session = match Session::open(&carrier as &dyn Carrier, &self.key, &self.id, &self.theirs) {
            Ok(s) => s,
            Err(e) => return self.refused(e, true),
        };
        let reply = self.act(&mut session, req, what, &field);
        state().kept.insert(self.id.clone(), (session.keep(), Instant::now()));
        reply
    }

    fn act(&self, session: &mut Session, req: &cloud::Request, what: Option<&str>, field: &dyn Fn(&str) -> Option<String>) -> (u16, Vec<u8>) {
        match (req.method.as_str(), what) {
            // (The list the stick keeps: asking what each file holds would
            // take the drive from the machine, and a delete goes by size.)
            ("GET", Some("files")) => match session.ask("list", json!({}), b"") {
                // ECP v1 only creates files. With no guarded replacement,
                // the sender chooses a fresh name even if it has a receipt.
                Ok(v) => (200, file_listing(&v).to_string().into_bytes()),
                Err(e) => self.refused(e, true),
            },
            ("PUT" | "POST", Some("files")) => {
                let (Some(name), Some((_, bytes))) = (field("path"), &req.body) else {
                    return refuse(400, "bad_request", bad_reply());
                };
                // Never emulate replacement by deleting the old design first.
                // The new upload can still fail or lose its connection.
                if field("if_sha256").is_some_and(|d| d != "absent") {
                    return refuse(412, "digest_mismatch", files::changed());
                }
                // (Written once the machine isn't reading: the stick holds
                // the bytes meanwhile.)
                let mut written = false;
                let result = session.put(&name, bytes, &mut patience(), &mut |n| written = n >= bytes.len());
                match result {
                    Ok(()) => {
                        let id = format!("direct-{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
                        let job = json!({"id": id, "type": "send", "path": name, "size": bytes.len(), "state": "done"});
                        let mut s = state();
                        let done = s.done.entry(self.id.clone()).or_default();
                        done.insert(0, job);
                        done.truncate(20);
                        (200, json!({"job": {"id": id}}).to_string().into_bytes())
                    }
                    // Once every byte has gone, a lost answer may be a written file.
                    Err(e) => self.refused(e, !written),
                }
            }
            ("DELETE", Some("verified-delete")) => {
                let (Some(name), Some(digest)) = (field("path"), field("if_sha256")) else {
                    return refuse(400, "bad_request", bad_reply());
                };
                match session.patiently("delete", json!({"path": name, "sha256": digest}), b"", &mut patience()) {
                    Ok(_) => (200, json!({"ok": true}).to_string().into_bytes()),
                    Err(e) => self.refused(e, false),
                }
            }
            ("POST", Some("sized-delete")) => {
                let files = req.body.as_ref().and_then(|(_, b)| serde_json::from_slice::<Value>(b).ok()).map(|v| v["files"].clone());
                let Some(files) = files.filter(Value::is_array) else {
                    return refuse(400, "bad_request", bad_reply());
                };
                match session.patiently("delete", json!({"files": files}), b"", &mut patience()) {
                    Ok(_) => (200, json!({"ok": true}).to_string().into_bytes()),
                    Err(e) => self.refused(e, false),
                }
            }
            _ => refuse(404, "not_found", bad_reply()),
        }
    }
}

impl cloud::Transport for Stick {
    fn send(&self, req: &cloud::Request) -> Result<(u16, Vec<u8>), String> {
        Ok(self.answer(req))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_in_an_address_reads_back() {
        assert_eq!(decode(&cloud::encode("EMB/Embf/Rosé 1.jef")), "EMB/Embf/Rosé 1.jef");
        assert_eq!(decode("100%"), "100%");
    }

    /// Against a real stick: `ECP_STORE` is a pairing file, `ECP_ADDRESS`
    /// where the stick is.
    #[test]
    #[ignore]
    fn a_paired_stick_answers_as_the_server_would() {
        let store = Store::from_json(&std::fs::read_to_string(std::env::var("ECP_STORE").unwrap()).unwrap()).unwrap();
        let address = std::env::var("ECP_ADDRESS").unwrap();
        let info = net::describe(&Out, &address).unwrap();
        {
            let mut s = state();
            s.near.insert(info.id.clone(), Near { info: info.clone(), address, paired: true });
            s.store = Some(store);
        }
        same("server-name", &info.id, "Sewing room");
        let login = Login::local();
        let api = login.api("server-name").unwrap();
        let bytes = vec![7u8; 200_000];
        let digest = zigzag::cloud::fonts::sha256_hex(&bytes);
        let files = "/v1/connect/devices/server-name/files";
        let listed = |api: &Api| api.call("GET", files, None, &[]).unwrap()["files"].as_array().unwrap().iter().any(|f| f["path"] == "Direct test.pes");

        let t = Instant::now();
        assert!(!listed(&api));
        let first = t.elapsed();
        let t = Instant::now();
        for _ in 0..5 {
            listed(&api);
        }
        eprintln!("first list {first:?}, then {:?} each", t.elapsed() / 5);
        let put = format!("{files}?path={}&if_sha256=absent&if_idle=1", cloud::encode("Direct test.pes"));
        let t = Instant::now();
        let sent = api.call("PUT", &put, Some(("application/octet-stream", &bytes)), &[]).unwrap();
        eprintln!("sending {} bytes took {:?}", bytes.len(), t.elapsed());
        let jobs = api.call("GET", "/v1/connect/devices/server-name", None, &[]).unwrap();
        assert_eq!(jobs["jobs"][0]["id"], sent["job"]["id"]);
        assert_eq!(jobs["jobs"][0]["state"], "done");
        assert!(listed(&api));
        // An old receipt cannot make a direct resend remove the existing design.
        let replace = put.replace("absent", &digest);
        let refused = api.call("PUT", &replace, Some(("application/octet-stream", b"edited")), &[]).unwrap_err();
        assert_eq!(refused.status, 412);
        assert!(listed(&api));
        // (A stick with the firmware for it deletes by size, several at once.)
        if std::env::var("ECP_SIZED").is_ok() {
            let sized = |size: usize| api.json("POST", "/v1/connect/devices/server-name/sized-delete", &json!({"files": [{"path": "Direct test.pes", "size": size}]}));
            assert_eq!(api.call("GET", files, None, &[]).unwrap()["sizedDelete"], true);
            let t = Instant::now();
            assert_eq!(sized(1).unwrap_err().status, 412);
            assert_eq!(sized(bytes.len()).unwrap()["ok"], true);
            eprintln!("sized deletes took {:?}", t.elapsed());
            assert!(!listed(&api));
            return;
        }
        // The name is taken now, and only its own contents take it away.
        let again = api.call("PUT", &put, Some(("application/octet-stream", &bytes)), &[]).unwrap_err();
        assert_eq!((again.status, again.code.as_str()), (409, "exists"));
        let gone = |digest: &str| api.call("DELETE", &format!("/v1/connect/devices/server-name/verified-delete?path={}&if_sha256={digest}", cloud::encode("Direct test.pes")), None, &[]);
        assert_eq!(gone(&"0".repeat(64)).unwrap_err().status, 412);
        assert_eq!(gone(&digest).unwrap()["ok"], true);
        assert!(!listed(&api));
    }
}
