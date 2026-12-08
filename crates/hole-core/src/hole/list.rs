//! `hole list --json --no-gc [id]`: the running sandboxes (schema in Hole's README, *Machine-readable
//! list*).

use std::time::Duration;

use serde_json::{Map, Value};

use super::{Hole, command};
use crate::cli::{CliError, CliRunner};
use crate::json::{boolean, date_time, number, string, strings};
use crate::model::{InstanceFlags, InstanceInfo, InstanceStatus};

/// Why the output of `hole list --json` could not be read. Never quotes the output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListParseError {
    InvalidJson,
    NotAnArray,
}

impl ListParseError {
    pub fn message(self) -> &'static str {
        match self {
            Self::InvalidJson => "Output of `hole list --json` is not valid JSON.",
            Self::NotAnArray => "Output of `hole list --json` is not a JSON array.",
        }
    }
}

/// Parses the JSON document. The top level must be an array of objects; fields are read leniently
/// (unknown fields ignored, missing or mistyped ones get empty defaults). An entry without an
/// `instanceId` is skipped, because it cannot be matched to a sandbox.
pub fn parse(json: &str) -> Result<Vec<InstanceInfo>, ListParseError> {
    let root: Value = serde_json::from_str(json).map_err(|_| ListParseError::InvalidJson)?;
    let Value::Array(items) = root else {
        return Err(ListParseError::NotAnArray);
    };
    Ok(items
        .iter()
        .filter_map(|item| item.as_object().and_then(parse_instance))
        .collect())
}

fn parse_instance(object: &Map<String, Value>) -> Option<InstanceInfo> {
    let instance_id = string(object, "instanceId");
    if instance_id.is_empty() {
        return None;
    }
    let status = object.get("status").map(|_| string(object, "status"));
    Some(InstanceInfo {
        instance_id,
        instance_name: string(object, "instanceName"),
        status: InstanceStatus::from_json(status.as_deref()),
        agent: string(object, "agent"),
        profile: string(object, "profile"),
        project_path: string(object, "projectPath"),
        project_name: string(object, "projectName"),
        started_at: date_time(object, "startedAt"),
        uptime_seconds: number(object, "uptimeSeconds"),
        docker: boolean(object, "docker"),
        networks: strings(object, "networks"),
        settings: strings(object, "settings"),
        settings_files: strings(object, "settingsFiles"),
        flags: match object.get("flags") {
            Some(Value::Object(flags)) => InstanceFlags {
                debug: boolean(flags, "debug"),
                rebuild: boolean(flags, "rebuild"),
                unrestricted: boolean(flags, "unrestricted"),
                dump_network_access: boolean(flags, "dumpNetworkAccess"),
                with_docker: boolean(flags, "withDocker"),
            },
            _ => InstanceFlags::default(),
        },
        pid: number(object, "pid"),
        version: string(object, "version"),
        runtime_entry_count: number(object, "runtimeEntryCount"),
    })
}

