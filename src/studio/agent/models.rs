//! The model and effort pickers use the installed agent's own choices.
//! These queries send no prompt and are independent of starting a turn.

use super::AgentKind;
use serde_json::{Value, json};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub struct ModelInfo {
    pub id: String,
    pub name: String,
    pub about: String,
    pub efforts: Vec<String>,
}

#[derive(Default)]
pub(super) struct Catalog {
    pub models: Vec<ModelInfo>,
    default_efforts: Vec<String>,
}

impl Catalog {
    pub fn efforts(&self, chosen: Option<&str>) -> &[String] {
        self.known_efforts(chosen).unwrap_or_default()
    }

    // An unknown model (for instance, a full name typed with /model)
    // isn't evidence that the person's existing effort is unsupported.
    pub fn known_efforts(&self, chosen: Option<&str>) -> Option<&[String]> {
        match chosen {
            None if self.default_efforts.is_empty() => None,
            None => Some(&self.default_efforts),
            Some(id) => self
                .models
                .iter()
                .find(|m| m.id.eq_ignore_ascii_case(id))
                .map(|m| m.efforts.as_slice()),
        }
    }

    pub fn codex(rows: &Value) -> Self {
        let mut list = Self::default();
        for row in rows.as_array().into_iter().flatten() {
            if row["hidden"] == true {
                continue;
            }
            let Some(id) = row["model"].as_str().or_else(|| row["id"].as_str()) else {
                continue;
            };
            let efforts: Vec<String> = row["supportedReasoningEfforts"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v["reasoningEffort"].as_str().map(String::from))
                .collect();
            if row["isDefault"] == true {
                list.default_efforts = efforts.clone();
            }
            list.add(id, row, efforts);
        }
        list
    }

    pub fn claude(rows: &Value) -> Self {
        let mut list = Self::default();
        for row in rows.as_array().into_iter().flatten() {
            let Some(id) = row["value"].as_str() else {
                continue;
            };
            let efforts = row["supportedEffortLevels"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(String::from))
                .collect();
            // ZigZag already supplies a localized Default row.
            if id == "default" {
                list.default_efforts = efforts;
            } else {
                list.add(id, row, efforts);
            }
        }
        list
    }

    fn add(&mut self, id: &str, row: &Value, efforts: Vec<String>) {
        if id.trim().is_empty() {
            return;
        }
        self.models.push(ModelInfo {
            id: id.into(),
            name: row["displayName"].as_str().unwrap_or(id).into(),
            about: row["description"].as_str().unwrap_or_default().into(),
            efforts,
        });
    }

    fn antigravity(lines: impl BufRead) -> Self {
        // 'agy models' prints a tab-separated ID and display name. IDs
        // can include an effort, so pass them back exactly as listed.
        let models = lines
            .lines()
            .map_while(Result::ok)
            .filter_map(|line| {
                let (id, name) = line.trim().split_once('\t')?;
                if id.is_empty() || id.contains(char::is_whitespace) || name.is_empty() {
                    return None;
                }
                Some(ModelInfo {
                    id: id.into(),
                    name: name.into(),
                    about: String::new(),
                    efforts: Vec::new(),
                })
            })
            .collect();
        Self {
            models,
            ..Default::default()
        }
    }
}

/// Codex's app-server returns the signed-in picker, including provider
/// filtering and supported efforts. The raw debug catalog can differ.
fn codex(mut input: impl Write, output: impl BufRead) -> io::Result<Catalog> {
    let init = json!({"id":1, "method":"initialize", "params":{"clientInfo":{
        "name":"zigzag", "title":"ZigZag", "version":env!("CARGO_PKG_VERSION")
    }}});
    writeln!(input, "{init}")?;
    let mut rows = Vec::new();
    let mut id = 1;
    for line in output.lines() {
        let msg: Value = serde_json::from_str(&line?)?;
        // Ignore status notifications while we wait for this reply.
        if msg["id"] != id {
            continue;
        }
        let result = &msg["result"];
        if !result.is_object() {
            break;
        }
        let mut params = json!({"includeHidden":false});
        if id == 1 {
            writeln!(input, "{}", json!({"method":"initialized","params":{}}))?;
        } else {
            let Some(page) = result["data"].as_array() else {
                break;
            };
            rows.extend_from_slice(page);
            let Some(cursor) = result["nextCursor"].as_str().filter(|s| !s.is_empty()) else {
                return Ok(Catalog::codex(&Value::Array(rows)));
            };
            params["cursor"] = cursor.into();
        }
        id += 1;
        writeln!(
            input,
            "{}",
            json!({"id":id,"method":"model/list","params":params})
        )?;
    }
    Ok(Catalog::default())
}

