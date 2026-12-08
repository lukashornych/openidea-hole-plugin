//! The plugin's model: what the user chooses for a start, and what Hole reports about running sandboxes
//! and their settings.

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::json::strict_string;

/// Everything the user chooses for one sandbox start: the values of the New Sandbox form and of a
/// favourite. The instance ID and the start mode (agent or debug shell) are chosen at start time.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SandboxConfig {
    /// Agent name, e.g. `claude`.
    pub agent: String,
    /// Profile name, empty when none is selected.
    pub profile: String,
    /// Project path exactly as typed; `.` means the IDE project root and stays `.` in the command.
    pub project_path: String,
    /// `--with-docker`: the Docker-in-Docker sidecar.
    pub with_docker: bool,
    /// `-u`: no egress filtering.
    pub unrestricted_network: bool,
    /// `--trust-project`.
    pub trust_project: bool,
    /// `-n`: log network access on exit.
    pub dump_network_access: bool,
    /// `-r`: rebuild images.
    pub rebuild: bool,
    /// `--update-agents`.
    pub update_agents: bool,
    /// Mount a read-only folder for pasted images. Not a Hole flag: the plugin adds a `--library`.
    pub image_paste: bool,
    /// `--library` rows in the order given.
    pub libraries: Vec<Library>,
    /// Free text passed to the agent after `--`, split like a shell command line.
    pub agent_args: String,
}

impl SandboxConfig {
    /// Agent selected in a fresh New Sandbox dialog.
    pub const DEFAULT_AGENT: &'static str = "claude";
    /// Project path of a fresh New Sandbox dialog: the IDE project root.
    pub const DEFAULT_PROJECT_PATH: &'static str = ".";

    /// Returns the agent positional of `hole start`: `agent` or `agent:profile`.
    pub fn agent_spec(&self) -> String {
        let agent = self.agent.trim();
        let profile = self.profile.trim();
        if profile.is_empty() {
            agent.to_owned()
        } else {
            format!("{agent}:{profile}")
        }
    }
}

impl fmt::Debug for SandboxConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // agent arguments may hold secrets (API keys); everything else is shown
        f.debug_struct("SandboxConfig")
            .field("agent", &self.agent)
            .field("profile", &self.profile)
            .field("project_path", &self.project_path)
            .field("with_docker", &self.with_docker)
            .field("unrestricted_network", &self.unrestricted_network)
            .field("trust_project", &self.trust_project)
            .field("dump_network_access", &self.dump_network_access)
            .field("rebuild", &self.rebuild)
            .field("update_agents", &self.update_agents)
            .field("image_paste", &self.image_paste)
            .field("libraries", &self.libraries)
            .field(
                "agent_args",
                &format_args!("[{} characters]", self.agent_args.chars().count()),
            )
            .finish()
    }
}

impl Default for SandboxConfig {
    /// The values a New Sandbox dialog opens with: `claude`, no profile, `.`, no options except image
    /// paste, no libraries and no agent arguments. A field missing in stored or sent JSON gets its value
    /// from here.
    fn default() -> Self {
        Self {
            agent: Self::DEFAULT_AGENT.to_owned(),
            profile: String::new(),
            project_path: Self::DEFAULT_PROJECT_PATH.to_owned(),
            with_docker: false,
            unrestricted_network: false,
            trust_project: false,
            dump_network_access: false,
            rebuild: false,
            update_agents: false,
            image_paste: true,
            libraries: Vec::new(),
            agent_args: String::new(),
        }
    }
}

/// One extra host directory mounted into the sandbox (`--library PATH[:rw]`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Library {
    /// Host path, passed to Hole verbatim (Hole expands `~` and resolves it).
    pub path: String,
    /// Appends `:rw`; otherwise Hole mounts the directory read-only.
    pub read_write: bool,
}

impl Library {
    pub fn new(path: &str, read_write: bool) -> Self {
        Self {
            path: path.to_owned(),
            read_write,
        }
    }

