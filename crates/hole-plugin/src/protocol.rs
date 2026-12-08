//! The messages between the pages and the code, mirrored in `web-src/src/protocol.ts`; both test suites
//! parse the fixtures in `tests/protocol/`, so the two definitions cannot drift.
//!
//! The page channel also carries the host's own protocols keyed by `op` (`pty-spawn`, `pty-data`, …), so
//! a plugin message never has an `op` key: it is `{"hole": 1, "kind": "request" | "reply" | "event",
//! "id"?, "type"?, …}`, and anything without `"hole": 1` is not the plugin's.

use std::collections::BTreeMap;

use hole_core::hole::command::StartMode;
use hole_core::hole::start::PreparedStart;
use hole_core::hole::version::HoleCapability;
use hole_core::model::{InstanceInfo, SandboxConfig};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The protocol version every plugin message carries as `hole`.
pub const VERSION: u64 = 1;

/// A request of a page: `{"hole": 1, "kind": "request", "id": "…", "type": "…", …}`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct RequestMessage {
    /// Correlates the reply with the request; chosen by the page.
    pub id: String,
    #[serde(flatten)]
    pub request: Request,
}

/// What a page asks the code for.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Request {
    /// Probe Hole with `hole version`. Reply: [`ProbeReply`].
    Probe,
    /// `hole list --json --no-gc [instanceId]`. Reply: [`ListReply`].
    #[serde(rename_all = "camelCase")]
    List {
        #[serde(default)]
        instance_id: Option<String>,
    },
    /// Probe Hole, resolve the settings and build `hole start` for the page to run in a terminal.
    /// Reply: [`PrepareStartReply`]. A failure is always shown to the user by the code (a notification);
    /// the error reply only tells the page that nothing may start.
    #[serde(rename_all = "camelCase")]
    PrepareStart {
        config: SandboxConfig,
        mode: StartMode,
        /// A restart of an existing tab (only the texts differ).
        #[serde(default)]
        restart: bool,
    },
    /// Show a notification in the window. Reply: no payload.
    Notify {
        level: Level,
        title: String,
        body: String,
    },
}

/// The level of a notification.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Level {
    Info,
    Warning,
    Error,
}

/// The reply to [`Request::Probe`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ProbeReply {
    pub capability: HoleCapability,
}

/// The reply to [`Request::List`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ListReply {
    pub instances: Vec<InstanceInfo>,
}

/// The reply to [`Request::PrepareStart`]: the program, arguments and added environment of the terminal.
#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrepareStartReply {
    pub program: String,
    /// Variables added to the terminal's environment (the PTY environment has no `TERM`).
    pub env: BTreeMap<String, String>,
    #[serde(flatten)]
    pub prepared: PreparedStart,
}

impl std::fmt::Debug for PrepareStartReply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // the arguments hold the agent arguments, which may hold secrets
        write!(f, "PrepareStartReply({:?})", self.prepared)
    }
}

/// A reply without a payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Empty {}

/// What a message of a page is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Incoming {
    /// A request the code answers.
    Request(RequestMessage),
    /// A plugin request the code cannot read: answered with an error when it carries an id.
    Malformed { id: Option<String>, error: String },
    /// Not a plugin request (a host protocol message, a reply, an event): ignored.
    Ignored,
}

/// Classifies a message a page sent.
pub fn parse_incoming(text: &str) -> Incoming {
    let Ok(Value::Object(message)) = serde_json::from_str::<Value>(text) else {
        return Incoming::Ignored;
    };
    if message.get("hole").and_then(Value::as_u64) != Some(VERSION)
        || message.get("kind").and_then(Value::as_str) != Some("request")
    {
        return Incoming::Ignored;
    }
    let id = message.get("id").and_then(Value::as_str).map(str::to_owned);
    match serde_json::from_value::<RequestMessage>(Value::Object(message)) {
        Ok(request) => Incoming::Request(request),
        // serde's message can quote a value of the request (agent arguments): it is never logged
        Err(e) => Incoming::Malformed {
            id,
            error: format!("Malformed request: {e}"),
        },
    }
}

/// A successful reply: `{"hole": 1, "kind": "reply", "id", "ok": true, …payload}`.
pub fn reply(id: &str, payload: &impl Serialize) -> String {
    let mut message = envelope(id, true);
    if let Ok(Value::Object(fields)) = serde_json::to_value(payload) {
        message.extend(fields);
    }
    Value::Object(message).to_string()
}

/// A failed reply: `{"hole": 1, "kind": "reply", "id", "ok": false, "error"}`.
pub fn error_reply(id: &str, error: &str) -> String {
    let mut message = envelope(id, false);
    message.insert("error".into(), Value::String(error.to_owned()));
    Value::Object(message).to_string()
}

fn envelope(id: &str, ok: bool) -> Map<String, Value> {
    let mut message = Map::new();
    message.insert("hole".into(), Value::from(VERSION));
    message.insert("kind".into(), Value::String("reply".into()));
    message.insert("id".into(), Value::String(id.to_owned()));
    message.insert("ok".into(), Value::Bool(ok));
    message
}

#[cfg(test)]
mod tests {
    use super::*;
    use hole_core::hole::version::{CapabilityStatus, HoleVersion};
    use hole_core::model::{InstanceFlags, InstanceStatus};
    use std::path::Path;

