//! What this ZigZag remembers about sticks: its own key, and for each
//! stick it has paired with, the stick's key and where it was last found.
//! Kept as JSON; the app decides where (somewhere only this person reads:
//! the key in it is what the sticks trust).

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use serde_json::{Value, json};

use crate::{AppKey, Refused};

/// A design left with a relay, until the stick's receipt is read.
#[derive(Clone, Debug, PartialEq)]
pub struct Waiting {
    /// Size in bytes, absent from older pairing files.
    pub size: Option<usize>,
    /// Identifies the account at this relay, independent of its session.
    pub account: Option<String>,
    /// Empty until the relay acknowledges the upload. Never re-post it
    /// if the reply is lost.
    pub id: String,
    pub key: [u8; 32],
    pub number: u64,
    /// The design's name, for the person.
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Paired {
    pub id: String,
    pub key: [u8; 32],
    pub name: String,
    /// What the person's account calls it, once that's been seen.
    pub label: Option<String>,
    /// Its address when it was last found on this network.
    pub address: Option<String>,
    /// The highest job number used for it.
    pub last_job: u64,
    pub waiting: Vec<Waiting>,
    /// What it was last known to have on it: a design left for it while
    /// it's off isn't given one of these names, which it would refuse.
    pub names: Vec<String>,
    /// How the last designs sent to it went, newest first, as the app
    /// lists them (JSON objects).
    pub done: Vec<Value>,
    /// Only a fresh pairing may initiate a link from a device-list refresh.
    pub auto_link: bool,
}

pub struct Store {
    pub key: AppKey,
    pub sticks: Vec<Paired>,
}

fn key32(v: &Value) -> Option<[u8; 32]> {
    B64.decode(v.as_str()?).ok()?.try_into().ok()
}

impl Store {
    /// A new one, with a key of its own.
    pub fn new() -> Result<Store, Refused> {
        Ok(Store { key: AppKey::new()?, sticks: Vec::new() })
    }

    /// As [`to_json`](Self::to_json) wrote it. `None` for anything else:
    /// don't replace a file that won't read with a new key, or every
    /// stick has to be paired again.
    pub fn from_json(text: &str) -> Option<Store> {
        let v: Value = serde_json::from_str(text).ok()?;
        if v["version"] != 1 {
            return None;
        }
        let sticks = v["sticks"]
            .as_array()?
            .iter()
            .filter_map(|s| {
                Some(Paired {
                    id: s["id"].as_str()?.to_owned(),
                    key: key32(&s["key"])?,
                    name: s["name"].as_str().unwrap_or_default().to_owned(),
                    label: s["label"].as_str().map(str::to_owned),
                    address: s["address"].as_str().map(str::to_owned),
                    last_job: s["last_job"].as_u64().unwrap_or(0),
                    // Old pairing files cannot tell us who previously linked
                    // the stick. Leave those links to an explicit Link click.
                    names: s["names"]
                        .as_array()
                        .map(|n| n.iter().filter_map(|n| n.as_str().map(str::to_owned)).collect())
                        .unwrap_or_default(),
                    done: s["done"].as_array().cloned().unwrap_or_default(),
                    auto_link: s["auto_link"].as_bool() == Some(true) && s["apart"] != true,
                    waiting: s["waiting"]
                        .as_array()
                        .map(|w| {
                            w.iter()
                                .filter_map(|j| {
                                    Some(Waiting {
                                        id: j["id"].as_str()?.to_owned(),
                                        key: key32(&j["key"])?,
                                        number: j["number"].as_u64()?,
                                        name: j["name"].as_str().unwrap_or_default().to_owned(),
                                        size: j["size"].as_u64().and_then(|n| n.try_into().ok()),
                                        account: j["account"].as_str().map(str::to_owned),
                                    })
                                })
                                .collect()
                        })
                        .unwrap_or_default(),
                })
            })
            .collect();
        Some(Store { key: AppKey::from_secret(key32(&v["key"])?), sticks })
    }

