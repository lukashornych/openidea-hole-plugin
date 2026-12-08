//! Agent sessions: where Claude Code and Codex keep their sessions on the host (by Hole's mount rules), the
//! sessions of a project, the arguments that install the session hook and resume a session, and which
//! session a restart continues.
//!
//! The agents' files are undocumented formats written by programs inside the sandbox: every read is lenient,
//! and their content (prompts, titles) is never logged. Files are read through [`AgentFiles`], so the component
//! reads them through the host and the tests from memory.

use std::collections::HashMap;

use serde::Serialize;
use serde_json::{Map, Value};

use crate::hole::command::{SESSION_HOOK_COMMAND, SESSION_MOUNT};
use crate::model::ResolvedSettings;
use crate::paths::{
    expand_container_value, is_within, join, normalize, resolve_container_path, resolve_host_path,
};

/// The agents whose sessions the plugin tracks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AgentKind {
    /// Claude Code: transcripts under `<folder>/projects/<encoded cwd>/<id>.jsonl`.
    Claude,
    /// Codex: rollouts under `<folder>/sessions/YYYY/MM/DD/`, names in `<folder>/session_index.jsonl`.
    Codex,
}

/// The file in the session hook folder that Claude reads with `--settings`.
pub const CLAUDE_SETTINGS_FILE: &str = "claude-settings.json";
/// The file the hook appends to.
pub const EVENTS_FILE: &str = "events.jsonl";

impl AgentKind {
    /// The kind of an agent spec (`agent` or `agent:profile`), `None` for an agent whose sessions are not
    /// tracked.
    pub fn of(agent_spec: &str) -> Option<Self> {
        match agent_spec
            .trim()
            .split(':')
            .next()?
            .to_ascii_lowercase()
            .as_str()
        {
            "claude" => Some(Self::Claude),
            "codex" => Some(Self::Codex),
            _ => None,
        }
    }

    /// The agent name as Hole knows it, also the key of `agents.<name>` in the settings.
    pub fn agent(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
        }
    }

    /// The name shown to the user.
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
        }
    }

    fn folder_name(self) -> &'static str {
        match self {
            Self::Claude => ".claude",
            Self::Codex => ".codex",
        }
    }

    fn override_variable(self) -> &'static str {
        match self {
            Self::Claude => "CLAUDE_CONFIG_DIR",
            Self::Codex => "CODEX_HOME",
        }
    }

    fn sessions_folder(self) -> &'static str {
        match self {
            Self::Claude => "projects",
            Self::Codex => "sessions",
        }
    }

    /// Whether a value can be a session ID of this agent: both use UUIDs. The hook's events file is writable
    /// by the sandbox, so nothing else reaches the agent's arguments.
    pub fn is_session_id(self, value: &str) -> bool {
        let groups: Vec<&str> = value.split('-').collect();
        groups.len() == 5
            && groups
                .iter()
                .zip([8, 4, 4, 4, 12])
                .all(|(g, len)| g.len() == len && g.bytes().all(|c| c.is_ascii_hexdigit()))
    }

    /// The agent arguments that install the `SessionStart` hook: Claude reads a settings layer from the
    /// session folder (`--settings` adds to the user's settings), Codex gets the hook as a config override,
    /// which it asks the user to trust once.
    pub fn hook_arguments(self) -> Vec<String> {
        match self {
            Self::Claude => vec![
                "--settings".into(),
                format!("{SESSION_MOUNT}/{CLAUDE_SETTINGS_FILE}"),
            ],
            Self::Codex => vec![
                "-c".into(),
                format!(
                    "hooks.SessionStart=[{{hooks=[{{type=\"command\",command=\"{SESSION_HOOK_COMMAND}\"}}]}}]"
                ),
            ],
        }
    }

    /// The agent arguments that resume a session; `None` for a value that is not a session ID.
    pub fn resume_arguments(self, session_id: &str) -> Option<Vec<String>> {
        if !self.is_session_id(session_id) {
            return None;
        }
        Some(match self {
            Self::Claude => vec!["--resume".into(), session_id.into()],
            Self::Codex => vec!["resume".into(), session_id.into()],
        })
    }
}

/// The content of [`CLAUDE_SETTINGS_FILE`]: the hook and nothing else, because a scalar key there would win
/// over the user's own settings.
pub fn claude_settings() -> String {
    let command = SESSION_HOOK_COMMAND
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    format!(
        "{{\"hooks\":{{\"SessionStart\":[{{\"hooks\":[{{\"type\":\"command\",\"command\":\"{command}\"}}]}}]}}}}\n"
    )
}

/// Files of the agents as the plugin may read them. A path the plugin may not look at is like a missing one.
pub trait AgentFiles {
    /// The text of a file.
    fn read(&self, path: &str) -> Option<String>;
    /// The entries of a directory: name and whether it is a directory.
    fn list(&self, directory: &str) -> Option<Vec<(String, bool)>>;
    /// The last change of a file, in seconds since the epoch.
    fn modified(&self, path: &str) -> Option<u64>;
    /// `Some(true)` for a directory, `Some(false)` for a file, `None` when missing or not readable.
    fn kind(&self, path: &str) -> Option<bool>;
    /// Whether the plugin cannot tell what `path` is (not permitted, out of time), as opposed to it missing.
    fn is_unknown(&self, _path: &str) -> bool {
        false
    }
}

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

/// One session of an agent in a project. The texts can hold anything the user typed: never logged.
#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSummary {
    pub id: String,
    /// The title the agent or the user gave the session.
    pub title: Option<String>,
    pub first_prompt: String,
    pub git_branch: Option<String>,
    /// When the session's file was last written, in seconds since the epoch.
    pub last_activity: u64,
}

impl std::fmt::Debug for SessionSummary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SessionSummary[{}, {}]", self.id, self.last_activity)
    }
}

