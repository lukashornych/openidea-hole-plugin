//! Answers the requests of the pages. Generic over the [`CliRunner`], so the tests run it against the
//! fake `hole`; the component runs it on the host's process API.

use hole_core::cli::CliRunner;
use hole_core::hole::Hole;
use hole_core::hole::instance_id;
use openidea_plugin::LogLevel;
use openidea_plugin::host;

use crate::protocol::{
    Incoming, ListReply, ProbeReply, Request, RequestMessage, error_reply, parse_incoming, reply,
};

/// The reply to a message of a page, or `None` when it is not a plugin request (or one without an id,
/// which cannot be answered).
pub fn handle_message<R: CliRunner + ?Sized>(runner: &R, text: &str) -> Option<String> {
    match parse_incoming(text) {
        Incoming::Ignored => None,
        Incoming::Malformed { id: None, error } => {
            // the page cannot be answered without an id; it times out its request
            host::log(
                LogLevel::Warn,
                &format!("A request without a string id was ignored: {error}"),
            );
            None
        }
        Incoming::Malformed {
            id: Some(id),
            error,
        } => Some(error_reply(&id, &error)),
        Incoming::Request(request) => Some(answer(runner, request)),
    }
}

fn answer<R: CliRunner + ?Sized>(runner: &R, message: RequestMessage) -> String {
    let hole = Hole::new(runner);
    let id = message.id;
    match message.request {
        Request::Probe => {
            let capability = hole.probe();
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
            match hole.list(instance_id.as_deref()) {
                Ok(instances) => reply(&id, &ListReply { instances }),
                Err(e) => {
                    // the error names the command and the exit code, never the environment
                    host::log(LogLevel::Warn, &e.to_string());
                    error_reply(&id, &e.to_string())
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hole_core::testing::FakeHole;
    use openidea_plugin::mock::MockHost;
    use serde_json::Value;

    fn ask(hole: &FakeHole, message: &str) -> Value {
        let reply = handle_message(&hole.runner(), message).expect("a reply");
        serde_json::from_str(&reply).unwrap()
    }

    #[test]
    fn probe_answers_with_the_capability() {
        let _host = MockHost::install();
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
        let host = MockHost::install();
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
        let _host = MockHost::install();
        let hole = FakeHole::install();
        let reply = ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "1", "type": "list", "instanceId": "--help"}"#,
        );
        assert_eq!(reply["ok"], false);
        assert!(hole.calls().is_empty());
    }

    #[test]
    fn other_messages_get_no_reply_and_malformed_requests_an_error() {
        let _host = MockHost::install();
        let hole = FakeHole::install();
        assert_eq!(handle_message(&hole.runner(), r#"{"op": "pty-ack"}"#), None);
        assert_eq!(
            handle_message(
                &hole.runner(),
                r#"{"hole": 1, "kind": "request", "type": "probe"}"#
            ),
            None
        );
        let reply = ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "9", "type": "unknown"}"#,
        );
        assert_eq!(reply["ok"], false);
        assert_eq!(reply["id"], "9");
        assert!(hole.calls().is_empty());
    }
}