    /// The value of the `--library` argument: the trimmed path, with `:rw` when writable.
    pub fn to_argument(&self) -> String {
        if self.read_write {
            format!("{}:rw", self.path.trim())
        } else {
            self.path.trim().to_owned()
        }
    }

    /// A row without a path; such rows come from empty form rows and are left out of the command.
    pub fn is_blank(&self) -> bool {
        self.path.trim().is_empty()
    }
}

/// Lifecycle status of a sandbox as `hole list --json` reports it (`status`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InstanceStatus {
    /// The state file is written, the gateway and containers are starting.
    Starting,
    /// The agent container is up and the terminal is attached to it.
    Running,
    /// Teardown has begun.
    Stopping,
    /// A value this plugin version does not know (a newer Hole).
    Unknown,
}

impl InstanceStatus {
    /// Maps the JSON value. A missing value means `running`, as Hole reports instances started by an
    /// older Hole without a phase; an unrecognised value is [`Unknown`](Self::Unknown).
    pub fn from_json(value: Option<&str>) -> Self {
        match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
            None | Some("") | Some("running") => Self::Running,
            Some("starting") => Self::Starting,
            Some("stopping") => Self::Stopping,
            Some(_) => Self::Unknown,
        }
    }
}

/// Start flags of a running sandbox (`flags` of `hole list --json`); all off when Hole reports none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceFlags {
    pub debug: bool,
    pub rebuild: bool,
    pub unrestricted: bool,
    pub dump_network_access: bool,
    pub with_docker: bool,
}

/// Metadata of one running sandbox from `hole list --json`. Hole's merged settings snapshot is
/// deliberately not part of the JSON contract and therefore not part of this type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceInfo {
    /// 6-character instance ID.
    pub instance_id: String,
    /// `<project>-<id>`.
    pub instance_name: String,
    pub status: InstanceStatus,
    pub agent: String,
    /// Profile name, empty when none.
    pub profile: String,
    /// Absolute project path.
    pub project_path: String,
    /// Docker-safe project name.
    pub project_name: String,
    /// Start time as RFC 3339, `None` when Hole reported none or an invalid value. The page computes the
    /// uptime from it, so it can tick between polls.
    pub started_at: Option<String>,
    /// Uptime when Hole answered.
    pub uptime_seconds: i64,
    /// Docker-in-Docker sidecar enabled.
    pub docker: bool,
    pub networks: Vec<String>,
    /// Settings labels as in the `hole list` table, e.g. `global(~/.hole/settings.json)`, `project`.
    pub settings: Vec<String>,
    /// Absolute paths of the settings files used.
    pub settings_files: Vec<String>,
    pub flags: InstanceFlags,
    /// PID of the `hole start` process, 0 when unknown.
    pub pid: i64,
    /// Hole version that started the sandbox.
    pub version: String,
    /// Entries added with `hole modify` to the running sandbox (lost on a restart), 0 when Hole reported
    /// none.
    pub runtime_entry_count: i64,
}

impl InstanceInfo {
    /// The settings labels joined like the `hole list` table, e.g. `global(~/.hole/settings.json)+project`.
    pub fn settings_label(&self) -> String {
        self.settings.join("+")
    }
}

/// The settings `hole modify` can change in a running sandbox.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NetworkSetting {
    /// Egress allow list; Hole also lists the names the gateway blocked.
    #[serde(rename = "network.allow")]
    Allow,
    /// Domains resolved to the host gateway; no blocked list.
    #[serde(rename = "network.hostGatewayDomains")]
    HostGatewayDomains,
}

impl NetworkSetting {
    /// The setting as `hole modify` names it, e.g. `network.allow`.
    pub fn key(self) -> &'static str {
        match self {
            Self::Allow => "network.allow",
            Self::HostGatewayDomains => "network.hostGatewayDomains",
        }
    }

    /// Whether `hole modify … list-blocked` is supported for the setting.
    pub fn has_blocked(self) -> bool {
        self == Self::Allow
    }
}

/// One effective entry of a network setting as `hole modify … list --json` reports it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkEntry {
    /// Canonical entry, e.g. `*.example.com:443,80`.
    pub entry: String,
    /// `settings`, `agent:<name>` or `runtime` (added with `hole modify`).
    pub source: String,
}