/// The agent's sessions of a project, newest first.
pub fn sessions(
    home: &AgentHome,
    project_directory: &str,
    files: &impl AgentFiles,
    today: (i32, u32, u32),
) -> Vec<SessionSummary> {
    match home.kind {
        AgentKind::Claude => claude::list(home, project_directory, files),
        AgentKind::Codex => codex::list(home, project_directory, files, today),
    }
}

/// Whether resuming the session would find a conversation of this project.
pub fn has_conversation(
    home: &AgentHome,
    project_directory: &str,
    session_id: &str,
    files: &impl AgentFiles,
) -> bool {
    match home.kind {
        AgentKind::Claude => claude::has_conversation(home, project_directory, session_id, files),
        AgentKind::Codex => codex::has_conversation(home, project_directory, session_id, files),
    }
}

/// The session the agent reported last: the `session_id` of the last non-empty line of the hook's events,
/// when it has the agent's ID shape.
pub fn current_session(events: &str, kind: AgentKind) -> Option<String> {
    let line = events
        .lines()
        .map(str::trim)
        .rev()
        .find(|l| !l.is_empty())?;
    let event: Map<String, Value> = serde_json::from_str(line).ok()?;
    let id = event.get("session_id")?.as_str()?;
    kind.is_session_id(id).then(|| id.to_owned())
}

/// Agent arguments that collide with the ones session tracking adds, in the user's *Agent arguments* or in
/// `agents.<agent>.args` (checked as one list, settings first, as the agent receives them). Names only the
/// flag, never a value, so it can be logged.
///
/// - both agents: a `--` (what follows it is positional, so the plugin's options would be too);
/// - Claude: `--settings`, `--resume`, `-r`, `--continue`, `-c`, `--session-id`, `--fork-session`;
/// - Codex: `resume`, `fork`, `exec`, `review`; a `-c` / `--config` override of `hooks`; any other positional
///   argument (a prompt) that does not follow an option written without `=`.
pub fn args_conflict(
    kind: AgentKind,
    user_args: &[String],
    settings_args: &[String],
) -> Option<String> {
    let args: Vec<&str> = settings_args
        .iter()
        .chain(user_args)
        .map(String::as_str)
        .collect();
    if args.contains(&"--") {
        return Some("--".into());
    }
    let flag_name = |arg: &str| -> String {
        match arg.find('=') {
            Some(eq) if eq > 0 && arg.starts_with('-') => arg[..eq].to_owned(),
            _ => arg.to_owned(),
        }
    };
    let hooks_override = |value: &str| -> bool {
        let trimmed = value.trim();
        trimmed.starts_with("hooks")
            && trimmed[5..]
                .chars()
                .next()
                .is_none_or(|c| c == '.' || c == '=' || c.is_whitespace())
    };
    match kind {
        AgentKind::Claude => {
            const FLAGS: [&str; 7] = [
                "--settings",
                "--resume",
                "-r",
                "--continue",
                "-c",
                "--session-id",
                "--fork-session",
            ];
            args.iter()
                .map(|a| flag_name(a))
                .find(|f| FLAGS.contains(&f.as_str()))
        }
        AgentKind::Codex => {
            let mut option_value_next = false;
            let mut config_value_next = false;
            for arg in args {
                if config_value_next {
                    config_value_next = false;
                    option_value_next = false;
                    if hooks_override(arg) {
                        return Some("-c hooks.…".into());
                    }
                    continue;
                }
                if ["resume", "fork", "exec", "review"].contains(&arg) {
                    return Some(arg.to_owned());
                }
                if arg.starts_with('-') {
                    let flag = flag_name(arg);
                    if flag == "-c" || flag == "--config" {
                        match arg.find('=') {
                            Some(eq) if hooks_override(&arg[eq + 1..]) => {
                                return Some(format!("{flag} hooks.…"));
                            }
                            Some(_) => option_value_next = false,
                            None => config_value_next = true,
                        }
                        continue;
                    }
                    option_value_next = !arg.contains('=') && arg != "--";
                    continue;
                }
                if !option_value_next {
                    return Some("a positional argument".into());
                }
                option_value_next = false;
            }
            None
        }
    }
}

/// Where the agent of a start keeps its sessions, or why the start is not tracked (a short reason without
/// any settings value, safe to show and to log): a debug shell, no mount that brings the agent's folder from
/// the host, or agent arguments that conflict with the plugin's.
#[allow(clippy::too_many_arguments)]
pub fn tracked_home(
    settings: &ResolvedSettings,
    kind: AgentKind,
    user_args: &[String],
    debug: bool,
    project_directory: &str,
    home: &str,
    environment: &HashMap<String, String>,
    files: &impl AgentFiles,
) -> Result<AgentHome, String> {
    if debug {
        return Err("a debug shell runs no agent".into());
    }
    if let Some(flag) = args_conflict(kind, user_args, &settings.agent_args(kind.agent())) {
        return Err(format!("the agent arguments contain {flag}"));
    }
    AgentHome::find(settings, kind, project_directory, home, environment, files).ok_or_else(|| {
        format!(
            "no files.include or library brings ~/{} from the host (or the plugin may not read it)",
            kind.folder_name()
        )
    })
}

/// The hook of a tracked start: the folder (when it could be made) and the arguments that install the hook
/// and resume `resume`. Without a folder only the resume arguments are given.
pub fn session_hook(
    kind: AgentKind,
    host_folder: Option<String>,
    resume: Option<&str>,
) -> crate::hole::command::SessionHook {
    let mut agent_arguments = if host_folder.is_some() {
        kind.hook_arguments()
    } else {
        Vec::new()
    };
    if let Some(arguments) = resume.and_then(|id| kind.resume_arguments(id)) {
        agent_arguments.extend(arguments);
    }
    crate::hole::command::SessionHook {
        host_folder,
        agent_arguments,
    }
}

