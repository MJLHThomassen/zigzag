//! Try this crate against a real stick, from a terminal:
//!
//!     cargo run -p zigzag-ecp --example stick -- find
//!     cargo run -p zigzag-ecp --example stick -- pair <address>      (the code in ZIGZAG_CODE)
//!     cargo run -p zigzag-ecp --example stick -- status <address>
//!     cargo run -p zigzag-ecp --example stick -- send <address> rose.pes
//!     cargo run -p zigzag-ecp --example stick -- delete <address> rose.pes
//!
//! Pairings are kept in the file ECP_STORE names (./ecp-store.json).
//! A development tool: ZigZag itself keeps them with the account.

use std::io::Write;
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::json;
use sha2::{Digest, Sha256};
use zigzag_ecp::net::{Http, Local, describe, discover};
use zigzag_ecp::store::Store;
use zigzag_ecp::{Refused, Session, pair, pairing_code};

struct Curl;

impl Http for Curl {
    fn send(&self, method: &str, url: &str, headers: &[(&str, &str)], body: Option<&[u8]>, max_time: Duration) -> Result<(u16, Vec<u8>), String> {
        let mut cmd = Command::new("curl");
        cmd.args(["--silent", "--show-error", "--request", method, "--max-time", &max_time.as_secs().to_string(), "--write-out", "\n%{http_code}"]);
        for (k, v) in headers {
            cmd.args(["--header", &format!("{k}: {v}")]);
        }
        if body.is_some() {
            cmd.args(["--data-binary", "@-"]);
        }
        let mut child = cmd.arg(url).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
        let mut stdin = child.stdin.take().unwrap();
        if let Some(b) = body {
            stdin.write_all(b).map_err(|e| e.to_string())?;
        }
        drop(stdin);
        let out = child.wait_with_output().map_err(|e| e.to_string())?;
        let cut = out.stdout.iter().rposition(|&b| b == b'\n').ok_or("no answer")?;
        let status = String::from_utf8_lossy(&out.stdout[cut + 1..]).trim().parse().unwrap_or(0);
        if status == 0 {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
        }
        Ok((status, out.stdout[..cut].to_vec()))
    }
}

fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), Refused> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize| args.get(i).cloned().ok_or_else(|| Refused::new("usage: stick find | pair|status|list <address> | send|delete <address> <file>"));
    let path = std::env::var("ECP_STORE").unwrap_or_else(|_| "ecp-store.json".into());
    let mut store = match std::fs::read_to_string(&path) {
        Ok(text) => Store::from_json(&text).ok_or_else(|| Refused::new("the store file won't read"))?,
        Err(_) => Store::new()?,
    };
    let save = |store: &Store| std::fs::write(&path, store.to_json()).map_err(|e| Refused { code: "store".into(), message: e.to_string(), relay: false });

    if arg(0)? == "find" {
        for address in discover(Duration::from_secs(3)) {
            match describe(&Curl, &address) {
                Ok(i) => println!("{address}  {}  {}  {} {}{}", i.id, i.name, i.model, i.firmware, if store.stick(&i.id).is_some() { "  (paired)" } else { "" }),
                Err(e) => println!("{address}  {e}"),
            }
        }
        return Ok(());
    }
    let address = arg(1)?;
    let info = describe(&Curl, &address)?;
    let carrier = Local { http: &Curl, address: address.clone() };
    if arg(0)? == "pair" {
        let code = std::env::var("ZIGZAG_CODE").ok().and_then(|c| pairing_code(&c)).ok_or_else(|| Refused::new("Set ZIGZAG_CODE to the eight digits on the stick"))?;
        let key = pair(&carrier, &store.key, &info.id, &code, "ZigZag (example)")?;
        store.paired(&info.id, key, &info.name, Some(address));
        save(&store)?;
        println!("Paired with {}", info.name);
        return Ok(());
    }
    let stick = store.stick(&info.id).ok_or_else(|| Refused::new("Not paired with that stick"))?;
    let mut session = Session::open(&carrier, &store.key, &stick.id, &stick.key)?;
    let mut wait = || {
        std::thread::sleep(Duration::from_secs(2));
        true
    };
    match arg(0)?.as_str() {
        "status" | "list" => println!("{:#}", session.ask(&arg(0)?, json!({"sha256": std::env::var("ECP_SHA").is_ok()}), b"")?),
        "send" => {
            let file = arg(2)?;
            let data = std::fs::read(&file).map_err(|e| Refused { code: "file".into(), message: e.to_string(), relay: false })?;
            let name = std::path::Path::new(&file).file_name().unwrap().to_string_lossy().into_owned();
            let started = std::time::Instant::now();
            let used = session.send(&name, &data, &mut wait, &mut |_| {})?;
            println!("Sent as {used} in {:.1} s", started.elapsed().as_secs_f32());
        }
        "delete" => {
            let file = arg(2)?;
            let data = std::fs::read(&file).map_err(|e| Refused { code: "file".into(), message: e.to_string(), relay: false })?;
            let name = std::path::Path::new(&file).file_name().unwrap().to_string_lossy().into_owned();
            let digest: String = Sha256::digest(&data).iter().map(|b| format!("{b:02x}")).collect();
            session.patiently("delete", json!({"path": name, "sha256": digest}), b"", &mut wait)?;
            println!("Deleted {name}: the stick's copy matched");
        }
        _ => return Err(Refused::new("unknown command")),
    }
    Ok(())
}