impl NetworkEntry {
    /// Source of entries added with `hole modify`.
    pub const RUNTIME: &'static str = "runtime";

    pub fn new(entry: &str, source: &str) -> Self {
        Self {
            entry: entry.to_owned(),
            source: source.to_owned(),
        }
    }

    /// An entry added with `hole modify`: only those can be removed at runtime.
    pub fn is_runtime(&self) -> bool {
        self.source == Self::RUNTIME
    }
}

/// A name the sandbox's gateway refused, as `hole modify … list-blocked --json` reports it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockedName {
    pub name: String,
    /// How often it was refused.
    pub count: i64,
    /// First refusal as RFC 3339, `None` when Hole reported none or an invalid value.
    pub first_seen: Option<String>,
    /// Last refusal as RFC 3339, `None` when Hole reported none or an invalid value.
    pub last_seen: Option<String>,
}

/// The merged settings `hole settings resolve` printed for an agent spec and a project. Values are exactly
/// as written in the files (`$VAR`, `~` and relative paths unresolved, see [`crate::paths`]), and only
/// what the files say: the accessors apply Hole's defaults for missing keys. Every accessor skips values
/// of an unexpected type instead of failing, so a newer Hole cannot break a start.
///
/// The document can hold literal secrets (`environment`, agent `args`): never log it. Its `Debug` prints
/// no content.
#[derive(Clone, PartialEq)]
pub struct ResolvedSettings {
    root: Map<String, Value>,
}

/// One `libraries` entry of resolved settings as written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LibraryEntry {
    /// The key: the host path.
    pub host_path: String,
    /// The container path.
    pub mount_path: String,
    pub read_write: bool,
}

impl ResolvedSettings {
    pub fn new(root: Map<String, Value>) -> Self {
        Self { root }
    }

    /// `files.include`: raw host path → raw container path, from both the string and the
    /// `{path, docker}` form, in the order of the document.
    pub fn includes(&self) -> Vec<(String, String)> {
        mounts(object(object(Some(&self.root), "files"), "include"))
    }

    /// `libraries`: raw host path → raw container path, from both the string and the `{path, readwrite}`
    /// form, in the order of the document.
    pub fn libraries(&self) -> Vec<(String, String)> {
        mounts(object(Some(&self.root), "libraries"))
    }

    /// The `libraries` entries with their mode, in the order of the document.
    pub fn library_entries(&self) -> Vec<LibraryEntry> {
        let Some(libraries) = object(Some(&self.root), "libraries") else {
            return Vec::new();
        };
        libraries
            .iter()
            .filter_map(|(key, value)| {
                let (mount, read_write) = match value {
                    Value::Object(entry) => (
                        strict_string(entry.get("path"))?,
                        matches!(entry.get("readwrite"), Some(Value::Bool(true))),
                    ),
                    Value::String(path) => (path.as_str(), false),
                    _ => return None,
                };
                Some(LibraryEntry {
                    host_path: key.clone(),
                    mount_path: mount.to_owned(),
                    read_write,
                })
            })
            .collect()
    }