/// The civil date (year, month, day) of a day counted from 1970-01-01.
pub fn civil_date(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y as i32, m, d)
}

/// Which session a start resumes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResumePolicy {
    /// A new session.
    New,
    /// The session chosen in the session popup.
    Resume(String),
    /// A restart: the session the exited attempt was running, when it can be resumed.
    Continue {
        /// The session the exited attempt was running last (its last hook event, otherwise the session it was
        /// started to resume).
        exited_session: Option<String>,
        /// The exited attempt resumed a session and then exited non-zero by itself before its hook reported.
        exited_resume_failed: bool,
    },
}

/// The session to resume, `None` for a new session.
pub fn resume_id(policy: &ResumePolicy, has_conversation: impl Fn(&str) -> bool) -> Option<String> {
    match policy {
        ResumePolicy::New => None,
        ResumePolicy::Resume(id) => Some(id.clone()),
        ResumePolicy::Continue {
            exited_session,
            exited_resume_failed,
        } => exited_session
            .as_ref()
            .filter(|id| !exited_resume_failed && has_conversation(id))
            .cloned(),
    }
}

/// Bounded, lenient reads of JSON lines.
mod lines {
    use serde_json::{Map, Value};

    /// The lines that start within the first `budget` bytes, at most `max_lines`.
    pub fn head(text: &str, budget: usize, max_lines: usize) -> Vec<&str> {
        let mut lines = Vec::new();
        let mut consumed = 0;
        for line in text.split('\n') {
            if lines.len() >= max_lines || consumed >= budget {
                break;
            }
            consumed += line.len() + 1;
            lines.push(line);
        }
        lines
    }

    /// The complete lines of the last `budget` bytes; the cut first line is left out.
    pub fn tail(text: &str, budget: usize) -> Vec<&str> {
        if text.len() <= budget {
            return text.lines().collect();
        }
        let mut start = text.len() - budget;
        while !text.is_char_boundary(start) {
            start += 1;
        }
        text[start..].lines().skip(1).collect()
    }

    pub fn object(line: &str) -> Option<Map<String, Value>> {
        match serde_json::from_str(line.trim()) {
            Ok(Value::Object(object)) => Some(object),
            _ => None,
        }
    }

    pub fn string<'a>(object: Option<&'a Map<String, Value>>, member: &str) -> Option<&'a str> {
        object?.get(member)?.as_str()
    }

    pub fn child<'a>(
        object: Option<&'a Map<String, Value>>,
        member: &str,
    ) -> Option<&'a Map<String, Value>> {
        object?.get(member)?.as_object()
    }
}

/// Claude Code's sessions, read from its transcripts the way Claude's own picker reads them: the head (64 KiB)
/// gives the first prompt (`user` record that is not meta) with its `cwd` and `gitBranch`, the tail (64 KiB)
/// the title (the last `ai-title` / `agent-name`). Only sessions of this project with a prompt are kept.
mod claude {
    use super::{AgentFiles, AgentHome, AgentKind, SessionSummary, lines};
    use crate::paths::join;
    use serde_json::{Map, Value};

    const CHUNK: usize = 64 * 1024;
    const MAX_SESSIONS: usize = 50;
    /// Folder names are cut at this length by Claude (it appends a hash the plugin does not replicate).
    const MAX_FOLDER_NAME: usize = 200;
    const META_PREFIXES: [&str; 3] = ["<command-name>", "<local-command-", "<command-message>"];

    /// Claude's folder name of a working directory: every character outside `[a-zA-Z0-9]` becomes `-`.
    pub fn encode(cwd: &str) -> String {
        cwd.chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect()
    }

    fn project_folders(sessions: &str, cwd: &str, files: &impl AgentFiles) -> Vec<String> {
        let name = encode(cwd);
        if name.chars().count() <= MAX_FOLDER_NAME {
            let folder = join(sessions, &name);
            return if files.kind(&folder) == Some(true) {
                vec![folder]
            } else {
                Vec::new()
            };
        }
        let prefix: String = name.chars().take(MAX_FOLDER_NAME).collect();
        files
            .list(sessions)
            .unwrap_or_default()
            .into_iter()
            .filter(|(n, directory)| *directory && n.starts_with(&prefix))
            .map(|(n, _)| join(sessions, &n))
            .collect()
    }

    pub fn list(home: &AgentHome, cwd: &str, files: &impl AgentFiles) -> Vec<SessionSummary> {
        let mut transcripts: Vec<(String, u64)> = Vec::new();
        for folder in project_folders(&home.sessions, cwd, files) {
            for (name, directory) in files.list(&folder).unwrap_or_default() {
                if !directory && name.ends_with(".jsonl") {
                    let path = join(&folder, &name);
                    let modified = files.modified(&path).unwrap_or(0);
                    transcripts.push((path, modified));
                }
            }
        }
        transcripts.sort_by_key(|t| std::cmp::Reverse(t.1));
        transcripts
            .into_iter()
            .take(MAX_SESSIONS)
            .filter_map(|(path, modified)| read(&path, cwd, true, modified, files))
            .collect()
    }

    pub fn has_conversation(
        home: &AgentHome,
        cwd: &str,
        id: &str,
        files: &impl AgentFiles,
    ) -> bool {
        AgentKind::Claude.is_session_id(id)
            && project_folders(&home.sessions, cwd, files)
                .iter()
                .any(|folder| {
                    read(&join(folder, &format!("{id}.jsonl")), cwd, false, 0, files).is_some()
                })
    }

