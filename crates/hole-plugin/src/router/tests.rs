use super::*;
use crate::{folders, sessions};
use hole_core::agent::{self, AgentKind};
use hole_core::hole::instance_id;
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
    assert_eq!(reply["env"], serde_json::json!({}));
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

/// Regression: a PTY program gets only the IDE's own environment, so a variable from the rc files that a
/// Hole setting references (`"PROJECT_PATH": "$PROJECT_PATH"`) reached the sandbox unexpanded.
#[test]
fn prepare_start_adds_the_login_shell_variables_the_pty_lacks() {
    let _host = host();
    let hole = FakeHole::install();
    hole.set_env("PROJECT_PATH", "/home/user/project");
    hole.set_env("LD_LIBRARY_PATH", "/opt/lib");
    let reply = ask(
        &hole,
        r#"{"hole": 1, "kind": "request", "id": "s", "type": "prepareStart",
            "config": {"agent": "claude"}, "mode": "agent",
            "inheritedEnv": ["PATH", "HOME", "FAKE_HOLE_STATE_DIR"]}"#,
    );
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(
        reply["shellEnv"],
        serde_json::json!({"PROJECT_PATH": "/home/user/project"})
    );
    assert_eq!(reply["env"], serde_json::json!({}));

    // a page that could not list its PTY's names adds nothing
    let without = ask(
        &hole,
        r#"{"hole": 1, "kind": "request", "id": "t", "type": "prepareStart",
            "config": {"agent": "claude"}, "mode": "agent"}"#,
    );
    assert_eq!(without["ok"], true, "{without}");
    assert_eq!(without["shellEnv"], serde_json::json!({}));
}

/// Regression: the IDE refuses a PTY variable its own environment has, and an IDE launched from a shell has
/// `TERM` (which its PTYs list), so the plugin's own `TERM` failed every start, the one without the
/// login-shell variables too.
#[test]
fn prepare_start_adds_no_variable_the_pty_already_has() {
    let _host = host();
    let hole = FakeHole::install();
    hole.set_env("TERM", "xterm-256color");
    hole.set_env("PROJECT_PATH", "/home/user/project");
    let reply = ask(
        &hole,
        r#"{"hole": 1, "kind": "request", "id": "s", "type": "prepareStart",
            "config": {"agent": "claude"}, "mode": "agent",
            "inheritedEnv": ["PATH", "HOME", "FAKE_HOLE_STATE_DIR", "TERM", "COLORTERM"]}"#,
    );
    assert_eq!(reply["ok"], true, "{reply}");
    let added: Vec<&String> = ["env", "shellEnv"]
        .iter()
        .flat_map(|key| reply[key].as_object().unwrap().keys())
        .collect();
    assert_eq!(added, vec!["PROJECT_PATH"]);
}

/// A fake Hole 2.8.0 whose settings mount `~/.claude`, and a Claude transcript of the project in the
/// mock's files; the session's ID.
fn tracked_claude(host: &MockHost, hole: &FakeHole) -> &'static str {
    let home = hole.root().path().display().to_string();
    hole.set_env("FAKE_HOLE_VERSION", "hole 2.8.0");
    let settings = hole.root().path().join("resolved.json");
    std::fs::write(
        &settings,
        r#"{"files": {"include": {"~/.claude": "~/.claude"}}}"#,
    )
    .unwrap();
    hole.set_env("FAKE_HOLE_RESOLVE_JSON", &settings.display().to_string());
    let id = "6f1c2d3e-4a5b-4c6d-8e7f-001122334455";
    host.add_external_file(
        &format!(
            "{home}/.claude/projects/{}/{id}.jsonl",
            agent::claude_folder_name(&project(hole))
        ),
        // the transcript is of this project
        &hole_core::testing::sample("agent-sessions/claude/normal.jsonl")
            .replace("/home/user/project", &project(hole)),
    );
    id
}

fn tracking_host(hole: &FakeHole) -> MockHost {
    let home = hole.root().path().display().to_string();
    let host = MockHost::install().with_capabilities(&[
        "project.read",
        "storage",
        &format!("fs.read:{home}/.claude"),
    ]);
    host.set_project_root(Some(&project(hole)));
    host
}