fn claude(mut input: impl Write, output: impl BufRead) -> io::Result<Catalog> {
    let init = json!({"type":"control_request", "request_id":"models", "request":{"subtype":"initialize"}});
    writeln!(input, "{init}")?;
    drop(input);
    for line in output.lines() {
        let msg: Value = serde_json::from_str(&line?)?;
        if msg["type"] == "control_response" && msg["response"]["request_id"] == "models" {
            return Ok(Catalog::claude(&msg["response"]["response"]["models"]));
        }
    }
    Ok(Catalog::default())
}

fn agy_efforts(help: &str) -> Vec<String> {
    // 'agy --help' prints the --effort values as (a|b|c).
    help.lines()
        .find_map(|s| s.split_once("--effort "))
        .and_then(|(_, s)| s.split_once('('))
        .and_then(|(_, s)| s.split_once(')'))
        .filter(|(levels, _)| levels.contains('|'))
        .map(|(levels, _)| {
            levels
                .split('|')
                .map(str::trim)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn lookup(kind: AgentKind, program: &Path, path: Option<&str>, dir: &Path) -> Catalog {
    ask(kind, super::startable(program), path, dir)
}

fn ask(kind: AgentKind, program: &Path, path: Option<&str>, dir: &Path) -> Catalog {
    if std::fs::create_dir_all(dir).is_err() {
        return Catalog::default();
    }
    let command = || {
        let mut cmd = Command::new(program);
        crate::no_console(&mut cmd);
        if let Some(p) = path {
            cmd.env("PATH", p);
        }
        cmd.current_dir(dir);
        cmd
    };
    match kind {
        AgentKind::Codex => query(
            command().args([
                "-c",
                "features.plugins=false",
                "-c",
                "features.apps=false",
                "app-server",
            ]),
            codex,
        ),
        AgentKind::Claude => query(
            command().args([
                "-p",
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--verbose",
                "--strict-mcp-config",
                "--tools",
                "",
                "--no-session-persistence",
                "--settings",
                r#"{"disableAllHooks":true}"#,
            ]),
            claude,
        ),
        AgentKind::Antigravity => {
            let mut list = query(command().arg("models"), |input, output| {
                drop(input);
                Ok(Catalog::antigravity(output))
            });
            if !list.models.is_empty() {
                list.default_efforts = help_efforts(command(), Duration::from_secs(2));
            }
            list
        }
    }
}

/// Help can go to either stream. Drain both through one pipe, within a
/// separate deadline so a stuck help command cannot lose the model list.
fn help_efforts(mut cmd: Command, timeout: Duration) -> Vec<String> {
    let Ok((reader, writer)) = io::pipe() else { return Vec::new() };
    let Ok(err) = writer.try_clone() else { return Vec::new() };
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let Ok(child) = cmd.arg("--help").stdin(Stdio::null()).stdout(writer).stderr(err).spawn() else {
        return Vec::new();
    };
    drop(cmd);
    collect(child, timeout, move || {
        let mut help = Vec::new();
        if reader.take(1024 * 1024).read_to_end(&mut help).is_err() {
            return Vec::new();
        }
        agy_efforts(&String::from_utf8_lossy(&help))
    })
}

/// Keep stdin open for interactive protocols until the last reply. A
/// stalled or incompatible tool mustn't leave a lookup running forever.
fn query(
    cmd: &mut Command,
    read: fn(ChildStdin, BufReader<ChildStdout>) -> io::Result<Catalog>,
) -> Catalog {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let Ok(mut child) = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return Catalog::default();
    };
    let input = child.stdin.take().unwrap();
    let output = BufReader::new(child.stdout.take().unwrap());
    collect(child, Duration::from_secs(12), move || read(input, output).unwrap_or_default())
}

fn collect<T: Default + Send + 'static>(
    mut child: std::process::Child,
    timeout: Duration,
    read: impl FnOnce() -> T + Send + 'static,
) -> T {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(read());
    });
    let result = rx.recv_timeout(timeout);
    if result.is_ok() {
        // Give it a moment to exit on EOF.
        for _ in 0..20 {
            if let Ok(Some(status)) = child.try_wait() {
                return if status.success() {
                    result.unwrap_or_default()
                } else {
                    T::default()
                };
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }
    super::end_run(&mut child);
    let _ = child.wait();
    result.unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_uses_picker_ids_efforts_and_pages_without_hidden_models() {
        let mut requests = vec![];
        let replies = r#"{"id":1,"result":{}}
{"method":"status/changed","params":{}}
{"id":2,"result":{"data":[{"model":"custom","displayName":"Custom","description":"New","supportedReasoningEfforts":[{"reasoningEffort":"deep"}]},{"model":"hidden","hidden":true}],"nextCursor":"more"}}
{"id":3,"result":{"data":[{"id":"provider-id","model":"recommended","isDefault":true,"supportedReasoningEfforts":[{"reasoningEffort":"light"}]}],"nextCursor":null}}"#;
        let c = codex(&mut requests, replies.as_bytes()).unwrap();
        assert_eq!(c.models.len(), 2);
        assert_eq!(c.models[0].name, "Custom");
        assert_eq!(c.models[0].about, "New");
        assert_eq!(c.models[1].id, "recommended");
        assert_eq!(c.efforts(None), ["light"]);
        assert_eq!(c.efforts(Some("custom")), ["deep"]);
        assert!(c.efforts(Some("hidden")).is_empty());
        let sent: Vec<Value> = std::str::from_utf8(&requests)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(sent.len(), 4);
        assert_eq!(sent[0]["method"], "initialize");
        assert_eq!(sent[1]["method"], "initialized");
        assert_eq!(sent[2]["method"], "model/list");
        assert_eq!(sent[2]["params"]["includeHidden"], false);
        assert_eq!(sent[3]["params"]["cursor"], "more");
    }

    #[test]
    fn claude_uses_the_tools_aliases_and_has_one_default() {
        let replies = r#"{"type":"system","subtype":"ui_invalidate"}
{"type":"control_response","response":{"request_id":"models","response":{"models":[{"value":"default","supportedEffortLevels":["small"]},{"value":"new-alias","resolvedModel":"changes","displayName":"New model","supportedEffortLevels":["large"]}]}}}"#;
        let mut requests = vec![];
        let c = claude(&mut requests, replies.as_bytes()).unwrap();
        assert_eq!(c.models.len(), 1);
        assert_eq!(c.models[0].id, "new-alias");
        assert_eq!(c.models[0].name, "New model");
        assert_eq!(c.efforts(Some("new-alias")), ["large"]);
        assert_eq!(c.efforts(None), ["small"]);
        let request: Value = serde_json::from_slice(&requests).unwrap();
        assert_eq!(request["request"]["subtype"], "initialize");
    }

    #[test]
    fn antigravity_keeps_the_exact_variant_id() {
        let c = Catalog::antigravity(
            "Fetching...\r\ncustom-fast\tCustom (Fast)\r\nplain\tPlain\n".as_bytes(),
        );
        assert_eq!(c.models.len(), 2);
        assert_eq!(c.models[0].id, "custom-fast");
        assert_eq!(c.models[0].name, "Custom (Fast)");
        assert_eq!(c.models[1].id, "plain");
        assert_eq!(
            agy_efforts("  --effort   Reasoning (short|long)\n"),
            ["short", "long"]
        );
        assert!(agy_efforts("other flags").is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn help_reads_stderr_and_times_out_independently() {
        let shell = |script: &str| {
            let mut cmd = Command::new("/bin/sh");
            cmd.args(["-c", script]);
            cmd
        };
        let help = shell("echo '--effort   Reasoning (short|long)' >&2");
        assert_eq!(help_efforts(help, Duration::from_secs(2)), ["short", "long"]);
        let before = std::time::Instant::now();
        let options = help_efforts(shell("exec sleep 8"), Duration::from_millis(100));
        assert!(options.is_empty());
        assert!(before.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn a_failed_lookup_supplies_no_invented_choices() {
        let error = br#"{"id":1,"error":{"code":-1}}"#;
        let c = codex(io::sink(), &error[..]).unwrap();
        assert!(c.models.is_empty() && c.efforts(None).is_empty());
        assert!(claude(io::sink(), io::empty()).unwrap().models.is_empty());
        assert!(Catalog::antigravity(io::empty()).models.is_empty());
    }

    /// The real programs, on your own sign-ins (it sends no prompts). By hand:
    /// `ZIGZAG_REAL_AGENTS=1 cargo test --features gui installed_agents_return -- --ignored --nocapture`
    #[test]
    #[ignore = "requires the three signed-in CLIs, sends no prompts"]
    fn installed_agents_return_their_models() {
        if std::env::var_os("ZIGZAG_REAL_AGENTS").is_none() {
            return;
        }
        for kind in AgentKind::ALL {
            let c = ask(kind, Path::new(kind.program()), None, &std::env::temp_dir());
            eprintln!(
                "{kind:?} returned {} models and {} default effort options",
                c.models.len(),
                c.efforts(None).len()
            );
            assert!(!c.models.is_empty(), "{kind:?}");
            assert!(!c.efforts(None).is_empty(), "{kind:?}");
        }
    }
}