    fn read(
        path: &str,
        cwd: &str,
        with_title: bool,
        modified: u64,
        files: &impl AgentFiles,
    ) -> Option<SessionSummary> {
        let text = files.read(path)?;
        let mut found = None;
        for line in lines::head(&text, CHUNK, usize::MAX) {
            let Some(record) = lines::object(line) else {
                continue;
            };
            if lines::string(Some(&record), "type") != Some("user")
                || record.get("isMeta") == Some(&Value::Bool(true))
            {
                continue;
            }
            let Some(prompt) = prompt_text(&record) else {
                continue;
            };
            let trimmed = prompt.trim_start();
            if trimmed.is_empty() || META_PREFIXES.iter().any(|p| trimmed.starts_with(p)) {
                continue;
            }
            found = Some((
                prompt.to_owned(),
                lines::string(Some(&record), "cwd").map(str::to_owned),
                lines::string(Some(&record), "gitBranch").map(str::to_owned),
            ));
            break;
        }
        let (prompt, record_cwd, branch) = found?;
        if record_cwd.as_deref() != Some(cwd) {
            return None;
        }
        let name = path.rsplit('/').next()?;
        let id = name.strip_suffix(".jsonl")?;
        if !AgentKind::Claude.is_session_id(id) {
            return None;
        }
        let title = if with_title { title(&text) } else { None };
        Some(SessionSummary {
            id: id.to_owned(),
            title,
            first_prompt: prompt.trim().to_owned(),
            git_branch: branch.filter(|b| !b.trim().is_empty()),
            last_activity: modified,
        })
    }

    fn title(text: &str) -> Option<String> {
        let mut title = None;
        for line in lines::tail(text, CHUNK) {
            let Some(record) = lines::object(line) else {
                continue;
            };
            let value = match lines::string(Some(&record), "type") {
                Some("ai-title") => lines::string(Some(&record), "aiTitle"),
                Some("agent-name") => lines::string(Some(&record), "agentName"),
                _ => None,
            };
            if let Some(value) = value.filter(|v| !v.trim().is_empty()) {
                title = Some(value.trim().to_owned());
            }
        }
        title
    }

    /// The text of a user record: its `message.content` string, or the first `text` part of the content array.
    fn prompt_text(record: &Map<String, Value>) -> Option<&str> {
        match lines::child(Some(record), "message")?.get("content")? {
            Value::String(text) => Some(text),
            Value::Array(parts) => parts.iter().find_map(|part| {
                let part = part.as_object()?;
                (lines::string(Some(part), "type") == Some("text"))
                    .then(|| lines::string(Some(part), "text"))?
            }),
            _ => None,
        }
    }
}

/// Codex's sessions, read from its rollout files (`<sessions>/YYYY/MM/DD/rollout-<time>-<id>.jsonl`), newest
/// day first, at most 50 sessions, 30 days back and 2 000 files read. Line 1 (`session_meta`) decides; only a
/// matching file is read further for the first prompt. The title is the newest `thread_name` of
/// `session_index.jsonl`. Compressed rollouts are skipped.
mod codex {
    use std::collections::HashMap;

    use super::{AgentFiles, AgentHome, AgentKind, SessionSummary, lines};
    use crate::paths::join;
    use serde_json::{Map, Value};

    const MAX_SESSIONS: usize = 50;
    const MAX_DAYS: i64 = 30;
    const MAX_FILES: usize = 2_000;
    const MAX_PROMPT_LINES: usize = 200;
    const PROMPT_BUDGET: usize = 2 * 1024 * 1024;
    const INJECTED_PREFIXES: [&str; 8] = [
        "<environment_context>",
        "<user_instructions>",
        "<user_shell_command>",
        "<permissions instructions>",
        "<developer_instructions>",
        "<INSTRUCTIONS>",
        "<turn_aborted>",
        "# AGENTS.md instructions",
    ];

    /// Days since 1970-01-01 of a civil date (proleptic Gregorian).
    pub fn days(y: i32, m: u32, d: u32) -> i64 {
        let y = i64::from(y) - i64::from(m <= 2);
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let mp = (i64::from(m) + 9) % 12;
        let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    fn numbered(files: &impl AgentFiles, folder: &str) -> Vec<String> {
        let mut names: Vec<String> = files
            .list(folder)
            .unwrap_or_default()
            .into_iter()
            .filter(|(name, directory)| {
                *directory && !name.is_empty() && name.bytes().all(|c| c.is_ascii_digit())
            })
            .map(|(name, _)| name)
            .collect();
        names.sort_by(|a, b| b.cmp(a));
        names
    }

    pub fn list(
        home: &AgentHome,
        cwd: &str,
        files: &impl AgentFiles,
        today: (i32, u32, u32),
    ) -> Vec<SessionSummary> {
        if files.kind(&home.sessions) != Some(true) {
            return Vec::new();
        }
        let oldest = days(today.0, today.1, today.2) - MAX_DAYS;
        let names = names(home, files);
        let mut sessions = Vec::new();
        let mut read_files = 0;
        'scan: for year in numbered(files, &home.sessions) {
            let year_folder = join(&home.sessions, &year);
            for month in numbered(files, &year_folder) {
                let month_folder = join(&year_folder, &month);
                for day in numbered(files, &month_folder) {
                    let (Ok(y), Ok(m), Ok(d)) = (year.parse(), month.parse(), day.parse()) else {
                        continue;
                    };
                    if days(y, m, d) < oldest {
                        continue;
                    }
                    let day_folder = join(&month_folder, &day);
                    let mut rollouts: Vec<String> = files
                        .list(&day_folder)
                        .unwrap_or_default()
                        .into_iter()
                        .filter(|(n, dir)| {
                            !dir && n.starts_with("rollout-") && n.ends_with(".jsonl")
                        })
                        .map(|(n, _)| n)
                        .collect();
                    rollouts.sort_by(|a, b| b.cmp(a));
                    for name in rollouts {
                        read_files += 1;
                        if read_files > MAX_FILES {
                            break 'scan;
                        }
                        let path = join(&day_folder, &name);
                        if let Some(session) = read(&path, cwd, &names, files) {
                            sessions.push(session);
                            if sessions.len() >= MAX_SESSIONS {
                                break 'scan;
                            }
                        }
                    }
                }
            }
        }
        sessions
    }

