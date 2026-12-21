//! The simulator and these cases use process-wide Connect state and transport.
//! Run this test by itself with --ignored.
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

const BASE: &str = "https://mock.invalid";

#[derive(Default)]
struct MockRelay {
    lose_reply: bool,
    missing: bool,
    no_relay: bool,
    /// A server that's having trouble: every request, a 500.
    broken: std::sync::atomic::AtomicBool,
    /// The stick turned down what was left for it.
    rejects: std::sync::atomic::AtomicBool,
    listed: bool,
    posts: AtomicUsize,
    lists: AtomicUsize,
    links: AtomicUsize,
}

impl cloud::Transport for MockRelay {
    fn send(&self, req: &cloud::Request) -> Result<(u16, Vec<u8>), String> {
        let (status, reply) = match (req.method.as_str(), req.url.strip_prefix(BASE).unwrap()) {
            ("GET", "/ecp/v1/sticks") => {
                self.lists.fetch_add(1, SeqCst);
                if self.broken.load(SeqCst) {
                    (500, json!({"error":"internal"}))
                } else if self.no_relay {
                    (404, json!({"error":"not_found"}))
                } else if self.listed {
                    (
                        200,
                        json!({"sticks":[{"id":"desk","name":"Desk","online":false}]}),
                    )
                } else {
                    (200, json!({"sticks":[]}))
                }
            }
            ("POST", "/ecp/v1/links") => {
                self.links.fetch_add(1, SeqCst);
                (403, json!({"error":"refused"}))
            }
            ("POST", "/ecp/v1/sticks/desk/jobs") => {
                let n = self.posts.fetch_add(1, SeqCst);
                if self.lose_reply {
                    return Err("request received, response lost".into());
                }
                (200, json!({"id":format!("job{n}")}))
            }
            ("GET", path) if path.starts_with("/ecp/v1/sticks/desk/jobs/") => {
                if self.missing {
                    (404, json!({"error":"not_found"}))
                } else if self.rejects.load(SeqCst) {
                    (200, json!({"state":"rejected"}))
                } else {
                    (200, json!({"state":"held"}))
                }
            }
            ("DELETE", path) if path.starts_with("/ecp/v1/sticks/desk/jobs/") => (200, json!({})),
            _ => panic!("unexpected request to {}", req.url),
        };
        Ok((status, reply.to_string().into_bytes()))
    }
}

fn offline(mock: MockRelay) -> Arc<MockRelay> {
    let relay = Arc::new(mock);
    cloud::set_transport(relay.clone());
    let mut s = paired_with(&["desk"]);
    s.account.relay = Some((format!("{BASE}/ecp"), "test".into()));
    s.account.linked.insert("desk".into(), false);
    *state() = s;
    relay
}

fn nearby() {
    state().near.insert(
        "desk".into(),
        Near {
            info: info("desk"),
            address: "10.0.0.2".into(),
            paired: true,
        },
    );
}

