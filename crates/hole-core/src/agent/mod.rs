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

mod claude;
mod codex;
mod home;
mod lines;

pub use claude::encode as claude_folder_name;
pub use codex::days as days_since_epoch;
pub use home::AgentHome;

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

#[cfg(test)]
mod tests;