    pub fn has_conversation(
        home: &AgentHome,
        cwd: &str,
        id: &str,
        files: &impl AgentFiles,
    ) -> bool {
        if !AgentKind::Codex.is_session_id(id) {
            return false;
        }
        let suffix = format!("-{}.jsonl", id.to_ascii_lowercase());
        for year in numbered(files, &home.sessions) {
            let year_folder = join(&home.sessions, &year);
            for month in numbered(files, &year_folder) {
                let month_folder = join(&year_folder, &month);
                for day in numbered(files, &month_folder) {
                    let day_folder = join(&month_folder, &day);
                    for (name, directory) in files.list(&day_folder).unwrap_or_default() {
                        if !directory
                            && name.to_ascii_lowercase().ends_with(&suffix)
                            && read(&join(&day_folder, &name), cwd, &HashMap::new(), files)
                                .is_some_and(|s| s.id.eq_ignore_ascii_case(id))
                        {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    fn read(
        path: &str,
        cwd: &str,
        names: &HashMap<String, String>,
        files: &impl AgentFiles,
    ) -> Option<SessionSummary> {
        let text = files.read(path)?;
        let meta = lines::object(text.lines().next()?)?;
        if lines::string(Some(&meta), "type") != Some("session_meta") {
            return None;
        }
        let payload = lines::child(Some(&meta), "payload");
        let id = lines::string(payload, "id")?;
        if !AgentKind::Codex.is_session_id(id) || lines::string(payload, "cwd") != Some(cwd) {
            return None;
        }
        let prompt = first_prompt(&text)?;
        let branch =
            lines::string(lines::child(payload, "git"), "branch").filter(|b| !b.trim().is_empty());
        Some(SessionSummary {
            id: id.to_owned(),
            title: names.get(id).cloned(),
            first_prompt: prompt.trim().to_owned(),
            git_branch: branch.map(str::to_owned),
            last_activity: files.modified(path).unwrap_or(0),
        })
    }

    fn first_prompt(text: &str) -> Option<String> {
        for line in lines::head(text, PROMPT_BUDGET, MAX_PROMPT_LINES + 1)
            .into_iter()
            .skip(1)
        {
            let Some(record) = lines::object(line) else {
                continue;
            };
            let Some(payload) = lines::child(Some(&record), "payload") else {
                continue;
            };
            let kind = lines::string(Some(&record), "type");
            let payload_kind = lines::string(Some(payload), "type");
            if kind == Some("event_msg")
                && payload_kind == Some("user_message")
                && let Some(message) =
                    lines::string(Some(payload), "message").filter(|m| !m.trim().is_empty())
            {
                return Some(message.to_owned());
            }
            if kind == Some("response_item")
                && payload_kind == Some("message")
                && lines::string(Some(payload), "role") == Some("user")
                && let Some(text) = message_text(payload)
                && !text.trim().is_empty()
                && !INJECTED_PREFIXES
                    .iter()
                    .any(|p| text.trim_start().starts_with(p))
            {
                return Some(text.to_owned());
            }
        }
        None
    }

    fn message_text(payload: &Map<String, Value>) -> Option<&str> {
        payload
            .get("content")?
            .as_array()?
            .iter()
            .find_map(|part| part.as_object()?.get("text")?.as_str())
    }

    /// The names the user gave threads; the newest line of an ID wins.
    fn names(home: &AgentHome, files: &impl AgentFiles) -> HashMap<String, String> {
        let mut names = HashMap::new();
        let Some(text) = home
            .session_index
            .as_deref()
            .and_then(|index| files.read(index))
        else {
            return names;
        };
        for line in lines::tail(&text, 1024 * 1024) {
            let entry = lines::object(line);
            if let (Some(id), Some(name)) = (
                lines::string(entry.as_ref(), "id"),
                lines::string(entry.as_ref(), "thread_name"),
            ) && !name.trim().is_empty()
            {
                names.insert(id.to_owned(), name.trim().to_owned());
            }
        }
        names
    }
}

pub use claude::encode as claude_folder_name;
pub use codex::days as days_since_epoch;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_date_inverts_the_day_count() {
        for (y, m, d) in [
            (1970, 1, 1),
            (2000, 2, 29),
            (2026, 12, 8),
            (2100, 3, 1),
            (1969, 12, 31),
        ] {
            assert_eq!(civil_date(days_since_epoch(y, m, d)), (y, m, d));
        }
    }

    #[test]
    fn a_session_hook_without_a_folder_only_resumes() {
        let id = "0b7a2f2e-8c1d-4d5e-9f3a-1b2c3d4e5f60";
        let hook = session_hook(AgentKind::Claude, None, Some(id));
        assert_eq!(
            hook.agent_arguments,
            vec!["--resume".to_owned(), id.to_owned()]
        );
        let hook = session_hook(
            AgentKind::Codex,
            Some("/p/session/abc123".into()),
            Some("not-an-id"),
        );
        assert_eq!(hook.agent_arguments, AgentKind::Codex.hook_arguments());
        let hook = session_hook(AgentKind::Codex, Some("/p/session/abc123".into()), Some(id));
        assert_eq!(
            &hook.agent_arguments[2..],
            ["resume".to_owned(), id.to_owned()]
        );
    }
    use crate::testing::sample;
    use std::collections::BTreeMap;

    /// Files in memory: path → (text, modified); directories are implied by the paths.
    #[derive(Default)]
    struct Memory {
        files: BTreeMap<String, (String, u64)>,
        directories: Vec<String>,
    }

    impl Memory {
        fn put(&mut self, path: &str, text: &str, modified: u64) {
            self.files
                .insert(path.to_owned(), (text.to_owned(), modified));
        }
        fn dir(&mut self, path: &str) {
            self.directories.push(path.to_owned());
        }
    }

    impl AgentFiles for Memory {
        fn read(&self, path: &str) -> Option<String> {
            self.files.get(path).map(|f| f.0.clone())
        }
        fn list(&self, directory: &str) -> Option<Vec<(String, bool)>> {
            let prefix = format!("{}/", directory.trim_end_matches('/'));
            let mut entries: Vec<(String, bool)> = Vec::new();
            for path in self.files.keys().chain(self.directories.iter()) {
                if let Some(rest) = path.strip_prefix(&prefix) {
                    let (name, is_dir) = match rest.split_once('/') {
                        Some((first, _)) => (first, true),
                        None => (rest, self.directories.contains(path)),
                    };
                    if !name.is_empty() && !entries.iter().any(|(n, _)| n == name) {
                        entries.push((name.to_owned(), is_dir));
                    }
                }
            }
            (!entries.is_empty()).then_some(entries)
        }
        fn modified(&self, path: &str) -> Option<u64> {
            self.files.get(path).map(|f| f.1)
        }
        fn kind(&self, path: &str) -> Option<bool> {
            if self.files.contains_key(path) {
                return Some(false);
            }
            let prefix = format!("{}/", path.trim_end_matches('/'));
            (self.directories.iter().any(|d| d == path)
                || self
                    .files
                    .keys()
                    .chain(&self.directories)
                    .any(|p| p.starts_with(&prefix)))
            .then_some(true)
        }
    }

    const PROJECT: &str = "/home/user/project";
    const NORMAL: &str = "6f1c2d3e-4a5b-4c6d-8e7f-001122334455";
    const CLEARED: &str = "7a1c2d3e-4a5b-4c6d-8e7f-001122334455";
    const AFTER_CLEAR: &str = "8b1c2d3e-4a5b-4c6d-8e7f-001122334455";
    const NO_PROMPT: &str = "9c1c2d3e-4a5b-4c6d-8e7f-001122334455";

    fn claude_home() -> AgentHome {
        AgentHome {
            kind: AgentKind::Claude,
            sessions: "/home/user/.claude/projects".into(),
            session_index: None,
        }
    }

    fn transcript(memory: &mut Memory, name: &str, id: &str, modified: u64) {
        let folder = format!(
            "/home/user/.claude/projects/{}",
            claude_folder_name(PROJECT)
        );
        memory.put(
            &format!("{folder}/{id}.jsonl"),
            &sample(&format!("agent-sessions/claude/{name}")),
            modified,
        );
    }

    #[test]
    fn claude_sessions_with_a_prompt_newest_first() {
        let mut memory = Memory::default();
        transcript(&mut memory, "normal.jsonl", NORMAL, 100);
        transcript(&mut memory, "clear-only.jsonl", CLEARED, 160);
        transcript(&mut memory, "after-clear.jsonl", AFTER_CLEAR, 220);
        transcript(&mut memory, "no-prompt.jsonl", NO_PROMPT, 280);
        let list = sessions(&claude_home(), PROJECT, &memory, (2026, 12, 8));
        let ids: Vec<&str> = list.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![AFTER_CLEAR, NORMAL],
            "a /clear-only session and one without a prompt are left out"
        );
        assert_eq!(list[0].title.as_deref(), Some("Release notes"));
        assert_eq!(list[0].first_prompt, "Write the release notes");
        assert_eq!(list[0].git_branch.as_deref(), Some("main"));
        assert_eq!(
            list[1].title.as_deref(),
            Some("Login form validation"),
            "the last title wins"
        );
        assert_eq!(
            list[1].first_prompt,
            "Fix the login form\nso that it validates the e-mail"
        );
        assert_eq!(list[1].git_branch.as_deref(), Some("feature/login"));
        assert_eq!(list[1].last_activity, 100);
        assert!(!format!("{:?}", list[1]).contains("login"));

        assert!(has_conversation(&claude_home(), PROJECT, NORMAL, &memory));
        assert!(
            !has_conversation(&claude_home(), PROJECT, CLEARED, &memory),
            "only meta records"
        );
        assert!(!has_conversation(
            &claude_home(),
            PROJECT,
            &format!("../{NORMAL}"),
            &memory
        ));
        assert!(sessions(&claude_home(), "/home/user/other", &memory, (2026, 12, 8)).is_empty());
        assert_eq!(
            claude_folder_name("/home/user/my_project.v2"),
            "-home-user-my-project-v2"
        );
    }

    #[test]
    fn codex_sessions_by_day_with_the_index_names() {
        let mut memory = Memory::default();
        let home = AgentHome {
            kind: AgentKind::Codex,
            sessions: "/home/user/.codex/sessions".into(),
            session_index: Some("/home/user/.codex/session_index.jsonl".into()),
        };
        memory.put(
            "/home/user/.codex/sessions/2026/11/29/rollout-2026-11-29T08-00-00-019ad3c1-aaaa-7bbb-8ccc-ddddeeeeffff.jsonl",
            &sample("agent-sessions/codex/tui-rollout.jsonl"),
            500,
        );
        memory.put(
            "/home/user/.codex/sessions/2026/11/30/rollout-2026-11-30T08-00-00-x.jsonl",
            &sample("agent-sessions/codex/exec-rollout.jsonl"),
            600,
        );
        memory.put(
            "/home/user/.codex/sessions/2026/10/01/rollout-old.jsonl",
            &sample("agent-sessions/codex/tui-rollout.jsonl"),
            1,
        );
        memory.put(
            "/home/user/.codex/session_index.jsonl",
            &sample("agent-sessions/codex/session_index.jsonl"),
            0,
        );
        let list = sessions(&home, PROJECT, &memory, (2026, 12, 8));
        assert!(!list.is_empty());
        let tui = list
            .iter()
            .find(|s| s.id == "019ad3c1-aaaa-7bbb-8ccc-ddddeeeeffff")
            .unwrap();
        assert_eq!(
            tui.title.as_deref(),
            Some("API client refactoring"),
            "the newest name wins"
        );
        assert_eq!(tui.first_prompt, "Refactor the API client");
        assert_eq!(tui.git_branch.as_deref(), Some("feature/api"));
        assert!(has_conversation(
            &home,
            PROJECT,
            "019ad3c1-aaaa-7bbb-8ccc-ddddeeeeffff",
            &memory
        ));
        assert!(!has_conversation(
            &home,
            "/elsewhere",
            "019ad3c1-aaaa-7bbb-8ccc-ddddeeeeffff",
            &memory
        ));
    }

    #[test]
    fn a_start_is_tracked_only_without_a_debug_shell_a_conflict_or_a_missing_mount() {
        let mut memory = Memory::default();
        memory.dir("/home/user/.claude");
        let env: HashMap<String, String> = [("HOME".to_owned(), "/home/user".to_owned())].into();
        let settings = |json: &str| ResolvedSettings::new(serde_json::from_str(json).unwrap());
        let mounted = settings(r#"{"files": {"include": {"~/.claude": "~/.claude"}}}"#);
        let tracked = |s: &ResolvedSettings, user: &[&str], debug: bool| {
            let user: Vec<String> = user.iter().map(|a| (*a).to_owned()).collect();
            tracked_home(
                s,
                AgentKind::Claude,
                &user,
                debug,
                PROJECT,
                "/home/user",
                &env,
                &memory,
            )
        };
        assert_eq!(
            tracked(&mounted, &[], false).unwrap().sessions,
            "/home/user/.claude/projects"
        );
        assert_eq!(
            tracked(&mounted, &[], true).unwrap_err(),
            "a debug shell runs no agent"
        );
        assert_eq!(
            tracked(&mounted, &["--model", "x", "--continue"], false).unwrap_err(),
            "the agent arguments contain --continue"
        );
        let by_settings = settings(
            r#"{"files": {"include": {"~/.claude": "~/.claude"}}, "agents": {"claude": {"args": ["-r"]}}}"#,
        );
        assert_eq!(
            tracked(&by_settings, &[], false).unwrap_err(),
            "the agent arguments contain -r"
        );
        assert!(
            tracked(&settings("{}"), &[], false)
                .unwrap_err()
                .contains("~/.claude")
        );
    }

    #[test]
    fn a_mount_the_plugin_cannot_see_turns_tracking_off_when_it_would_be_in_effect() {
        struct Partial(Memory);
        impl AgentFiles for Partial {
            fn read(&self, path: &str) -> Option<String> {
                self.0.read(path)
            }
            fn list(&self, directory: &str) -> Option<Vec<(String, bool)>> {
                self.0.list(directory)
            }
            fn modified(&self, path: &str) -> Option<u64> {
                self.0.modified(path)
            }
            fn kind(&self, path: &str) -> Option<bool> {
                self.0.kind(path)
            }
            fn is_unknown(&self, path: &str) -> bool {
                path.starts_with("/srv/")
            }
        }
        let mut memory = Memory::default();
        memory.dir("/home/user/.claude");
        let files = Partial(memory);
        let env: HashMap<String, String> = [("HOME".to_owned(), "/home/user".to_owned())].into();
        let settings = |json: &str| ResolvedSettings::new(serde_json::from_str(json).unwrap());
        let find = |s: &ResolvedSettings| {
            AgentHome::find(s, AgentKind::Claude, PROJECT, "/home/user", &env, &files)
        };
        let shadowed = settings(
            r#"{"files": {"include": {"~/.claude": "~/.claude", "/srv/shared/claude-projects": "~/.claude/projects"}}}"#,
        );
        assert_eq!(find(&shadowed), None);
        let elsewhere = settings(
            r#"{"files": {"include": {"~/.claude": "~/.claude", "/srv/tools": "/opt/tools"}}}"#,
        );
        assert_eq!(
            find(&elsewhere).unwrap().sessions,
            "/home/user/.claude/projects"
        );
    }

    #[test]
    fn the_home_follows_holes_mounts() {
        let mut memory = Memory::default();
        memory.dir("/home/user/.claude");
        memory.dir("/home/user/.claude-work");
        memory.dir("/home/user/.codex/sessions");
        let env: HashMap<String, String> = [("HOME".to_owned(), "/home/user".to_owned())].into();
        let settings = |json: &str| ResolvedSettings::new(serde_json::from_str(json).unwrap());

        let mounted = settings(r#"{"files": {"include": {"~/.claude": "~/.claude"}}}"#);
        assert_eq!(
            AgentHome::find(
                &mounted,
                AgentKind::Claude,
                PROJECT,
                "/home/user",
                &env,
                &memory
            )
            .unwrap()
            .sessions,
            "/home/user/.claude/projects"
        );
        assert_eq!(
            AgentHome::find(
                &settings("{}"),
                AgentKind::Claude,
                PROJECT,
                "/home/user",
                &env,
                &memory
            ),
            None
        );

        let moved = settings(
            r#"{"environment": {"CLAUDE_CONFIG_DIR": "$HOME/.claude-work"}, "files": {"include": {"~/.claude-work": "~/.claude-work"}}}"#,
        );
        assert_eq!(
            AgentHome::find(
                &moved,
                AgentKind::Claude,
                PROJECT,
                "/home/user",
                &env,
                &memory
            )
            .unwrap()
            .sessions,
            "/home/user/.claude-work/projects"
        );
        let undefined = settings(
            r#"{"environment": {"CLAUDE_CONFIG_DIR": "$OTHER/x"}, "files": {"include": {"~/.claude": "~/.claude"}}}"#,
        );
        assert_eq!(
            AgentHome::find(
                &undefined,
                AgentKind::Claude,
                PROJECT,
                "/home/user",
                &env,
                &memory
            ),
            None
        );

        let codex = settings(
            r#"{"libraries": {"~/.codex/sessions": {"path": "~/.codex/sessions", "readwrite": true}}}"#,
        );
        let home = AgentHome::find(
            &codex,
            AgentKind::Codex,
            PROJECT,
            "/home/user",
            &env,
            &memory,
        )
        .unwrap();
        assert_eq!(home.sessions, "/home/user/.codex/sessions");
        assert_eq!(home.session_index, None, "no mount covers the index");

        let missing = settings(r#"{"files": {"include": {"~/.nothing": "~/.claude"}}}"#);
        assert_eq!(
            AgentHome::find(
                &missing,
                AgentKind::Claude,
                PROJECT,
                "/home/user",
                &env,
                &memory
            ),
            None
        );
    }

    #[test]
    fn kinds_ids_hook_and_resume_arguments() {
        assert_eq!(AgentKind::of("claude:work"), Some(AgentKind::Claude));
        assert_eq!(AgentKind::of(" Codex "), Some(AgentKind::Codex));
        assert_eq!(AgentKind::of("gemini"), None);
        assert!(AgentKind::Claude.is_session_id(NORMAL));
        assert!(!AgentKind::Claude.is_session_id("../x"));
        assert_eq!(
            AgentKind::Claude.hook_arguments(),
            vec!["--settings", "/tmp/hole-idea-session/claude-settings.json"]
        );
        assert_eq!(
            AgentKind::Codex.hook_arguments()[1],
            "hooks.SessionStart=[{hooks=[{type=\"command\",command=\"cat >> /tmp/hole-idea-session/events.jsonl; echo >> /tmp/hole-idea-session/events.jsonl\"}]}]"
        );
        assert_eq!(
            AgentKind::Codex.resume_arguments(NORMAL).unwrap(),
            vec!["resume", NORMAL]
        );
        assert_eq!(AgentKind::Claude.resume_arguments("x"), None);
        assert_eq!(
            claude_settings(),
            "{\"hooks\":{\"SessionStart\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"cat >> /tmp/hole-idea-session/events.jsonl; echo >> /tmp/hole-idea-session/events.jsonl\"}]}]}}\n"
        );
    }

    #[test]
    fn the_current_session_is_the_last_event_with_an_id_shape() {
        let events = format!(
            "{{\"session_id\":\"{NORMAL}\",\"source\":\"startup\"}}\n\n{{\"session_id\":\"{AFTER_CLEAR}\"}}\n\n"
        );
        assert_eq!(
            current_session(&events, AgentKind::Claude).as_deref(),
            Some(AFTER_CLEAR)
        );
        assert_eq!(
            current_session("{\"session_id\":\"../x\"}", AgentKind::Claude),
            None
        );
        assert_eq!(current_session("", AgentKind::Claude), None);
        assert_eq!(current_session("not json", AgentKind::Claude), None);
    }

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn conflicting_agent_arguments() {
        assert_eq!(
            args_conflict(AgentKind::Claude, &args(&["--model", "opus"]), &[]),
            None
        );
        assert_eq!(
            args_conflict(AgentKind::Claude, &args(&["--resume=x"]), &[]).as_deref(),
            Some("--resume")
        );
        assert_eq!(
            args_conflict(AgentKind::Claude, &[], &args(&["-c"])).as_deref(),
            Some("-c")
        );
        assert_eq!(
            args_conflict(AgentKind::Claude, &args(&["--", "x"]), &[]).as_deref(),
            Some("--")
        );
        assert_eq!(
            args_conflict(AgentKind::Codex, &args(&["-m", "o3", "--full-auto"]), &[]),
            None
        );
        assert_eq!(
            args_conflict(AgentKind::Codex, &args(&["exec", "x"]), &[]).as_deref(),
            Some("exec")
        );
        assert_eq!(
            args_conflict(AgentKind::Codex, &args(&["-c", "hooks.x=1"]), &[]).as_deref(),
            Some("-c hooks.…")
        );
        assert_eq!(
            args_conflict(AgentKind::Codex, &args(&["--config=hooks={}"]), &[]).as_deref(),
            Some("--config hooks.…")
        );
        assert_eq!(
            args_conflict(AgentKind::Codex, &args(&["-c", "model=o3"]), &[]),
            None
        );
        assert_eq!(
            args_conflict(AgentKind::Codex, &args(&["fix the bug"]), &[]).as_deref(),
            Some("a positional argument")
        );
        assert_eq!(
            args_conflict(AgentKind::Codex, &args(&["--model=o3", "fix"]), &[]).as_deref(),
            Some("a positional argument")
        );
    }

    #[test]
    fn a_restart_continues_the_session_when_it_can() {
        let yes = |_: &str| true;
        let no = |_: &str| false;
        assert_eq!(resume_id(&ResumePolicy::New, yes), None);
        assert_eq!(
            resume_id(&ResumePolicy::Resume(NORMAL.into()), no).as_deref(),
            Some(NORMAL)
        );
        let continue_with = |session: Option<&str>, failed| ResumePolicy::Continue {
            exited_session: session.map(str::to_owned),
            exited_resume_failed: failed,
        };
        assert_eq!(
            resume_id(&continue_with(Some(NORMAL), false), yes).as_deref(),
            Some(NORMAL)
        );
        assert_eq!(
            resume_id(&continue_with(Some(NORMAL), false), no),
            None,
            "no conversation"
        );
        assert_eq!(
            resume_id(&continue_with(Some(NORMAL), true), yes),
            None,
            "the resume failed"
        );
        assert_eq!(resume_id(&continue_with(None, false), yes), None);
    }

    #[test]
    fn civil_days() {
        assert_eq!(days_since_epoch(1970, 1, 1), 0);
        assert_eq!(days_since_epoch(2000, 3, 1), 11_017);
        assert_eq!(
            days_since_epoch(2026, 12, 8) - days_since_epoch(2026, 11, 8),
            30
        );
    }
}