#[test]
#[ignore = "uses process-wide pairing and transport, run in isolation"]
fn offline_delivery_and_account_changes() {
    let relay = offline(MockRelay {
        no_relay: true,
        ..Default::default()
    });
    for token in ["first", "renewal", "next"] {
        account(BASE, "a@example.com", token);
    }
    assert_eq!(relay.lists.load(SeqCst), 1);
    account(BASE, "b@example.com", "new");
    assert_eq!(relay.lists.load(SeqCst), 2);

    // A new pairing may link once. Listing it for another user never transfers it.
    offline(MockRelay {
        listed: true,
        ..Default::default()
    });
    nearby();
    account(BASE, "a@example.com", "first");
    let saved = state().store().unwrap().to_json();
    let relay = offline(MockRelay::default());
    state().store = Store::from_json(&saved);
    nearby();
    account(BASE, "b@example.com", "second");
    assert_eq!(relay.links.load(SeqCst), 0);
    assert_eq!(link_of("desk"), Link::Apart);
    relink("desk").unwrap();
    account(BASE, "b@example.com", "second");
    assert_eq!(relay.links.load(SeqCst), 1);
    assert_eq!(link_of("desk"), Link::Failed);

    let login = Login {
        base: BASE.into(),
        device: "test".into(),
    };
    let send = |r: &mut Report, ext: &str| {
        r.send(&login, "desk", "Rose", ext, b"file", &SendStop::default())
    };
    let relay = offline(MockRelay {
        lose_reply: true,
        ..Default::default()
    });
    let mut batch = Batch::default();
    for _ in 0..2 {
        assert!(send(batch.entry(0), "pes").is_err());
        assert!(batch.checking());
    }
    assert_eq!(relay.posts.load(SeqCst), 1);
    let saved = state().store().unwrap().to_json();
    state().store = Store::from_json(&saved);
    assert_eq!(jobs(&mut state(), "desk")[0]["state"], "unconfirmed");

    let relay = offline(MockRelay {
        missing: true,
        ..Default::default()
    });
    assert!(send(&mut Report::default(), "pes").is_err());
    assert_eq!(relay.posts.load(SeqCst), 1);
    assert_eq!(jobs(&mut state(), "desk")[0]["state"], "unconfirmed");

    let relay = offline(MockRelay::default());
    let mut exp = Report::default();
    exp.beside(vec![("inf", b"colors".to_vec())]);
    assert!(send(&mut exp, "exp").unwrap_err().contains("EXP"));
    assert_eq!(relay.posts.load(SeqCst), 0);

    // Multi-file preflight uses the paired route. A held job reserves its
    // name and allows the next one through, without a legacy session.
    let mut session = SendSession::new(&login, "desk");
    let stop = SendStop::default();
    let mut batch = Batch::default();
    assert!(!session.supports_batch(&stop));
    for i in 0..2 {
        assert!(
            batch
                .entry(i)
                .send_in(&mut session, "Rose", "pes", b"file", &stop, || {})
                .is_err()
        );
        assert!(!batch.waiting_for_stick(i, 1));
    }
    assert!(batch.checking());
    assert_eq!(relay.posts.load(SeqCst), 2);
    let history = jobs(&mut state(), "desk");
    assert_eq!(history[0]["path"], "Rose-2.pes");
    assert_eq!(history[1]["path"], "Rose.pes");

    // Trouble at the server takes nothing away: the stick is still the
    // account's, and what's sent still waits for it.
    let relay = offline(MockRelay { listed: true, ..Default::default() });
    account(BASE, "a@example.com", "first");
    assert_eq!(link_of("desk"), Link::Linked(false));
    relay.broken.store(true, SeqCst);
    account(BASE, "a@example.com", "first");
    assert_eq!(link_of("desk"), Link::Linked(false));
    // (And isn't asked again at once.)
    let asked = relay.lists.load(SeqCst);
    account(BASE, "a@example.com", "first");
    assert_eq!(relay.lists.load(SeqCst), asked);

    // A name that's on the stick, as it was last seen, isn't used again
    // while it's off, through a restart too.
    note_names("desk", &json!({"files":[{"path":"/ROSE.pes"},{"path":"Rose-2.pes"}]}));
    let saved = state().store().unwrap().to_json();
    state().store = Store::from_json(&saved);
    assert!(send(&mut Report::default(), "pes").is_err());
    assert_eq!(jobs(&mut state(), "desk")[0]["path"], "Rose-3.pes");

    // What it then turns down is kept and said, until it's dismissed.
    assert!(refusals("desk").is_empty());
    relay.rejects.store(true, SeqCst);
    let through = net::Relay { http: &Out, base: format!("{BASE}/ecp"), token: "test".into() };
    collect(&through, "desk", None);
    let saved = state().store().unwrap().to_json();
    state().store = Store::from_json(&saved);
    let told = refusals("desk");
    assert_eq!(told.len(), 1);
    assert_eq!((told[0].1.as_str(), told[0].2.as_str()), ("Rose-3.pes", "rejected"));
    dismiss_refusals("desk");
    assert!(refusals("desk").is_empty());
    assert_eq!(jobs(&mut state(), "desk")[0]["state"], "failed", "still in the history");
}
