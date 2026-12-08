//! Answers the requests of the pages. The runner is made by the caller per budget, so the tests run the
//! router against the fake `hole`; the component runs it on the host's process API.

use std::collections::BTreeMap;
use std::hash::BuildHasher;
use std::time::Duration;

use hole_core::HOLE_PROGRAM;
use hole_core::cli::CliRunner;
use hole_core::hole::Hole;
use hole_core::hole::instance_id;
use openidea_plugin::host;
use openidea_plugin::{LogLevel, NotificationLevel};

use crate::host_runner::{CALL_BUDGET, TASK_BUDGET};
use crate::protocol::{
    Empty, Incoming, Level, ListReply, PrepareStartReply, ProbeReply, Request, RequestMessage,
    error_reply, parse_incoming, reply,
};

/// The reply to a message of a page, or `None` when it is not a plugin request (or one without an id,
/// which cannot be answered). `runner(budget)` makes a runner for a call of that budget.
pub fn handle_message<R: CliRunner>(runner: impl Fn(Duration) -> R, text: &str) -> Option<String> {
    match parse_incoming(text) {
        Incoming::Ignored => None,
        Incoming::Malformed { id: None, .. } => {
            // the page cannot be answered without an id; its request times out. The parser's message can
            // quote agent arguments, so it is not logged.
            host::log(LogLevel::Warn, "A request without a string id was ignored");
            None
        }
        Incoming::Malformed {
            id: Some(id),
            error,
        } => Some(error_reply(&id, &error)),
        Incoming::Request(request) => Some(answer(runner, request)),
    }
}

fn answer<R: CliRunner>(runner: impl Fn(Duration) -> R, message: RequestMessage) -> String {
    let id = message.id;
    match message.request {
        Request::Probe => {
            let capability = Hole::new(&runner(CALL_BUDGET)).probe();
            if !capability.is_supported() {
                host::log(
                    LogLevel::Info,
                    &format!(
                        "Hole probe: {:?}: {}",
                        capability.status, capability.message
                    ),
                );
            }
            reply(&id, &ProbeReply { capability })
        }
        Request::List { instance_id } => {
            // the ID becomes a positional argument: never let it pass for an option
            if let Some(instance) = instance_id.as_deref().filter(|i| !instance_id::is_valid(i)) {
                return error_reply(&id, &format!("Invalid instance ID '{instance}'"));
            }
            match Hole::new(&runner(CALL_BUDGET)).list(instance_id.as_deref()) {
                Ok(instances) => reply(&id, &ListReply { instances }),
                Err(e) => {
                    // the error names the command and the exit code, never the environment
                    host::log(LogLevel::Warn, &e.to_string());
                    error_reply(&id, &e.to_string())
                }
            }
        }
        Request::PrepareStart {
            config,
            mode,
            restart,
        } => {
            // the probe and `settings resolve` together may take longer than a call
            let _task = host::begin_task(
                if restart {
                    "Restarting Hole sandbox"
                } else {
                    "Starting Hole sandbox"
                },
                false,
            );
            let root = host::invoking_project().and_then(|project| project.root().ok());
            let prepared = Hole::new(&runner(TASK_BUDGET)).prepare_start(
                &config,
                mode,
                restart,
                root.as_deref(),
                None,
                random_below,
            );
            match prepared {
                Ok(prepared) => reply(
                    &id,
                    &PrepareStartReply {
                        program: HOLE_PROGRAM.to_owned(),
                        env: BTreeMap::from([("TERM".to_owned(), "xterm-256color".to_owned())]),
                        prepared,
                    },
                ),
                Err(refusal) => {
                    // the body may quote a settings value: shown, never logged
                    host::log(
                        LogLevel::Info,
                        &format!("Sandbox not started: {}", refusal.reason),
                    );
                    host::notify(NotificationLevel::Error, &refusal.title, &refusal.body);
                    error_reply(&id, refusal.reason)
                }
            }
        }
        Request::Notify { level, title, body } => {
            let level = match level {
                Level::Info => NotificationLevel::Info,
                Level::Warning => NotificationLevel::Warning,
                Level::Error => NotificationLevel::Error,
            };
            host::notify(level, &title, &body);
            reply(&id, &Empty {})
        }
    }
}