fn project(hole: &FakeHole) -> String {
    hole.root().dir("acme-cms").display().to_string()
}

const OFFER: &str = r#"{"hole": 1, "kind": "request", "id": "o", "type": "sessionOffer",
    "config": {"agent": "claude"}, "mode": "agent"}"#;

#[test]
fn a_start_asks_for_consent_then_offers_the_sessions() {
    let hole = FakeHole::install();
    let host = tracking_host(&hole);
    let id = tracked_claude(&host, &hole);
    let consent = ask(&hole, OFFER);
    assert_eq!(consent["state"], "consent", "{consent}");
    assert_eq!(
        consent["question"],
        "Track Claude Code sessions in Hole sandboxes?"
    );

    let stored = ask(
        &hole,
        r#"{"hole": 1, "kind": "request", "id": "c", "type": "setConsent", "agent": "claude", "track": true}"#,
    );
    assert_eq!(stored["ok"], true);
    let offer = ask(&hole, OFFER);
    assert_eq!(offer["state"], "offer", "{offer}");
    assert_eq!(offer["sessions"][0]["id"], id);
    assert_eq!(host.tasks()[0].title, "Listing agent sessions");

    let debug = ask(
        &hole,
        r#"{"hole": 1, "kind": "request", "id": "o", "type": "sessionOffer",
            "config": {"agent": "claude"}, "mode": "debug"}"#,
    );
    assert_eq!(debug["state"], "off");
    let other = ask(
        &hole,
        r#"{"hole": 1, "kind": "request", "id": "o", "type": "sessionOffer",
            "config": {"agent": "gemini"}, "mode": "agent"}"#,
    );
    assert_eq!(other["state"], "off");
}

#[test]
fn a_conflict_is_told_once_tracking_is_wanted() {
    let hole = FakeHole::install();
    let host = tracking_host(&hole);
    tracked_claude(&host, &hole);
    let conflict = r#"{"hole": 1, "kind": "request", "id": "o", "type": "sessionOffer",
        "config": {"agent": "claude", "agentArgs": "--continue"}, "mode": "agent"}"#;
    // the question comes first, as in the reference: the conflict is told once tracking is wanted
    assert_eq!(ask(&hole, conflict)["state"], "consent");
    sessions::set_consent(AgentKind::Claude, true).unwrap();
    assert_eq!(
        ask(&hole, conflict)["reason"],
        "the agent arguments contain --continue"
    );
}

#[test]
fn an_older_hole_shows_its_notice_until_dismissed() {
    let hole = FakeHole::install();
    let _host = tracking_host(&hole);
    let older = ask(&hole, OFFER);
    assert_eq!(
        (older["state"].as_str(), older["olderHole"].as_bool()),
        (Some("off"), Some(true))
    );
    ask(
        &hole,
        r#"{"hole": 1, "kind": "request", "id": "d", "type": "dismissOlderHole"}"#,
    );
    assert_eq!(ask(&hole, OFFER)["olderHole"], false);
    let recheck = ask(
        &hole,
        r#"{"hole": 1, "kind": "request", "id": "r", "type": "recheckHole"}"#,
    );
    assert_eq!(recheck["supported"], false);
    assert_eq!(recheck["text"], "Still Hole 2.6.0.");
}

#[test]
fn a_running_attempts_last_event_wins_and_cleanup_reads_it_before_removing() {
    let hole = FakeHole::install();
    let host = tracking_host(&hole);
    let id = tracked_claude(&host, &hole);
    sessions::set_consent(AgentKind::Claude, true).unwrap();
    let root = openidea_plugin::host::fs::plugin_dir().unwrap();
    host.add_external_file(
        &format!("{root}/session/abc123/events.jsonl"),
        &format!("{{\"session_id\":\"{id}\",\"source\":\"clear\"}}\n"),
    );
    let reply = ask(
        &hole,
        r#"{"hole": 1, "kind": "request", "id": "s", "type": "prepareStart",
            "config": {"agent": "claude"}, "mode": "agent", "restart": true,
            "tracking": {"policy": "continue", "exitedSession": "7a1c2d3e-4a5b-4c6d-8e7f-001122334455",
                         "runningInstance": "abc123"}}"#,
    );
    assert_eq!(reply["tracking"]["resumeId"], id, "{reply}");
    let cleaned = ask(
        &hole,
        r#"{"hole": 1, "kind": "request", "id": "c", "type": "cleanupFolders", "instanceId": "abc123", "agent": "claude"}"#,
    );
    assert_eq!(cleaned["lastSession"], id);
    let without = ask(
        &hole,
        r#"{"hole": 1, "kind": "request", "id": "c", "type": "cleanupFolders", "instanceId": "abc123"}"#,
    );
    assert_eq!(without["lastSession"], Value::Null);
}