    pub fn to_json(&self) -> String {
        let sticks: Vec<Value> = self
            .sticks
            .iter()
            .map(|s| {
                let waiting: Vec<Value> = s.waiting.iter().map(|j| json!({
                    "id": j.id, "key": B64.encode(j.key), "number": j.number,
                    "name": j.name, "size": j.size, "account": j.account,
                })).collect();
                json!({
                    "id": s.id, "key": B64.encode(s.key), "name": s.name, "label": s.label,
                    "address": s.address, "last_job": s.last_job, "waiting": waiting,
                    "names": s.names, "done": s.done,
                    "auto_link": s.auto_link, "apart": !s.auto_link,
                })
            })
            .collect();
        json!({"version": 1, "key": B64.encode(self.key.secret()), "sticks": sticks}).to_string()
    }

    pub fn stick(&self, id: &str) -> Option<&Paired> {
        self.sticks.iter().find(|s| s.id == id)
    }

    pub fn stick_mut(&mut self, id: &str) -> Option<&mut Paired> {
        self.sticks.iter_mut().find(|s| s.id == id)
    }

    /// A stick just paired with, replacing what was known of it.
    pub fn paired(&mut self, id: &str, key: [u8; 32], name: &str, address: Option<String>) {
        if let Some(p) = self.stick_mut(id).filter(|p| p.key == key) {
            p.name = name.into();
            p.address = address;
            return;
        }
        let label = self.stick(id).and_then(|s| s.label.clone());
        self.sticks.retain(|s| s.id != id);
        self.sticks.push(Paired {
            id: id.into(), key, name: name.into(), label, address,
            last_job: 0, waiting: Vec::new(), names: Vec::new(), done: Vec::new(), auto_link: true,
        });
    }
}

/// How many of a stick's sends are remembered.
const SENDS_KEPT: usize = 20;

impl Paired {
    /// A design sent, or refused: the newest first.
    pub fn sent(&mut self, job: Value) {
        self.done.insert(0, job);
        self.done.truncate(SENDS_KEPT);
    }

    /// The stick has a file called `name`.
    pub fn has(&mut self, name: &str) {
        let name = name.trim_start_matches('/');
        if !self.names.iter().any(|n| n.eq_ignore_ascii_case(name)) {
            self.names.push(name.to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_saved_reads_back_and_nothing_else_does() {
        let mut store = Store::new().unwrap();
        store.paired("abc", [3; 32], "Sewing room", Some("10.0.0.2".into()));
        let s = store.stick_mut("abc").unwrap();
        s.last_job = 9;
        s.waiting.push(Waiting { id: "j1".into(), key: [4; 32], number: 9, name: "rose.pes".into(), size: Some(4), account: Some("a".into()) });
        s.auto_link = false;
        s.has("/Rose.pes");
        s.has("ROSE.PES");
        assert_eq!(s.names, ["Rose.pes"]);
        for n in 0..30 {
            s.sent(json!({"id": n}));
        }
        assert_eq!((s.done.len(), &s.done[0]["id"]), (SENDS_KEPT, &json!(29)));
        let back = Store::from_json(&store.to_json()).unwrap();
        assert_eq!(back.sticks, store.sticks);
        assert_eq!(back.key.public, store.key.public);
        assert!(Store::from_json("{}").is_none());
        assert!(Store::from_json("not json").is_none());
        // Pairing again with the same stick keeps its job numbers going up.
        store.paired("abc", [3; 32], "Sewing room", None);
        assert_eq!(store.stick("abc").unwrap().last_job, 9);
        let paired = store.stick("abc").unwrap();
        assert_eq!(paired.waiting, back.stick("abc").unwrap().waiting);
        assert!(!paired.auto_link);
        assert_eq!(paired.address, None);
        let mut old: Value = serde_json::from_str(&store.to_json()).unwrap();
        let entry = old["sticks"][0].as_object_mut().unwrap();
        entry.remove("auto_link");
        entry.insert("apart".into(), json!(false));
        assert!(!Store::from_json(&old.to_string()).unwrap().stick("abc").unwrap().auto_link);
        store.paired("abc", [5; 32], "Reset since", None);
        assert_eq!(store.stick("abc").unwrap().last_job, 0);
        assert!(store.stick("abc").unwrap().waiting.is_empty());
    }
}