impl<R: CliRunner + ?Sized> Hole<'_, R> {
    /// `hole list` asks the container engine. With `--no-gc` it is quick, but a busy engine can be slow.
    pub const LIST_TIMEOUT: Duration = Duration::from_secs(30);

    /// The running sandboxes, filtered to one instance when `instance_id` is given (an unknown ID gives an
    /// empty list).
    ///
    /// Fails when Hole fails (non-zero exit, e.g. no container engine) or prints something that is not the
    /// expected JSON array.
    pub fn list(&self, instance_id: Option<&str>) -> Result<Vec<InstanceInfo>, CliError> {
        let result = self.run(command::list_json(instance_id), Self::LIST_TIMEOUT)?;
        if !result.is_success() {
            return Err(CliError::failed(&result, "`hole list --json` failed"));
        }
        parse(&result.stdout).map_err(|e| CliError::unreadable(&result, e.message()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::CliErrorKind;
    use crate::testing::{FakeHole, sample};

    #[test]
    fn parses_the_documented_schema() {
        let instances = parse(&sample("hole-list/full.json")).unwrap();
        assert_eq!(instances.len(), 2);

        let first = &instances[0];
        assert_eq!(first.instance_id, "r8tq2c");
        assert_eq!(first.instance_name, "acme-cms-r8tq2c");
        assert_eq!(first.status, InstanceStatus::Running);
        assert_eq!(first.agent, "claude");
        assert_eq!(first.profile, "research");
        assert_eq!(first.project_path, "/Users/dev/projects/acme-cms");
        assert_eq!(first.project_name, "acme-cms");
        assert_eq!(
            first.started_at.as_deref(),
            Some("2026-10-21T10:14:03+02:00")
        );
        assert_eq!(first.uptime_seconds, 754);
        assert!(!first.docker);
        assert_eq!(first.networks, vec!["hole-acme-cms-r8tq2c_sandbox"]);
        assert_eq!(
            first.settings,
            vec!["global(~/.hole/settings.json)", "project"]
        );
        assert_eq!(
            first.settings_label(),
            "global(~/.hole/settings.json)+project"
        );
        assert_eq!(
            first.settings_files,
            vec![
                "/Users/dev/.hole/settings.json",
                "/Users/dev/projects/acme-cms/.hole/settings.json"
            ]
        );
        assert_eq!(first.flags, InstanceFlags::default());
        assert_eq!(first.pid, 48211);
        assert_eq!(first.version, "2.3.0");

        let second = &instances[1];
        assert_eq!(second.instance_id, "7m2ahw");
        assert_eq!(second.status, InstanceStatus::Starting);
        assert_eq!(second.profile, "");
        assert!(second.docker);
        assert!(second.networks.is_empty());
        assert_eq!(
            second.flags,
            InstanceFlags {
                debug: true,
                rebuild: true,
                unrestricted: true,
                dump_network_access: true,
                with_docker: true
            }
        );
        // Go marshals time.Time with nanoseconds and Z
        assert_eq!(
            second.started_at.as_deref(),
            Some("2026-10-21T08:30:00.123456789Z")
        );
    }

    #[test]
    fn tolerates_older_partial_and_mistyped_entries() {
        let instances = parse(&sample("hole-list/older-and-partial.json")).unwrap();
        let ids: Vec<&str> = instances.iter().map(|i| i.instance_id.as_str()).collect();
        assert_eq!(ids, vec!["aaaaaa", "bbbbbb", "cccccc", "dddddd", "eeeeee"]);

        let older = &instances[0];
        assert_eq!(
            older.status,
            InstanceStatus::Running,
            "no status = an older Hole = running"
        );
        assert_eq!(older.agent, "gemini");
        assert_eq!(older.profile, "");
        assert_eq!(older.started_at, None);
        assert!(older.settings.is_empty());
        assert_eq!(older.flags, InstanceFlags::default());

        let mistyped = &instances[1];
        assert_eq!(mistyped.status, InstanceStatus::Stopping);
        assert_eq!(mistyped.started_at, None);
        assert_eq!(mistyped.pid, 0);
        assert!(mistyped.networks.is_empty());
        assert!(!mistyped.docker);

        assert_eq!(instances[2].status, InstanceStatus::Unknown);
        assert_eq!(instances[3].status, InstanceStatus::Starting);
        assert_eq!(instances[3].profile, "");
        assert_eq!(
            instances[4].status,
            InstanceStatus::Running,
            "status null = no phase = running"
        );
    }

    #[test]
    fn runtime_entry_count_defaults_to_zero() {
        let instances = parse(
            r#"[{"instanceId": "r8tq2c", "runtimeEntryCount": 3}, {"instanceId": "k3x9a2"},
                {"instanceId": "m4p7q1", "runtimeEntryCount": "x"}]"#,
        )
        .unwrap();
        assert_eq!(instances[0].runtime_entry_count, 3);
        assert_eq!(instances[1].runtime_entry_count, 0, "absent");
        assert_eq!(instances[2].runtime_entry_count, 0, "mistyped");
    }

    #[test]
    fn empty_array_and_invalid_documents() {
        assert!(parse("[]\n").unwrap().is_empty());
        assert!(parse("  [ ]  ").unwrap().is_empty());
        assert_eq!(parse("{}"), Err(ListParseError::NotAnArray));
        assert_eq!(
            parse("No sandboxes are running."),
            Err(ListParseError::InvalidJson)
        );
        assert_eq!(
            parse("[{\"instanceId\": "),
            Err(ListParseError::InvalidJson)
        );
        assert_eq!(parse(""), Err(ListParseError::InvalidJson));
    }

    #[test]
    fn lists_all_and_filters_by_id_against_the_fake_hole() {
        let hole = FakeHole::install();
        let runner = hole.runner();
        let client = Hole::new(&runner);
        assert!(client.list(None).unwrap().is_empty());

        hole.put_instance("aaaaaa", "starting");
        hole.put_instance("bbbbbb", "running");
        let mut all: Vec<String> = client
            .list(None)
            .unwrap()
            .into_iter()
            .map(|i| i.instance_id)
            .collect();
        all.sort();
        assert_eq!(all, vec!["aaaaaa", "bbbbbb"]);

        let one = client.list(Some("bbbbbb")).unwrap();
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].status, InstanceStatus::Running);
        assert!(
            client.list(Some("zzzzzz")).unwrap().is_empty(),
            "an unknown ID is not an error"
        );
        assert_eq!(
            hole.calls(),
            vec![
                "list --json --no-gc",
                "list --json --no-gc",
                "list --json --no-gc bbbbbb",
                "list --json --no-gc zzzzzz"
            ]
        );
    }

    #[test]
    fn hole_errors_name_the_command_and_exit_code() {
        let hole = FakeHole::install();
        hole.set_env("FAKE_HOLE_MODE", "fail");
        let e = Hole::new(&hole.runner()).list(None).unwrap_err();
        assert_eq!(e.kind, CliErrorKind::Failed);
        assert_eq!(e.exit_code, Some(1));
        assert_eq!(e.command, vec!["hole", "list", "--json", "--no-gc"]);
        let text = e.to_string();
        assert!(text.contains("neither docker nor podman"), "{text}");
        assert!(text.contains("exit code: 1"), "{text}");

        hole.set_env("FAKE_HOLE_MODE", "old");
        assert_eq!(
            Hole::new(&hole.runner()).list(None).unwrap_err().exit_code,
            Some(1)
        );
    }

    #[test]
    fn the_runners_environment_reaches_the_process() {
        // without the state directory variable the fake refuses to run
        let hole = FakeHole::install();
        hole.remove_env("FAKE_HOLE_STATE_DIR");
        assert_eq!(
            Hole::new(&hole.runner()).list(None).unwrap_err().kind,
            CliErrorKind::Failed
        );
    }
}