    fn fixture(name: &str) -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/protocol")
            .join(name);
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    fn json(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn request_fixtures_parse() {
        assert_eq!(
            parse_incoming(&fixture("probe-request.json")),
            Incoming::Request(RequestMessage {
                id: "1".into(),
                request: Request::Probe
            })
        );
        assert_eq!(
            parse_incoming(&fixture("list-request.json")),
            Incoming::Request(RequestMessage {
                id: "2".into(),
                request: Request::List { instance_id: None }
            })
        );
        assert_eq!(
            parse_incoming(
                r#"{"hole": 1, "kind": "request", "id": "3", "type": "list", "instanceId": "r8tq2c"}"#
            ),
            Incoming::Request(RequestMessage {
                id: "3".into(),
                request: Request::List {
                    instance_id: Some("r8tq2c".into())
                }
            })
        );
    }

    #[test]
    fn start_and_notify_fixtures_parse() {
        let Incoming::Request(RequestMessage {
            id,
            request:
                Request::PrepareStart {
                    config,
                    mode,
                    restart,
                },
        }) = parse_incoming(&fixture("prepare-start-request.json"))
        else {
            panic!("expected prepareStart");
        };
        assert_eq!(id, "3");
        assert_eq!((mode, restart), (StartMode::Agent, false));
        assert_eq!(config.agent_spec(), "claude:research");
        assert_eq!(config.libraries[0].to_argument(), "~/lib:rw");
        assert_eq!(config.agent_args, "--model opus");
        assert_eq!(
            parse_incoming(&fixture("notify-request.json")),
            Incoming::Request(RequestMessage {
                id: "4".into(),
                request: Request::Notify {
                    level: Level::Warning,
                    title: "Hole sandbox not started".into(),
                    body: "At most 8 sandboxes can run in one window.".into()
                }
            })
        );
        let args: Vec<String> = [
            "start",
            "claude:research",
            ".",
            "--library",
            "~/lib:rw",
            "--instance-id",
            "r8tq2c",
            "--",
            "--model",
            "opus",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
        assert_eq!(
            json(&reply(
                "3",
                &PrepareStartReply {
                    program: "hole".into(),
                    env: BTreeMap::from([("TERM".to_owned(), "xterm-256color".to_owned())]),
                    prepared: PreparedStart {
                        instance_id: "r8tq2c".into(),
                        args,
                        project_directory: Some("/home/user/demo".into()),
                    },
                }
            )),
            json(&fixture("prepare-start-reply.json"))
        );
    }

    #[test]
    fn reply_fixtures_are_what_the_code_sends() {
        assert_eq!(
            json(&reply(
                "1",
                &ProbeReply {
                    capability: HoleCapability::new(
                        CapabilityStatus::Supported,
                        "",
                        Some(HoleVersion::RESOLVE)
                    )
                }
            )),
            json(&fixture("probe-reply.json"))
        );
        let instance = InstanceInfo {
            instance_id: "r8tq2c".into(),
            instance_name: "demo-r8tq2c".into(),
            status: InstanceStatus::Running,
            agent: "claude".into(),
            profile: "research".into(),
            project_path: "/home/user/demo".into(),
            project_name: "demo".into(),
            started_at: Some("2026-10-21T10:14:03+02:00".into()),
            uptime_seconds: 754,
            docker: false,
            networks: vec!["hole-demo-r8tq2c_sandbox".into()],
            settings: vec!["global(~/.hole/settings.json)".into(), "project".into()],
            settings_files: vec!["/home/user/.hole/settings.json".into()],
            flags: InstanceFlags {
                debug: true,
                ..InstanceFlags::default()
            },
            pid: 48211,
            version: "2.8.0".into(),
            runtime_entry_count: 2,
        };
        assert_eq!(
            json(&reply(
                "2",
                &ListReply {
                    instances: vec![instance]
                }
            )),
            json(&fixture("list-reply.json"))
        );
        assert_eq!(
            json(&error_reply("2", "`hole list --json` failed")),
            json(&fixture("error-reply.json"))
        );
    }

    #[test]
    fn messages_that_are_not_plugin_requests_are_ignored() {
        for text in [
            "not json",
            "[]",
            r#"{"op": "pty-data", "data": "x"}"#,
            r#"{"hole": 2, "kind": "request", "id": "1", "type": "probe"}"#,
            r#"{"hole": 1, "kind": "reply", "id": "1", "ok": true}"#,
        ] {
            assert_eq!(parse_incoming(text), Incoming::Ignored, "{text}");
        }
    }

    #[test]
    fn unreadable_requests_are_malformed() {
        let Incoming::Malformed { id, error } =
            parse_incoming(r#"{"hole": 1, "kind": "request", "id": "7", "type": "nope"}"#)
        else {
            panic!("expected Malformed");
        };
        assert_eq!(id.as_deref(), Some("7"));
        assert!(error.starts_with("Malformed request"), "{error}");
        assert!(matches!(
            parse_incoming(r#"{"hole": 1, "kind": "request", "type": "probe"}"#),
            Incoming::Malformed { id: None, .. }
        ));
    }
}