    /// `environment`: variable → raw value, in the order of the document.
    pub fn environment(&self) -> Vec<(String, String)> {
        object(Some(&self.root), "environment")
            .map(|environment| {
                environment
                    .iter()
                    .filter_map(|(name, value)| {
                        strict_string(Some(value)).map(|v| (name.clone(), v.to_owned()))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// `agents.<agent>.args`, empty when the key is missing.
    pub fn agent_args(&self, agent: &str) -> Vec<String> {
        strings(object(object(Some(&self.root), "agents"), agent), "args")
    }

    /// `container.docker`: whether the Docker-in-Docker sidecar runs without `--with-docker`; `false`
    /// when the key is missing.
    pub fn docker_by_default(&self) -> bool {
        matches!(
            object(Some(&self.root), "container").and_then(|c| c.get("docker")),
            Some(Value::Bool(true))
        )
    }

    /// `network.allow`, empty when the key is missing.
    pub fn network_allow(&self) -> Vec<String> {
        strings(object(Some(&self.root), "network"), "allow")
    }

    /// `network.hostGatewayDomains`, empty when the key is missing.
    pub fn network_host_gateway_domains(&self) -> Vec<String> {
        strings(object(Some(&self.root), "network"), "hostGatewayDomains")
    }
}

impl fmt::Debug for ResolvedSettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // the document may hold secrets
        write!(f, "ResolvedSettings[{} keys]", self.root.len())
    }
}

fn object<'a>(parent: Option<&'a Map<String, Value>>, key: &str) -> Option<&'a Map<String, Value>> {
    match parent?.get(key) {
        Some(Value::Object(object)) => Some(object),
        _ => None,
    }
}

fn mounts(mounts: Option<&Map<String, Value>>) -> Vec<(String, String)> {
    mounts
        .map(|mounts| {
            mounts
                .iter()
                .filter_map(|(key, value)| {
                    let path = match value {
                        Value::Object(entry) => strict_string(entry.get("path")),
                        other => strict_string(Some(other)),
                    }?;
                    Some((key.clone(), path.to_owned()))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn strings(parent: Option<&Map<String, Value>>, key: &str) -> Vec<String> {
    match parent.and_then(|p| p.get(key)) {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| strict_string(Some(item)).map(str::to_owned))
            .collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
        items
            .iter()
            .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
            .collect()
    }

    fn parse(json: &str) -> ResolvedSettings {
        ResolvedSettings::new(serde_json::from_str(json).unwrap())
    }

    #[test]
    fn defaults_match_a_fresh_dialog() {
        let defaults = SandboxConfig::default();
        assert_eq!(defaults.agent, "claude");
        assert_eq!(defaults.profile, "");
        assert_eq!(defaults.project_path, ".");
        assert!(!defaults.with_docker && !defaults.unrestricted_network && !defaults.trust_project);
        assert!(!defaults.dump_network_access && !defaults.rebuild && !defaults.update_agents);
        assert!(defaults.image_paste);
        assert!(defaults.libraries.is_empty());
        assert_eq!(defaults.agent_args, "");
    }

    #[test]
    fn missing_fields_of_sent_or_stored_json_get_the_defaults() {
        let config: SandboxConfig =
            serde_json::from_str(r#"{"agent": "codex", "libraries": [{"path": "/a"}]}"#).unwrap();
        assert_eq!(config.agent, "codex");
        assert_eq!(config.project_path, ".");
        assert!(config.image_paste);
        assert_eq!(config.libraries, vec![Library::new("/a", false)]);
        let round_trip: SandboxConfig =
            serde_json::from_str(&serde_json::to_string(&config).unwrap()).unwrap();
        assert_eq!(round_trip, config);
        assert!(
            serde_json::to_string(&config)
                .unwrap()
                .contains(r#""readWrite":false"#)
        );
    }

    #[test]
    fn debug_of_a_config_hides_the_agent_arguments() {
        let config = SandboxConfig {
            agent_args: "--api-key secret-value".into(),
            ..SandboxConfig::default()
        };
        let text = format!("{config:?}");
        assert!(
            !text.contains("secret-value") && text.contains("claude"),
            "{text}"
        );
    }

    #[test]
    fn agent_spec_and_library_argument() {
        assert_eq!(SandboxConfig::default().agent_spec(), "claude");
        let config = SandboxConfig {
            agent: " gemini ".into(),
            profile: "docker".into(),
            ..SandboxConfig::default()
        };
        assert_eq!(config.agent_spec(), "gemini:docker");
        assert_eq!(Library::new("/a", false).to_argument(), "/a");
        assert_eq!(Library::new("/a", true).to_argument(), "/a:rw");
        assert!(Library::new(" ", true).is_blank());
    }

    #[test]
    fn status_from_json() {
        assert_eq!(InstanceStatus::from_json(None), InstanceStatus::Running);
        assert_eq!(
            InstanceStatus::from_json(Some(" ")),
            InstanceStatus::Running
        );
        assert_eq!(
            InstanceStatus::from_json(Some("STARTING")),
            InstanceStatus::Starting
        );
        assert_eq!(
            InstanceStatus::from_json(Some("stopping")),
            InstanceStatus::Stopping
        );
        assert_eq!(
            InstanceStatus::from_json(Some("hibernating")),
            InstanceStatus::Unknown
        );
    }

    #[test]
    fn empty_resolved_document_gives_holes_defaults() {
        let settings = parse("{}");
        assert!(settings.includes().is_empty());
        assert!(settings.libraries().is_empty());
        assert!(settings.environment().is_empty());
        assert!(settings.agent_args("claude").is_empty());
        assert!(!settings.docker_by_default());
        assert!(settings.network_allow().is_empty());
        assert!(settings.network_host_gateway_domains().is_empty());
    }

    #[test]
    fn resolved_settings_read_both_mount_forms_and_the_other_keys() {
        let settings = parse(
            r#"{
              "$schema": "https://example.invalid/hole/settings.schema.json",
              "agents": {"claude": {"args": ["--model", "opus"]}},
              "container": {"docker": true},
              "environment": {"API_TOKEN": "$API_TOKEN", "CLAUDE_CONFIG_DIR": "~/.claude-work"},
              "files": {"include": {"~/.claude": "~/.claude", "~/.codex": {"path": "~/.codex", "docker": true}}},
              "libraries": {"../lib": "../lib", "/opt/shared": {"path": "/shared", "readwrite": true}},
              "network": {"allow": ["registry.example.com:443"], "hostGatewayDomains": ["host.example.test"]}
            }"#,
        );
        assert_eq!(
            settings.includes(),
            pairs(&[("~/.claude", "~/.claude"), ("~/.codex", "~/.codex")])
        );
        assert_eq!(
            settings.libraries(),
            pairs(&[("../lib", "../lib"), ("/opt/shared", "/shared")])
        );
        assert_eq!(
            settings.library_entries(),
            vec![
                LibraryEntry {
                    host_path: "../lib".into(),
                    mount_path: "../lib".into(),
                    read_write: false
                },
                LibraryEntry {
                    host_path: "/opt/shared".into(),
                    mount_path: "/shared".into(),
                    read_write: true
                },
            ]
        );
        assert_eq!(
            settings.environment()[1],
            ("CLAUDE_CONFIG_DIR".to_owned(), "~/.claude-work".to_owned())
        );
        assert_eq!(settings.agent_args("claude"), vec!["--model", "opus"]);
        assert!(settings.agent_args("codex").is_empty());
        assert!(settings.docker_by_default());
        assert_eq!(settings.network_allow(), vec!["registry.example.com:443"]);
        assert_eq!(
            settings.network_host_gateway_domains(),
            vec!["host.example.test"]
        );
    }

    #[test]
    fn resolved_values_of_an_unexpected_type_are_skipped() {
        let settings = parse(
            r#"{"files": {"include": {"~/a": 1, "~/b": {"docker": true}, "~/c": "~/c"}}, "libraries": [],
             "environment": {"A": 1, "B": "b"}, "agents": {"claude": {"args": "--model"}},
             "container": {"docker": "yes"}, "network": {"allow": ["a.example.com", 3]}}"#,
        );
        assert_eq!(settings.includes(), pairs(&[("~/c", "~/c")]));
        assert!(settings.libraries().is_empty());
        assert_eq!(settings.environment(), pairs(&[("B", "b")]));
        assert!(settings.agent_args("claude").is_empty());
        assert!(!settings.docker_by_default());
        assert_eq!(settings.network_allow(), vec!["a.example.com"]);
    }

    #[test]
    fn debug_of_resolved_settings_holds_no_content() {
        let text = format!(
            "{:?}",
            parse(r#"{"environment": {"API_TOKEN": "secret-value"}}"#)
        );
        assert!(
            !text.contains("secret-value") && !text.contains("API_TOKEN"),
            "{text}"
        );
    }
}
