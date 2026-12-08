//! Where on the host the agent of a sandbox keeps its sessions, by Hole's mount rules.

use std::collections::HashMap;

use serde::Serialize;

use super::{AgentFiles, AgentKind};
use crate::model::ResolvedSettings;
use crate::paths::{
    expand_container_value, is_within, join, normalize, resolve_container_path, resolve_host_path,
};

/// Where on the host the agent of a sandbox keeps its sessions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentHome {
    pub kind: AgentKind,
    /// The host folder that is the agent's sessions folder in the sandbox (`projects` or `sessions`).
    pub sessions: String,
    /// Codex's `session_index.jsonl` on the host, `None` for Claude or when no mount covers it.
    pub session_index: Option<String>,
}

impl AgentHome {
    /// Finds the host folder of the agent's sessions by Hole's mount rules (`internal/sandbox/mounts.go`):
    /// the agent's folder in the container is `~/.claude` / `~/.codex` unless `environment` sets
    /// `CLAUDE_CONFIG_DIR` / `CODEX_HOME` to a non-empty value (only an absolute result counts). Every
    /// `files.include` and `libraries` entry and the project mount whose container path is that folder, a
    /// parent of it or a folder below it that still covers the sessions is a candidate; the longest container
    /// path wins. A host path that does not exist (or the plugin may not see) mounts nothing.
    ///
    /// `environment` is what the plugin knows of the start's environment (its `HOME`): a value with another
    /// variable stays unexpanded and turns tracking off.
    pub fn find(
        settings: &ResolvedSettings,
        kind: AgentKind,
        project_directory: &str,
        home: &str,
        environment: &HashMap<String, String>,
        files: &impl AgentFiles,
    ) -> Option<Self> {
        let folder = agent_folder(settings, kind, project_directory, home, environment)?;
        let mounts = mounts(settings, project_directory, home, environment, files);
        let sessions = host_path(&mounts, &join(&folder, kind.sessions_folder()))?;
        let session_index = match kind {
            AgentKind::Codex => host_path(&mounts, &join(&folder, "session_index.jsonl")),
            AgentKind::Claude => None,
        };
        Some(Self {
            kind,
            sessions,
            session_index,
        })
    }
}

/// The agent's folder in the container.
fn agent_folder(
    settings: &ResolvedSettings,
    kind: AgentKind,
    project_directory: &str,
    home: &str,
    environment: &HashMap<String, String>,
) -> Option<String> {
    let value = settings
        .environment()
        .into_iter()
        .find(|(name, _)| name == kind.override_variable())
        .map(|(_, value)| value);
    match value.filter(|v| !v.is_empty()) {
        // empty counts as unset, like Hole's `sandboxClaudeConfigFile`
        None => Some(join(home, kind.folder_name())),
        Some(value) => {
            let expanded = expand_container_value(&value, home, environment);
            // an undefined variable or a relative path: Hole does not interpret it either
            if !expanded.starts_with('/') || expanded.contains('$') {
                return None;
            }
            resolve_container_path(&expanded, project_directory, home, environment)
        }
    }
}

struct Mount {
    container: String,
    host: String,
    /// The plugin cannot tell whether Hole mounts it.
    unknown: bool,
}

fn mounts(
    settings: &ResolvedSettings,
    project_directory: &str,
    home: &str,
    environment: &HashMap<String, String>,
    files: &impl AgentFiles,
) -> Vec<Mount> {
    let mut mounts = vec![Mount {
        container: normalize(project_directory),
        host: normalize(project_directory),
        unknown: false,
    }];
    // includes before libraries: Hole mounts the first entry of a target and skips a later one
    let entries = settings
        .includes()
        .into_iter()
        .map(|e| (e, false))
        .chain(settings.libraries().into_iter().map(|e| (e, true)));
    for ((raw_host, raw_container), library) in entries {
        let (Some(host), Some(container)) = (
            resolve_host_path(&raw_host, project_directory, home, environment),
            resolve_container_path(&raw_container, project_directory, home, environment),
        ) else {
            continue;
        };
        let unknown = files.is_unknown(&host);
        let mounted = match files.kind(&host) {
            Some(directory) => !library || directory,
            None => unknown,
        };
        if mounted && !mounts.iter().any(|m| m.container == container) {
            mounts.push(Mount {
                container,
                host,
                unknown,
            });
        }
    }
    mounts
}

/// The host path the mount in effect puts at a container path; `None` also when the mount in effect may be one
/// the plugin cannot see (it would offer another folder's sessions).
fn host_path(mounts: &[Mount], target: &str) -> Option<String> {
    let best = mounts
        .iter()
        .filter(|m| is_within(target, &m.container))
        .max_by_key(|m| crate::paths::component_count(&m.container))?;
    if best.unknown {
        return None;
    }
    let rest = target
        .strip_prefix(best.container.trim_end_matches('/'))
        .unwrap_or("");
    Some(normalize(&format!("{}{rest}", best.host)))
}