#[test]
fn a_tracked_restart_continues_the_session_with_a_conversation() {
    let hole = FakeHole::install();
    let host = tracking_host(&hole);
    let id = tracked_claude(&host, &hole);
    sessions::set_consent(AgentKind::Claude, true).unwrap();
    let start = |exited: &str| {
        ask(
            &hole,
            &format!(
                r#"{{"hole": 1, "kind": "request", "id": "s", "type": "prepareStart",
                "config": {{"agent": "claude"}}, "mode": "agent", "restart": true,
                "tracking": {{"policy": "continue", "exitedSession": "{exited}"}}}}"#
            ),
        )
    };
    let reply = start(id);
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["tracking"]["resumeId"], id);
    let args: Vec<&str> = reply["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap())
        .collect();
    assert!(args.ends_with(&["--resume", id]), "{args:?}");
    // the mock's plugin directory cannot be created on this machine: the start only resumes
    assert_eq!(reply["tracking"]["hooked"], false);

    let unknown = start("7a1c2d3e-4a5b-4c6d-8e7f-001122334455");
    assert_eq!(unknown["tracking"]["resumeId"], Value::Null);

    host.set_setting("trackClaudeSessions", "\"off\"");
    let off = start(id);
    assert_eq!(off["tracking"], Value::Null);
    assert_eq!(off["trackingOff"], Value::Null);
}

#[test]
fn the_network_and_libraries_requests_run_in_tasks_and_validate_their_input() {
    let hole = FakeHole::install();
    let host = tracking_host(&hole);
    let dir = project(&hole);
    hole.put_instance("r8tq2c", "running");
    hole.set_env(
        "FAKE_HOLE_MODIFY_BASE",
        "network.allow=example.com:80,443@global",
    );
    let listed = ask(
        &hole,
        &format!(
            r#"{{"hole": 1, "kind": "request", "id": "m", "type": "modify", "operation": "list",
            "projectDirectory": "{dir}", "instanceId": "r8tq2c", "setting": "network.allow"}}"#
        ),
    );
    assert_eq!(listed["ok"], true, "{listed}");
    assert_eq!(listed["entries"][0]["entry"], "example.com:80,443");
    assert_eq!(host.tasks()[0].title, "Hole network");

    let files = ask(
        &hole,
        &format!(
            r#"{{"hole": 1, "kind": "request", "id": "l", "type": "libraryFiles", "projectDirectory": "{dir}"}}"#
        ),
    );
    assert_eq!(files["ok"], true, "{files}");
    assert_eq!(files["merged"], serde_json::json!([]));

    let refused = ask(
        &hole,
        &format!(
            r#"{{"hole": 1, "kind": "request", "id": "e", "type": "editLibrary", "scope": "project",
            "projectDirectory": "{dir}", "edit": "add", "hostPath": "~/lib", "mountPath": "relative"}}"#
        ),
    );
    assert_eq!(refused["ok"], false, "{refused}");

    let bad_key = ask(
        &hole,
        r#"{"hole": 1, "kind": "request", "id": "p", "type": "savePageState", "key": "../x", "value": 1}"#,
    );
    assert_eq!(bad_key["ok"], false);
    ask(
        &hole,
        r#"{"hole": 1, "kind": "request", "id": "p", "type": "savePageState", "key": "network/r8tq2c", "value": ["a"]}"#,
    );
    let memory = ask(
        &hole,
        r#"{"hole": 1, "kind": "request", "id": "p", "type": "pageState", "key": "network/r8tq2c"}"#,
    );
    assert_eq!(memory["state"], serde_json::json!(["a"]));

    // an ID that is not one is not kept for the close
    ask(
        &hole,
        r#"{"hole": 1, "kind": "request", "id": "o", "type": "offerRestartOnClose", "dialog": "network", "instanceId": "--all"}"#,
    );
    assert!(!host.storage().contains_key("close-offer/network"));
    let unknown = ask(
        &hole,
        r#"{"hole": 1, "kind": "request", "id": "o", "type": "offerRestartOnClose", "dialog": "other", "instanceId": "r8tq2c"}"#,
    );
    assert_eq!(unknown["ok"], false);
}

