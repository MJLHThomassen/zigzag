//! This client against the stick's own protocol code: zigzag-connect ›
//! tests/ecp_stick.c, the firmware's pairing, sessions and relay messages
//! around a stand-in drive. Set ECP_STICK to the built program (the
//! firmware's `tests/host.py` keeps one where ECP_KEEP_STICK says);
//! without it this test does nothing.

use std::cell::RefCell;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::json;
use zigzag_ecp::*;

struct Stick {
    io: RefCell<(ChildStdin, BufReader<ChildStdout>)>,
    child: Child,
    id: String,
    /// As a relay carries: at most this much to a request.
    limit: Option<usize>,
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
}

impl Stick {
    fn start(program: &str) -> Stick {
        let mut child = Command::new(program).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let mut id = String::new();
        out.read_line(&mut id).unwrap();
        Stick { io: RefCell::new((child.stdin.take().unwrap(), out)), child, id: id.trim().into(), limit: None }
    }

    fn command(&self, line: &str) -> String {
        let mut io = self.io.borrow_mut();
        writeln!(io.0, "{line}").unwrap();
        io.0.flush().unwrap();
        let mut answer = String::new();
        io.1.read_line(&mut answer).unwrap();
        answer.trim_end_matches('\n').to_owned()
    }

    fn file(&self, path: &str) -> Option<Vec<u8>> {
        let hex = self.command(&format!("file {path}"));
        (hex != "none").then(|| unhex(&hex))
    }
}

impl Drop for Stick {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

impl Carrier for Stick {
    fn post(&self, path: &str, body: &[u8]) -> Result<Reply, Refused> {
        if let Some(limit) = self.limit {
            assert!(body.len() <= limit, "a request of {} bytes through a relay", body.len());
        }
        let answer = match path.strip_prefix("/v1/session/") {
            Some(id) => self.command(&format!("msg {id} {}", hex(body))),
            None => self.command(&format!("{} {}", &path[4..], std::str::from_utf8(body).unwrap())),
        };
        let (status, rest) = answer.split_once(' ').unwrap_or((&answer, ""));
        let body = if path.starts_with("/v1/session/") { unhex(rest) } else { rest.as_bytes().to_vec() };
        Ok(Reply { status: status.parse().unwrap(), body })
    }