/// A random number in `0..n` for instance IDs. `std` seeds `RandomState` from the system's randomness
/// (WASI `random` in the component) and gives every new one other keys; uniqueness is Hole's to check.
fn random_below(n: usize) -> usize {
    (std::collections::hash_map::RandomState::new().hash_one(0u8) % n as u64) as usize
}

#[cfg(test)]
mod tests {
    use super::*;
    use hole_core::testing::FakeHole;
    use openidea_plugin::mock::MockHost;
    use serde_json::Value;

    fn ask(hole: &FakeHole, message: &str) -> Value {
        let reply = handle_message(|_| hole.runner(), message).expect("a reply");
        serde_json::from_str(&reply).unwrap()
    }

    fn host() -> MockHost {
        let host = MockHost::install().with_capabilities(&["project.read"]);
        host.set_project_root(Some("/work/acme-cms"));
        host
    }

    #[test]
    fn probe_answers_with_the_capability() {
        let _host = host();
        let hole = FakeHole::install();
        hole.set_env("FAKE_HOLE_VERSION", "hole 2.8.0");
        let reply = ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "a", "type": "probe"}"#,
        );
        assert_eq!(reply["id"], "a");
        assert_eq!(reply["ok"], true);
        assert_eq!(reply["capability"]["status"], "supported");
        assert_eq!(reply["capability"]["version"], "2.8.0");

        hole.set_env("FAKE_HOLE_MODE", "old");
        hole.remove_env("FAKE_HOLE_VERSION");
        let old = ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "b", "type": "probe"}"#,
        );
        assert_eq!(old["capability"]["status"], "unsupported");
        assert_eq!(
            old["capability"]["message"],
            "This plugin needs Hole 2.6.0 or newer. Run `hole update`."
        );
    }

    #[test]
    fn list_answers_with_the_instances_or_holes_error() {
        let host = host();
        let hole = FakeHole::install();
        hole.put_instance("r8tq2c", "running");
        let reply = ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "1", "type": "list"}"#,
        );
        assert_eq!(reply["ok"], true);
        assert_eq!(reply["instances"][0]["instanceId"], "r8tq2c");
        assert_eq!(reply["instances"][0]["status"], "running");

        let filtered = ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "2", "type": "list", "instanceId": "zzzzzz"}"#,
        );
        assert_eq!(filtered["instances"], Value::Array(vec![]));

        hole.set_env("FAKE_HOLE_MODE", "fail");
        let failed = ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "3", "type": "list"}"#,
        );
        assert_eq!(failed["ok"], false);
        assert!(
            failed["error"]
                .as_str()
                .unwrap()
                .contains("neither docker nor podman"),
            "{failed}"
        );
        assert!(
            host.logs()
                .iter()
                .any(|(_, line)| line.contains("exit code: 1"))
        );
    }

    #[test]
    fn an_instance_id_that_could_pass_for_an_option_is_refused_before_hole_runs() {
        let _host = host();
        let hole = FakeHole::install();
        let reply = ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "1", "type": "list", "instanceId": "--help"}"#,
        );
        assert_eq!(reply["ok"], false);
        assert!(hole.calls().is_empty());
    }

    #[test]
    fn prepare_start_gives_the_terminal_program_in_a_task() {
        let host = host();
        let hole = FakeHole::install();
        let reply = ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "s", "type": "prepareStart",
                "config": {"agent": "codex", "agentArgs": "--full-auto"}, "mode": "agent"}"#,
        );
        assert_eq!(reply["ok"], true, "{reply}");
        assert_eq!(reply["program"], "hole");
        assert_eq!(reply["env"]["TERM"], "xterm-256color");
        assert_eq!(reply["projectDirectory"], "/work/acme-cms");
        let id = reply["instanceId"].as_str().unwrap();
        assert!(instance_id::is_valid(id), "{id}");
        assert_eq!(
            reply["args"],
            serde_json::json!([
                "start",
                "codex",
                ".",
                "--instance-id",
                id,
                "--",
                "--no-alt-screen",
                "--full-auto"
            ])
        );
        assert_eq!(host.tasks()[0].title, "Starting Hole sandbox");
        assert!(host.notifications().is_empty());
    }

    #[test]
    fn a_refused_start_is_notified_and_answered_with_an_error() {
        let host = host();
        let hole = FakeHole::install();
        hole.set_env("FAKE_HOLE_VERSION", "hole 2.8.0");
        hole.set_env("FAKE_HOLE_RESOLVE_EXIT", "1");
        hole.set_env(
            "FAKE_HOLE_RESOLVE_MESSAGE",
            "invalid settings: secret-value",
        );
        let reply = ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "s", "type": "prepareStart",
                "config": {}, "mode": "debug", "restart": true}"#,
        );
        assert_eq!(reply["ok"], false);
        let notification = &host.notifications()[0];
        assert_eq!(notification.title, "Hole sandbox not restarted");
        assert_eq!(
            notification.body,
            "Cannot restart 'claude' in 'acme-cms': invalid settings: secret-value"
        );
        assert!(
            host.logs()
                .iter()
                .all(|(_, line)| !line.contains("secret-value")),
            "Hole's message is never logged"
        );
        assert!(!reply.to_string().contains("secret-value"));
    }

    #[test]
    fn without_project_read_the_start_goes_on_without_resolving() {
        let host = MockHost::install().with_capabilities(&[]);
        host.set_project_root(Some("/work/acme-cms"));
        let hole = FakeHole::install();
        hole.set_env("FAKE_HOLE_VERSION", "hole 2.8.0");
        let reply = ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "s", "type": "prepareStart", "config": {}, "mode": "agent"}"#,
        );
        assert_eq!(reply["ok"], true, "{reply} {:?}", host.notifications());
        assert_eq!(reply["projectDirectory"], Value::Null);
        assert!(
            hole.calls()
                .iter()
                .all(|c| !c.starts_with("settings resolve"))
        );
    }

    #[test]
    fn notify_shows_the_pages_notification() {
        let host = host();
        let hole = FakeHole::install();
        let reply = ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "n", "type": "notify", "level": "warning",
                "title": "Hole sandbox not started", "body": "At most 8 sandboxes can run in one window."}"#,
        );
        assert_eq!(reply["ok"], true);
        assert_eq!(
            host.notifications()[0].body,
            "At most 8 sandboxes can run in one window."
        );
    }

    #[test]
    fn other_messages_get_no_reply_and_malformed_requests_an_error() {
        let host = host();
        let hole = FakeHole::install();
        assert_eq!(
            handle_message(|_| hole.runner(), r#"{"op": "pty-ack"}"#),
            None
        );
        assert_eq!(
            handle_message(
                |_| hole.runner(),
                r#"{"hole": 1, "kind": "request", "id": 5, "type": "prepareStart", "config": {"agentArgs": "--key secret-value"}}"#
            ),
            None
        );
        assert!(
            host.logs()
                .iter()
                .all(|(_, line)| !line.contains("secret-value"))
        );
        let reply = ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "9", "type": "unknown"}"#,
        );
        assert_eq!(reply["ok"], false);
        assert_eq!(reply["id"], "9");
        assert!(hole.calls().is_empty());
    }

    #[test]
    fn random_numbers_stay_below_the_bound() {
        assert!((0..100).all(|_| random_below(36) < 36));
    }
}
