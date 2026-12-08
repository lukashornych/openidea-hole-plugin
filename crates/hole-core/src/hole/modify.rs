//! `hole modify` (Hole 2.6.0): the network policy of one running sandbox — the effective entries, the
//! blocked names, adding and removing runtime entries.
//!
//! Every call names the sandbox by its absolute project directory and `--instance-id`, because without a
//! terminal Hole cannot ask which sandbox is meant. Each add or remove is applied by the gateway at once
//! (several values in one apply). Exit codes map to [`ModifyFailure`]: 2 invalid value or conflict, 3 not
//! running / starting / stopping / started by an older Hole, 4 the gateway did not apply the change (the
//! previous policy is still in force). Entries are domains, not secrets, so the commands may be logged.

use std::time::Duration;

use serde::Serialize;
use serde_json::{Map, Value};

use super::{Hole, command};
use crate::cli::CliRunner;
use crate::json::{date_time, number, string};
use crate::model::{BlockedName, NetworkEntry, NetworkSetting};

/// The output of `hole modify` is not a JSON object. Never quotes the output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModifyParseError;

impl ModifyParseError {
    pub const MESSAGE: &'static str = "Output of `hole modify` is not a JSON object.";
}

/// Parses the entries of `list --json` (`{"instanceId", "entries": [{"entry", "source"}]}`) in Hole's
/// order (base entries, then runtime ones). Unknown fields are ignored, items without an entry skipped.
pub fn parse_entries(json: &str) -> Result<Vec<NetworkEntry>, ModifyParseError> {
    Ok(items(json, "entries")?
        .into_iter()
        .filter_map(|item| {
            let entry = string(&item, "entry");
            (!entry.is_empty()).then(|| NetworkEntry {
                entry,
                source: string(&item, "source"),
            })
        })
        .collect())
}

/// Parses the names of `list-blocked --json` (`{"instanceId", "blocked": [{"name", "count", "firstSeen",
/// "lastSeen"}]}`, RFC 3339 times) in Hole's order (newest first). Items without a name are skipped.
pub fn parse_blocked(json: &str) -> Result<Vec<BlockedName>, ModifyParseError> {
    Ok(items(json, "blocked")?
        .into_iter()
        .filter_map(|item| {
            let name = string(&item, "name");
            (!name.is_empty()).then(|| BlockedName {
                name,
                count: number(&item, "count"),
                first_seen: date_time(&item, "firstSeen"),
                last_seen: date_time(&item, "lastSeen"),
            })
        })
        .collect())
}

fn items(json: &str, array: &str) -> Result<Vec<Map<String, Value>>, ModifyParseError> {
    let root: Value = serde_json::from_str(json).map_err(|_| ModifyParseError)?;
    let Value::Object(mut root) = root else {
        return Err(ModifyParseError);
    };
    Ok(match root.remove(array) {
        Some(Value::Array(items)) => items
            .into_iter()
            .filter_map(|item| match item {
                Value::Object(object) => Some(object),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    })
}

/// Why a `hole modify` call failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ModifyFailure {
    /// Exit 2: invalid value, a conflict, a base entry to remove, `network.allow` with `-u`.
    Invalid,
    /// Exit 3: the sandbox is not running, still starting or stopping.
    NotRunning,
    /// Exit 3 for a sandbox started by a Hole before `modify`: it must be restarted.
    OlderHole,
    /// Exit 4: the gateway did not apply the change; the previous policy is still in force.
    ApplyFailed,
    /// Anything else (usage error, timeout, Hole not runnable, unreadable output).
    Other,
}

impl ModifyFailure {
    /// Maps an exit code and Hole's message.
    pub fn of(exit_code: i32, message: &str) -> Self {
        match exit_code {
            2 => Self::Invalid,
            3 if message.contains("started by an older Hole") => Self::OlderHole,
            3 => Self::NotRunning,
            4 => Self::ApplyFailed,
            _ => Self::Other,
        }
    }
}

/// A failed `hole modify` call: the kind and Hole's message (or why Hole could not be asked).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ModifyError {
    pub failure: ModifyFailure,
    pub message: String,
}

impl ModifyError {
    fn other(message: impl Into<String>) -> Self {
        Self {
            failure: ModifyFailure::Other,
            message: message.into(),
        }
    }
}

