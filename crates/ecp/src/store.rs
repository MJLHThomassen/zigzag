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
    /// The relay's name for it.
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
    /// The person took it out of their account: it isn't linked again
    /// until they ask.
    pub apart: bool,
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
                    apart: s["apart"].as_bool().unwrap_or(false),
                    waiting: s["waiting"]
                        .as_array()
                        .map(|w| {
                            w.iter()
                                .filter_map(|j| {
                                    Some(Waiting { id: j["id"].as_str()?.to_owned(), key: key32(&j["key"])?, number: j["number"].as_u64()?, name: j["name"].as_str().unwrap_or_default().to_owned() })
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
                let waiting: Vec<Value> = s.waiting.iter().map(|j| json!({"id": j.id, "key": B64.encode(j.key), "number": j.number, "name": j.name})).collect();
                json!({"id": s.id, "key": B64.encode(s.key), "name": s.name, "label": s.label, "address": s.address, "last_job": s.last_job, "waiting": waiting, "apart": s.apart})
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
        let last_job = self.stick(id).filter(|s| s.key == key).map(|s| s.last_job).unwrap_or(0);
        let label = self.stick(id).and_then(|s| s.label.clone());
        let apart = self.stick(id).is_some_and(|s| s.key == key && s.apart);
        self.sticks.retain(|s| s.id != id);
        self.sticks.push(Paired { id: id.into(), key, name: name.into(), label, address, last_job, waiting: Vec::new(), apart });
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
        s.waiting.push(Waiting { id: "j1".into(), key: [4; 32], number: 9, name: "rose.pes".into() });
        s.apart = true;
        let back = Store::from_json(&store.to_json()).unwrap();
        assert_eq!(back.sticks, store.sticks);
        assert_eq!(back.key.public, store.key.public);
        assert!(Store::from_json("{}").is_none());
        assert!(Store::from_json("not json").is_none());
        // Pairing again with the same stick keeps its job numbers going up.
        store.paired("abc", [3; 32], "Sewing room", None);
        assert_eq!(store.stick("abc").unwrap().last_job, 9);
        store.paired("abc", [5; 32], "Reset since", None);
        assert_eq!(store.stick("abc").unwrap().last_job, 0);
    }
}