    fn limit(&self) -> Option<usize> {
        self.limit
    }
}

fn code(e: Result<impl Sized, Refused>) -> String {
    e.err().map(|e| e.code).unwrap_or_else(|| "ok".into())
}

/// Hands the stick a job as a relay would, and returns its `done`: the result byte and the receipt.
fn deliver(stick: &Stick, job: &[u8]) -> (u8, Vec<u8>) {
    let name = [9u8, 8, 7, 6, 5, 4, 3, 2];
    let mut frames = stick.command(&format!("relay 03{}{}", hex(&name), hex(&(job.len() as u32).to_be_bytes())));
    loop {
        let mut next = String::new();
        for frame in frames.split_whitespace().map(unhex) {
            match frame[0] {
                4 => {
                    let at = u32::from_be_bytes(frame[9..13].try_into().unwrap()) as usize;
                    let n = u32::from_be_bytes(frame[13..17].try_into().unwrap()) as usize;
                    let piece = &job[at.min(job.len())..(at + n).min(job.len())];
                    next = stick.command(&format!("relay 05{}{}", hex(&frame[1..13]), hex(piece)));
                }
                6 => return (frame[9], frame[10..].to_vec()),
                other => panic!("the stick sent type {other}"),
            }
        }
        assert!(!next.is_empty(), "the stick stopped asking: {frames:?}");
        frames = next;
    }
}

#[test]
fn pairs_talks_and_queues_with_the_firmware() {
    let Ok(program) = std::env::var("ECP_STICK") else {
        eprintln!("ECP_STICK isn't set: not run");
        return;
    };
    let mut stick = Stick::start(&program);
    let id = stick.id.clone();
    let app = AppKey::new().unwrap();
    let mut soon = || true;

    // No code showing, a wrong code, the right one.
    assert_eq!(code(pair(&stick, &app, &id, "11112222", "ZigZag")), "pairing_closed");
    stick.command("code 11112222");
    assert_eq!(code(pair(&stick, &app, &id, "11112223", "ZigZag")), "bad_code");
    let stick_key = pair(&stick, &app, &id, &pairing_code("1111 2222").unwrap(), "ZigZag").unwrap();
    assert_eq!(device_id(&stick_key), id);
    // A key the stick never paired with gets nowhere.
    assert_eq!(code(Session::open(&stick, &AppKey::new().unwrap(), &id, &stick_key).map(|_| ())), "refused");

    let design: Vec<u8> = (0..150_000u32).map(|i| (i * 31 % 251) as u8).collect();
    {
        let mut s = Session::open(&stick, &app, &id, &stick_key).unwrap();
        let status = s.ask("status", json!({}), b"").unwrap();
        assert_eq!(status["cloud"]["state"], "off");
        assert!(status["max_file"].as_u64().unwrap() >= 1 << 20);

        let mut progress = Vec::new();
        assert_eq!(s.send("rose.pes", &design, &mut soon, &mut |n| progress.push(n)).unwrap(), "rose.pes");
        assert_eq!(progress.last(), Some(&design.len()));
        // The name is taken: the next one, never over the first.
        assert_eq!(s.send("rose.pes", b"#PES another", &mut soon, &mut |_| {}).unwrap(), "rose-2.pes");
        assert_eq!(code(s.send("run.exe", b"MZ", &mut soon, &mut |_| {})), "type_not_allowed");
        // What each file holds comes only when asked for.
        let held = s.ask("list", json!({"sha256": true}), b"").unwrap();
        assert!(held["files"].as_array().unwrap().iter().all(|f| f["sha256"].as_str().is_some_and(|d| d.len() == 64)));
        let files = s.ask("list", json!({}), b"").unwrap();
        assert!(files["files"].as_array().unwrap().iter().all(|f| f["sha256"].is_null()));
        let names: Vec<&str> = files["files"].as_array().unwrap().iter().map(|f| f["path"].as_str().unwrap()).collect();
        assert!(names.contains(&"rose.pes") && names.contains(&"rose-2.pes"), "{names:?}");
        assert_eq!(code(s.ask("delete", json!({"path": "rose-2.pes", "sha256": "0".repeat(64)}), b"")), "digest_mismatch");
        // Several at once, each only if it's still the size seen.
        assert_eq!(files["sized_delete"], true);
        s.send("gone.pes", b"#PES gone", &mut soon, &mut |_| {}).unwrap();
        assert_eq!(code(s.ask("delete", json!({"files": [{"path": "gone.pes", "size": 3}]}), b"")), "digest_mismatch");
        let both = s.ask("delete", json!({"files": [{"path": "gone.pes", "size": 9}, {"path": "never.pes", "size": 1}]}), b"").unwrap();
        assert_eq!(both["removed"], 2);

        // A busy drive is waited for, as long as the caller will.
        stick.command("drive busy");
        let mut tries = 0;
        let r = s.send("wait.pes", b"#PES", &mut || {
            tries += 1;
            if tries == 2 {
                stick.command("drive ready");
            }
            tries < 5
        }, &mut |_| {});
        assert_eq!((r.unwrap().as_str(), tries), ("wait.pes", 2));
        s.ask("cloud.link", json!({"relay": "https://relay.test/ecp", "token": "a-link-token"}), b"").unwrap();
    }
    assert_eq!(stick.file("rose.pes").as_deref(), Some(&design[..]));

    // Through a relay a request is at most 128 KiB: the same upload in more trips.
    stick.limit = Some(128 * 1024);
    {
        let mut s = Session::open(&stick, &app, &id, &stick_key).unwrap();
        let mut trips = 0;
        assert_eq!(s.send("far.pes", &design, &mut soon, &mut |_| trips += 1).unwrap(), "far.pes");
        assert!(trips >= 2);
    }
    assert_eq!(stick.file("far.pes").as_deref(), Some(&design[..]));

    // Designs left for the stick while it was off.
    stick.command("connected");
    stick.command("relay 12");
    let job = make_job(&app, &id, &stick_key, "queued.pes", &design, job_number(1_000, 0)).unwrap();
    let (result, receipt) = deliver(&stick, &job.bytes);
    assert_eq!(result, 0);
    let receipt = open_receipt(&job.key, &id, job.number, &receipt).unwrap();
    assert_eq!((receipt["ok"].as_bool(), receipt["path"].as_str()), (Some(true), Some("queued.pes")));
    assert_eq!(stick.file("queued.pes").as_deref(), Some(&design[..]));
    // The same job again changes nothing; an older number is refused, and so is a stranger's.
    let (_, again) = deliver(&stick, &job.bytes);
    assert_eq!(open_receipt(&job.key, &id, job.number, &again).unwrap()["path"], "queued.pes");
    let old = make_job(&app, &id, &stick_key, "old.pes", b"#PES", 999).unwrap();
    let (_, r) = deliver(&stick, &old.bytes);
    assert_eq!(open_receipt(&old.key, &id, 999, &r).unwrap()["error"], "replayed");
    let theirs = make_job(&AppKey::new().unwrap(), &id, &stick_key, "theirs.pes", b"#PES", 5_000).unwrap();
    assert_eq!(deliver(&stick, &theirs.bytes).0, 1);
    assert!(stick.file("old.pes").is_none() && stick.file("theirs.pes").is_none());
}