impl<R: CliRunner + ?Sized> Hole<'_, R> {
    /// A gateway apply can take a few seconds; `list-blocked` reads the whole gateway log.
    pub const MODIFY_TIMEOUT: Duration = Duration::from_secs(30);

    /// The effective entries of a setting with their sources.
    pub fn modify_list(
        &self,
        project_directory: &str,
        instance_id: &str,
        setting: NetworkSetting,
    ) -> Result<Vec<NetworkEntry>, ModifyError> {
        let args = command::modify_list(project_directory, instance_id, setting)
            .map_err(|e| ModifyError::other(e.0))?;
        self.modify(args).and_then(|out| {
            parse_entries(&out).map_err(|_| ModifyError::other(ModifyParseError::MESSAGE))
        })
    }

    /// The names the gateway refused, newest first (only `network.allow` has them).
    pub fn modify_list_blocked(
        &self,
        project_directory: &str,
        instance_id: &str,
    ) -> Result<Vec<BlockedName>, ModifyError> {
        let args = command::modify_list_blocked(project_directory, instance_id)
            .map_err(|e| ModifyError::other(e.0))?;
        self.modify(args).and_then(|out| {
            parse_blocked(&out).map_err(|_| ModifyError::other(ModifyParseError::MESSAGE))
        })
    }

    /// Adds runtime entries in one gateway apply; entries that are already allowed change nothing.
    pub fn modify_add(
        &self,
        project_directory: &str,
        instance_id: &str,
        setting: NetworkSetting,
        values: &[String],
    ) -> Result<(), ModifyError> {
        let args = command::modify_add(project_directory, instance_id, setting, values)
            .map_err(|e| ModifyError::other(e.0))?;
        self.modify(args).map(|_| ())
    }

    /// Removes runtime entries in one gateway apply; entries from the settings or an agent cannot be
    /// removed (exit 2).
    pub fn modify_remove(
        &self,
        project_directory: &str,
        instance_id: &str,
        setting: NetworkSetting,
        values: &[String],
    ) -> Result<(), ModifyError> {
        let args = command::modify_remove(project_directory, instance_id, setting, values)
            .map_err(|e| ModifyError::other(e.0))?;
        self.modify(args).map(|_| ())
    }

    fn modify(&self, args: Vec<String>) -> Result<String, ModifyError> {
        let result = self
            .run(args, Self::MODIFY_TIMEOUT)
            .map_err(|e| ModifyError::other(e.to_string()))?;
        if result.is_success() {
            Ok(result.stdout)
        } else {
            let message = result.error_message();
            Err(ModifyError {
                failure: ModifyFailure::of(result.exit_code, &message),
                message,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{FakeHole, sample};

    #[test]
    fn entries_keep_holes_order_and_sources_and_ignore_unknown_fields() {
        let entries = parse_entries(&sample("hole-modify/list.json")).unwrap();
        assert_eq!(
            entries,
            vec![
                NetworkEntry::new("api.example.com:443", "settings"),
                NetworkEntry::new("registry.example.org:443,80", "agent:claude"),
                NetworkEntry::new("*.cdn.example.net:443", "runtime"),
            ],
            "the item without an entry is skipped"
        );
        assert!(!entries[0].is_runtime());
        assert!(entries[2].is_runtime());
    }

    #[test]
    fn blocked_names_with_times_and_tolerant_parsing() {
        let names = parse_blocked(&sample("hole-modify/list-blocked.json")).unwrap();
        assert_eq!(names.len(), 2);
        assert_eq!(
            names[0],
            BlockedName {
                name: "telemetry.example.com".into(),
                count: 12,
                first_seen: Some("2026-10-21T10:01:02+02:00".into()),
                last_seen: Some("2026-10-21T10:25:40+02:00".into()),
            }
        );
        assert_eq!(names[1].first_seen, None, "invalid time");
        assert_eq!(names[1].last_seen.as_deref(), Some("2026-10-21T08:00:00Z"));
    }

    #[test]
    fn missing_arrays_are_empty_and_invalid_documents_rejected() {
        assert_eq!(parse_entries(r#"{"instanceId": "k3x9a2"}"#), Ok(vec![]));
        assert_eq!(parse_blocked(r#"{"blocked": null}"#), Ok(vec![]));
        assert_eq!(parse_entries("[]"), Err(ModifyParseError));
        assert_eq!(parse_blocked("{not json"), Err(ModifyParseError));
    }

    #[test]
    fn exit_codes_are_mapped() {
        assert_eq!(ModifyFailure::of(2, "x"), ModifyFailure::Invalid);
        assert_eq!(ModifyFailure::of(3, "x"), ModifyFailure::NotRunning);
        assert_eq!(
            ModifyFailure::of(3, "sandbox k3x9a2 was started by an older Hole; restart it"),
            ModifyFailure::OlderHole
        );
        assert_eq!(ModifyFailure::of(4, "x"), ModifyFailure::ApplyFailed);
        assert_eq!(ModifyFailure::of(1, "x"), ModifyFailure::Other);
    }

    struct Fixture {
        hole: FakeHole,
        project: String,
    }

    impl Fixture {
        fn new() -> Self {
            let hole = FakeHole::install();
            let project = hole.root().dir("demo").display().to_string();
            hole.put_instance("k3x9a2", "running");
            hole.set_env(
                "FAKE_HOLE_MODIFY_BASE",
                "network.allow=api.example.com:443@settings;network.allow=registry.example.org:443,80@agent:claude;\
                 network.hostGatewayDomains=host.example.internal@settings",
            );
            Self { hole, project }
        }

        fn list(&self, setting: NetworkSetting) -> Result<Vec<NetworkEntry>, ModifyError> {
            Hole::new(&self.hole.runner()).modify_list(&self.project, "k3x9a2", setting)
        }

        fn add(&self, setting: NetworkSetting, values: &[&str]) -> Result<(), ModifyError> {
            let values: Vec<String> = values.iter().map(|v| (*v).to_owned()).collect();
            Hole::new(&self.hole.runner()).modify_add(&self.project, "k3x9a2", setting, &values)
        }

        fn remove(&self, values: &[&str]) -> Result<(), ModifyError> {
            let values: Vec<String> = values.iter().map(|v| (*v).to_owned()).collect();
            Hole::new(&self.hole.runner()).modify_remove(
                &self.project,
                "k3x9a2",
                NetworkSetting::Allow,
                &values,
            )
        }

        fn blocked(&self) -> Result<Vec<BlockedName>, ModifyError> {
            Hole::new(&self.hole.runner()).modify_list_blocked(&self.project, "k3x9a2")
        }
    }

    #[test]
    fn list_reports_entries_with_sources_per_setting() {
        let f = Fixture::new();
        assert_eq!(
            f.list(NetworkSetting::Allow).unwrap(),
            vec![
                NetworkEntry::new("api.example.com:443", "settings"),
                NetworkEntry::new("registry.example.org:443,80", "agent:claude"),
            ],
            "the fake adds an unknown field, which is ignored"
        );
        assert_eq!(
            f.list(NetworkSetting::HostGatewayDomains).unwrap(),
            vec![NetworkEntry::new("host.example.internal", "settings")]
        );
        assert_eq!(
            f.hole.calls()[0],
            format!(
                "modify {} network.allow list --instance-id k3x9a2 --json",
                f.project
            )
        );
    }

    #[test]
    fn several_values_are_added_in_one_call_and_only_runtime_entries_removed() {
        let f = Fixture::new();
        f.add(
            NetworkSetting::Allow,
            &["*.cdn.example.net:443", "db.example.com:5432"],
        )
        .unwrap();
        assert_eq!(
            f.hole
                .calls()
                .iter()
                .filter(|c| c.contains(" add "))
                .count(),
            1,
            "one gateway apply"
        );
        assert_eq!(
            f.list(NetworkSetting::Allow).unwrap(),
            vec![
                NetworkEntry::new("api.example.com:443", "settings"),
                NetworkEntry::new("registry.example.org:443,80", "agent:claude"),
                NetworkEntry::new("*.cdn.example.net:443", "runtime"),
                NetworkEntry::new("db.example.com:5432", "runtime"),
            ]
        );
        assert_eq!(
            Hole::new(&f.hole.runner()).list(Some("k3x9a2")).unwrap()[0].runtime_entry_count,
            2,
            "hole list reports the runtime entries"
        );

        let base = f.remove(&["api.example.com:443"]).unwrap_err();
        assert_eq!(base.failure, ModifyFailure::Invalid);
        assert!(
            base.message.contains("comes from the sandbox's settings"),
            "{}",
            base.message
        );

        f.remove(&["db.example.com:5432"]).unwrap();
        assert_eq!(f.list(NetworkSetting::Allow).unwrap().len(), 3);
    }

    #[test]
    fn blocked_names_disappear_once_allowed() {
        let f = Fixture::new();
        f.hole.set_env(
            "FAKE_HOLE_BLOCKED",
            "telemetry.example.com|4|2026-10-21T10:00:00Z|2026-10-21T10:05:00Z;\
             cdn.a.b.example.org|1|2026-10-21T09:00:00Z|2026-10-21T09:00:00Z",
        );
        let before = f.blocked().unwrap();
        let names: Vec<&str> = before.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, vec!["telemetry.example.com", "cdn.a.b.example.org"]);
        assert_eq!(before[0].count, 4);

        f.add(NetworkSetting::Allow, &["*.b.example.org:443,80"])
            .unwrap();
        let after: Vec<String> = f.blocked().unwrap().into_iter().map(|b| b.name).collect();
        assert_eq!(after, vec!["telemetry.example.com"]);
    }

    #[test]
    fn exit_codes_of_the_fake_are_mapped() {
        let f = Fixture::new();
        f.hole.set_env("FAKE_HOLE_MODIFY_EXIT", "4");
        f.hole.set_env(
            "FAKE_HOLE_MODIFY_MESSAGE",
            "the gateway did not apply the change (exit 1); the previous policy is still in force",
        );
        let apply = f
            .add(NetworkSetting::Allow, &["a.example.com"])
            .unwrap_err();
        assert_eq!(apply.failure, ModifyFailure::ApplyFailed);
        assert!(
            apply.message.starts_with("the gateway did not apply"),
            "{}",
            apply.message
        );

        f.hole.set_env("FAKE_HOLE_MODIFY_EXIT", "2");
        f.hole.set_env(
            "FAKE_HOLE_MODIFY_MESSAGE",
            "the change would make names resolve to the host",
        );
        assert_eq!(
            f.add(NetworkSetting::HostGatewayDomains, &["docker.io"])
                .unwrap_err()
                .failure,
            ModifyFailure::Invalid
        );

        f.hole.set_env("FAKE_HOLE_MODIFY_EXIT", "3");
        f.hole.set_env(
            "FAKE_HOLE_MODIFY_MESSAGE",
            "sandbox k3x9a2 was started by an older Hole; restart it to use modify",
        );
        assert_eq!(
            f.list(NetworkSetting::Allow).unwrap_err().failure,
            ModifyFailure::OlderHole
        );

        f.hole.set_env("FAKE_HOLE_MODIFY_EXIT", "1");
        assert_eq!(f.blocked().unwrap_err().failure, ModifyFailure::Other);
    }

    #[test]
    fn a_starting_or_missing_sandbox_is_reported_as_not_running() {
        let f = Fixture::new();
        f.hole.put_instance("k3x9a2", "starting");
        let starting = f.list(NetworkSetting::Allow).unwrap_err();
        assert_eq!(starting.failure, ModifyFailure::NotRunning);
        assert!(
            starting.message.contains("still starting"),
            "{}",
            starting.message
        );
        f.hole.remove_instance("k3x9a2");
        assert_eq!(
            f.list(NetworkSetting::Allow).unwrap_err().failure,
            ModifyFailure::NotRunning
        );
    }

    #[test]
    fn a_hole_before_modify_and_bad_arguments_fail_as_other() {
        let f = Fixture::new();
        f.hole.set_env("FAKE_HOLE_MODE", "old");
        assert_eq!(
            f.list(NetworkSetting::Allow).unwrap_err().failure,
            ModifyFailure::Other
        );
        assert_eq!(
            f.add(NetworkSetting::Allow, &[]).unwrap_err().failure,
            ModifyFailure::Other
        );
        let missing = Hole::new(&f.hole.runner_for("/nonexistent/hole"))
            .modify_list(&f.project, "k3x9a2", NetworkSetting::Allow)
            .unwrap_err();
        assert_eq!(missing.failure, ModifyFailure::Other);
    }
}