#[test]
fn an_oversized_image_is_refused_before_it_is_decoded_and_path_states_need_absolute_paths() {
    let hole = FakeHole::install();
    let host = tracking_host(&hole);
    let data = "A".repeat(folders::MAX_IMAGE / 3 * 4 + 8);
    let refused = ask(
        &hole,
        &format!(
            r#"{{"hole": 1, "kind": "request", "id": "i", "type": "pasteImage", "instanceId": "k3x9a2", "name": "a", "data": "{data}"}}"#
        ),
    );
    assert_eq!(refused["error"], "the image is larger than 10 MB");
    assert!(host.tasks().is_empty());
    let dir = project(&hole);
    host.add_file(&format!("{dir}/a.txt"), "x");
    let states = ask(
        &hole,
        &format!(
            r#"{{"hole": 1, "kind": "request", "id": "s", "type": "pathStates", "paths": ["{dir}/a.txt", "a.txt", "{dir}/none"]}}"#
        ),
    );
    assert_eq!(states["states"], serde_json::json!(["file", null, null]));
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
fn open_url_opens_only_web_links_in_the_browser() {
    let host = host();
    let hole = FakeHole::install();
    let reply = ask(
        &hole,
        r#"{"hole": 1, "kind": "request", "id": "1", "type": "openUrl", "url": "https://example.com/a?b=1"}"#,
    );
    assert_eq!(reply["ok"], true, "{reply}");
    for url in [
        "file:///etc/hosts",
        "javascript:alert(1)",
        "https://example.com/a b",
        r"https://example.com/\u001b]",
    ] {
        let refused = ask(
            &hole,
            &format!(
                r#"{{"hole": 1, "kind": "request", "id": "2", "type": "openUrl", "url": "{url}"}}"#
            ),
        );
        assert_eq!(refused["ok"], false, "{url}: {refused}");
    }
    let long = format!("https://example.com/{}", "a".repeat(2_048));
    let refused = ask(
        &hole,
        &format!(
            r#"{{"hole": 1, "kind": "request", "id": "3", "type": "openUrl", "url": "{long}"}}"#
        ),
    );
    assert_eq!(refused["ok"], false);
    assert_eq!(host.opened_urls(), vec!["https://example.com/a?b=1"]);
    assert!(host.notifications().is_empty());
}

#[test]
fn a_link_the_browser_does_not_take_is_copied_without_being_shown() {
    // the mock refuses an upper-case scheme the plugin accepts: the IDE failing to open the browser
    let url = "HTTPS://example.com/login?token=t0k3n";
    let request = format!(
        r#"{{"hole": 1, "kind": "request", "id": "1", "type": "openUrl", "url": "{url}"}}"#
    );
    let host = MockHost::install().with_capabilities(&["clipboard"]);
    let hole = FakeHole::install();
    assert_eq!(ask(&hole, &request)["ok"], true);
    assert_eq!(host.clipboard().as_deref(), Some(url));
    let notification = &host.notifications()[0];
    assert_eq!(notification.title, "Link not opened");
    assert!(!notification.body.contains("t0k3n"));

    let host = MockHost::install().with_capabilities(&[]);
    assert_eq!(ask(&hole, &request)["ok"], true);
    assert_eq!(host.clipboard(), None);
    assert!(!host.notifications()[0].body.contains("t0k3n"));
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

#[test]
fn send_note_passes_the_note_to_the_tool_window_without_quoting_it() {
    let host = MockHost::install().with_capabilities(&["storage"]);
    let hole = FakeHole::install();
    let request = |id: &str, instance: &str, note: &str| {
        serde_json::json!({
            "hole": 1, "kind": "request", "id": id, "type": "sendNote", "origin": "tw1", "instanceId": instance,
            "references": [{ "file": "/work/app/a.rs", "firstLine": 3, "lastLine": 4 }], "note": note,
        })
        .to_string()
    };
    let secret = "do-not-quote";
    let refused = [
        ask(&hole, &request("1", "BAD", secret)),
        ask(
            &hole,
            &request("2", "r8tq2c", &format!("{secret}{}", "x".repeat(8 * 1024))),
        ),
        ask(
            &hole,
            &request("3", "r8tq2c", secret).replace("\"firstLine\":3", "\"firstLine\":9"),
        ),
        ask(
            &hole,
            &request("4", "r8tq2c", secret)
                .replace("\"firstLine\":3", "\"firstLine\":\"do-not-quote\""),
        ),
        ask(
            &hole,
            &request("5", "r8tq2c", secret).replace("\"firstLine\":3", "\"firstLine\":0"),
        ),
        ask(
            &hole,
            &request("6", "r8tq2c", secret)
                .replace("/work/app/a.rs", &format!("/{}", "x".repeat(4096))),
        ),
        ask(
            &hole,
            &request("7", "r8tq2c", secret).replace("\"origin\":\"tw1\",", ""),
        ),
        // only one of the lines
        ask(
            &hole,
            &request("8", "r8tq2c", secret).replace(",\"lastLine\":4", ""),
        ),
        // no reference
        ask(
            &hole,
            &request("9", "r8tq2c", secret).replace(
                "[{\"file\":\"/work/app/a.rs\",\"firstLine\":3,\"lastLine\":4}]",
                "[]",
            ),
        ),
        // more paths than one note carries
        ask(
            &hole,
            &request("10", "r8tq2c", secret).replace(
                "[{\"file\":\"/work/app/a.rs\",\"firstLine\":3,\"lastLine\":4}]",
                &serde_json::to_string(&vec![
                    serde_json::json!({ "file": format!("/{}", "x".repeat(4000)) });
                    3
                ])
                .unwrap(),
            ),
        ),
    ];
    for reply in &refused {
        assert_eq!(reply["ok"], false, "{reply}");
        assert!(!reply.to_string().contains(secret), "{reply}");
    }
    assert!(host.view_messages().is_empty());
    assert!(!host.logs().iter().any(|(_, line)| line.contains(secret)));

    // the longest note: 8 Ki UTF-16 units, an astral character counts twice
    let longest = format!("😀{}", "x".repeat(8 * 1024 - 2));
    let reply = ask(&hole, &request("5", "r8tq2c", &longest));
    assert_eq!(reply["ok"], true, "{reply}");
    let (view, event) = host.view_messages().pop().expect("an event");
    assert_eq!(view, crate::VIEW);
    let event: Value = serde_json::from_str(&event).unwrap();
    assert_eq!(
        (
            event["type"].as_str(),
            event["instanceId"].as_str(),
            event["origin"].as_str()
        ),
        (Some("sendNote"), Some("r8tq2c"), Some("tw1"))
    );
    assert_eq!(event["note"], longest.as_str());
    assert_eq!(host.revealed_views(), vec![crate::VIEW.to_owned()]);

    // files and folders of the Project view: no lines
    let files = request("11", "r8tq2c", "").replace(
        "[{\"file\":\"/work/app/a.rs\",\"firstLine\":3,\"lastLine\":4}]",
        r#"[{"file":"/work/app/a.rs"},{"file":"/work/app/docs/"}]"#,
    );
    assert_eq!(ask(&hole, &files)["ok"], true);
    let (_, event) = host.view_messages().pop().expect("an event");
    let event: Value = serde_json::from_str(&event).unwrap();
    assert_eq!(
        event["references"],
        serde_json::json!([{ "file": "/work/app/a.rs" }, { "file": "/work/app/docs/" }])
    );
}
