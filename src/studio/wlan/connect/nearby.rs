//! Adding a stick on this network to the account with the eight digits it
//! shows, for a build with no encryption of its own (without
//! `connect-direct`: the app stores'). The digits unlock the stick the way
//! its own web page does; it asks ZigZag's server for a pairing code and
//! hands that back; and the code then goes to the server as if typed. So
//! the person has one code to enter, whichever ZigZag they have.
//!
//! The digits cross the network as they do from the stick's page: in the
//! clear, good for five minutes, and no use for pairing afterwards.
use super::*;
use zigzag_ecp::net;

/// The app's own way out (the system's curl), for requests to a stick.
pub(super) struct Out;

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

/// The account's code for the stick showing `digits`.
#[cfg_attr(feature = "connect-direct", allow(dead_code))]
pub(super) fn account_code(digits: &str) -> Result<String, String> {
    let found = net::discover(Duration::from_millis(1500));
    let open: Vec<String> = std::thread::scope(|s| {
        let asked: Vec<_> = found.iter().map(|a| s.spawn(move || net::describe(&Out, a).is_ok_and(|i| i.pairing_open))).collect();
        found.iter().zip(asked).filter_map(|(a, t)| t.join().unwrap_or(false).then(|| a.clone())).collect()
    });
    match open.as_slice() {
        [one] => ask(&Out, one, digits, Duration::from_secs(1)),
        [] => Err(none_open()),
        _ => Err(several_open()),
    }
}

pub(super) fn none_open() -> String {
    tr("No stick on this network is showing a code. Connect this computer to the same Wi-Fi as the stick.").into()
}

pub(super) fn several_open() -> String {
    tr("More than one stick is showing a code. Pair them one at a time.").into()
}

/// Has the stick at `address` fetch a code, and waits for it: a request to
/// the server from the stick, so a few seconds.
#[cfg_attr(feature = "connect-direct", allow(dead_code))]
fn ask(http: &dyn net::Http, address: &str, digits: &str, pause: Duration) -> Result<String, String> {
    let call = |method: &str, path: &str| {
        http.send(method, &format!("http://{address}{path}"), &[("X-ZigZag-Code", digits)], None, Duration::from_secs(10))
            .map_err(|_| String::from(tr("Couldn't reach the stick on this network.")))
    };
    match call("POST", "/api/cloud/link")?.0 {
        200 => {}
        401 => return Err(tr("That code isn't the one on the stick. Check it and try again.").into()),
        404 | 405 => return Err(tr("This stick needs newer firmware to pair with these digits. Enter the six characters it shows under “Add to ZigZag”.").into()),
        409 => return Err(tr("The stick can't be added now. It may be in an account already, updating, or have cloud access off.").into()),
        _ => return Err(bad_reply()),
    }
    for _ in 0..25 {
        let (status, body) = call("GET", "/api/status")?;
        let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
        if status == 401 {
            break;
        }
        // (Checked as if typed: it goes into a request to the server.)
        if let Some(code) = v["cloud"]["code"].as_str().and_then(pairing_code).filter(|c| c.len() == 6) {
            return Ok(code);
        }
        std::thread::sleep(pause);
    }
    Err(tr("The stick couldn't reach zigzag.diy. Check its Wi-Fi and try again.").into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// A stick that answers in turn, and what it was asked.
    struct Stick(RefCell<Vec<(u16, &'static str)>>, RefCell<Vec<String>>);
    impl net::Http for Stick {
        fn send(&self, method: &str, url: &str, headers: &[(&str, &str)], _: Option<&[u8]>, _: Duration) -> Result<(u16, Vec<u8>), String> {
            assert_eq!(headers, [("X-ZigZag-Code", "12345678")]);
            self.1.borrow_mut().push(format!("{method} {url}"));
            let mut next = self.0.borrow_mut();
            if next.is_empty() { return Err("gone".into()); }
            let (status, body) = next.remove(0);
            Ok((status, body.as_bytes().to_vec()))
        }
    }
    fn with(answers: &[(u16, &'static str)]) -> (Result<String, String>, Vec<String>) {
        let stick = Stick(RefCell::new(answers.to_vec()), RefCell::default());
        let r = ask(&stick, "10.0.0.2", "12345678", Duration::ZERO);
        (r, stick.1.into_inner())
    }

    #[test]
    fn the_digits_bring_back_the_accounts_code() {
        let (code, asked) = with(&[
            (200, r#"{"ok":true}"#),
            (200, r#"{"cloud":{"state":"connecting"}}"#),
            (200, r#"{"cloud":{"state":"pairing","code":"K7M4QX"}}"#),
        ]);
        assert_eq!(code.as_deref(), Ok("K7M4QX"));
        assert_eq!(asked, ["POST http://10.0.0.2/api/cloud/link", "GET http://10.0.0.2/api/status", "GET http://10.0.0.2/api/status"]);
    }

    #[test]
    fn a_refusal_stops_there() {
        for status in [401, 404, 409, 500] {
            let (code, asked) = with(&[(status, "{}")]);
            assert!(code.is_err() && asked.len() == 1, "{status}");
        }
        // Unlocked, then locked again or gone; or a code that isn't one.
        assert!(with(&[(200, "{}"), (401, "{}")]).0.is_err());
        assert!(with(&[(200, "{}")]).0.is_err());
        assert!(with(&[(200, "{}"), (200, r#"{"cloud":{"code":"../../x"}}"#)]).0.is_err());
    }
}
