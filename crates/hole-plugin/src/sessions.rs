//! Agent session tracking on the host: the agents' files read through the `fs.read:~/.claude` /
//! `fs.read:~/.codex` grants, the consent (the settings page wins over the answer of the consent question),
//! and the per-start hook folder `session/<instance ID>` in the plugin directory.

use std::collections::{BTreeSet, HashMap};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use hole_core::agent::{self, AgentFiles, AgentKind, CLAUDE_SETTINGS_FILE, EVENTS_FILE};
use hole_core::hole::version::HoleCapability;
use openidea_plugin::FileKind;
use openidea_plugin::host::{self, fs};
use serde::Serialize;

use crate::{folders, hostfs, store};

/// The agents' files as the plugin may read them: inside the IDE project through the project, elsewhere
/// through the `fs` grants. Past the deadline every file counts as missing: a call that outlives its budget
/// crashes the instance and ends every sandbox, so a long listing is cut instead.
pub struct HostFiles {
    project_root: Option<String>,
    deadline: Instant,
}

/// Left of a call's budget when the agent's files stop being read: one large transcript and the reply.
pub const FILES_MARGIN: Duration = Duration::from_secs(10);

impl HostFiles {
    /// Files read within a call that started at `started` with `budget`.
    pub fn new(project_root: Option<String>, started: Instant, budget: Duration) -> Self {
        Self {
            project_root,
            deadline: started + budget.saturating_sub(FILES_MARGIN),
        }
    }

    fn in_time(&self) -> bool {
        Instant::now() < self.deadline
    }
}

impl AgentFiles for HostFiles {
    fn read(&self, path: &str) -> Option<String> {
        if !self.in_time() {
            return None;
        }
        hostfs::read_text(path, self.project_root.as_deref())
    }

    fn list(&self, directory: &str) -> Option<Vec<(String, bool)>> {
        if !self.in_time() {
            return None;
        }
        let entries = fs::read_dir(directory).ok()?;
        Some(
            entries
                .into_iter()
                .map(|e| (e.name, e.kind == FileKind::Directory))
                .collect(),
        )
    }

    fn modified(&self, path: &str) -> Option<u64> {
        if !self.in_time() {
            return None;
        }
        fs::stat(path).ok()?.modified
    }

    fn kind(&self, path: &str) -> Option<bool> {
        if !self.in_time() {
            return None;
        }
        hostfs::stat(path, self.project_root.as_deref()).is_directory_known()
    }

    fn is_unknown(&self, path: &str) -> bool {
        !self.in_time()
            || hostfs::stat(path, self.project_root.as_deref()) == hostfs::PathState::Unknown
    }
}

/// What the user decided about tracking an agent's sessions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Consent {
    Track,
    Off,
    /// Not answered yet: the consent question is asked at the next start.
    Ask,
}

/// The key of the setting of an agent on the plugin's settings page.
pub fn setting_key(kind: AgentKind) -> &'static str {
    match kind {
        AgentKind::Claude => "trackClaudeSessions",
        AgentKind::Codex => "trackCodexSessions",
    }
}

fn consent_key(kind: AgentKind) -> String {
    format!("consent/{}", kind.agent())
}

/// The consent: the settings page's choice, or, while it says *Ask*, the stored answer to the question.
pub fn consent(kind: AgentKind) -> Consent {
    match host::setting_string(setting_key(kind)).as_deref() {
        Some("track") => return Consent::Track,
        Some("off") => return Consent::Off,
        _ => {}
    }
    match store::get(&consent_key(kind)).as_str() {
        Some("track") => Consent::Track,
        Some("off") => Consent::Off,
        _ => Consent::Ask,
    }
}

/// Stores the answer to the consent question.
pub fn set_consent(kind: AgentKind, track: bool) -> Result<(), openidea_plugin::Error> {
    let value = if track { "track" } else { "off" };
    store::set(&consent_key(kind), &serde_json::Value::from(value))
}

/// The title of the consent question, e.g. *Track Claude Code sessions in Hole sandboxes?*
pub fn question(kind: AgentKind) -> String {
    format!("Track {} sessions in Hole sandboxes?", kind.display_name())
}

/// The reason under the consent question.
pub fn reason(kind: AgentKind) -> String {
    let trust = if kind == AgentKind::Codex {
        " Codex will ask you once to trust this hook."
    } else {
        ""
    };
    format!(
        "The plugin reads the session files of {} to offer them when a sandbox starts, and adds a hook that \
         reports the current session, so a Restart can continue it.{trust} You can change this later in \
         Settings › Plugins › Hole.",
        kind.display_name()
    )
}

const OLDER_HOLE_DISMISSED: &str = "notice/older-hole";

/// Whether the user chose *Don't show again* on the notice for an older Hole.
pub fn older_hole_dismissed() -> bool {
    store::get(OLDER_HOLE_DISMISSED).as_bool() == Some(true)
}

pub fn dismiss_older_hole() -> Result<(), openidea_plugin::Error> {
    store::set(OLDER_HOLE_DISMISSED, &serde_json::Value::Bool(true))
}

/// The notice for a Hole without `settings resolve`.
pub const OLDER_HOLE_NOTICE: &str =
    "Agent session tracking needs Hole 2.8.0 or newer. Run `hole update`.";

/// The answer to *I have updated* after a new probe.
pub fn recheck_result(capability: &HoleCapability) -> String {
    if capability.supports_resolve() {
        return "Session tracking will be offered at the next start of Claude Code or Codex."
            .into();
    }
    match capability.version {
        Some(version) => format!("Still Hole {version}."),
        None if capability.message.trim().is_empty() => {
            "Hole could not be checked: no version found.".into()
        }
        None => format!("Hole could not be checked: {}", capability.message),
    }
}

/// What the plugin knows of the environment of a start: only `HOME`, which Hole tells (the component has
/// no environment of its own). A settings value with another variable turns tracking off.
pub fn environment(home: &str) -> HashMap<String, String> {
    HashMap::from([("HOME".to_owned(), home.to_owned())])
}

/// Today's date (UTC), the day the Codex scan counts back from.
pub fn today() -> (i32, u32, u32) {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    agent::civil_date(i64::try_from(seconds / 86_400).unwrap_or_default())
}

/// The part of the events file read for the current session; the last event is at its end.
const EVENTS_TAIL: usize = 64 * 1024;

/// The session the hook of an instance reported last, `None` when there is none (no event yet, the folder
/// is gone or the plugin may not read it).
pub fn current_session(instance: &str, kind: AgentKind) -> Option<String> {
    let folder = folders::path(folders::Kind::Session, instance)?;
    // the file is written by the sandbox: a link is never followed out of the folder
    let path = format!("{folder}/{EVENTS_FILE}");
    let stat = fs::stat(&path).ok()?;
    if stat.kind != FileKind::File {
        return None;
    }
    // bytes, not text: the sandbox may have written anything; only the tail holds the last event
    let bytes = fs::read_bytes(&path).ok()?;
    let tail = &bytes[bytes.len().saturating_sub(EVENTS_TAIL)..];
    agent::current_session(&String::from_utf8_lossy(tail), kind)
}

/// The sessions current in other tabs: their last hook event, otherwise the session they were started to
/// resume.
pub fn open_sessions(open: &[OpenTab], kind: AgentKind) -> BTreeSet<String> {
    open.iter()
        .filter_map(|tab| {
            current_session(&tab.instance_id, kind)
                .or_else(|| tab.resume_id.clone().filter(|id| kind.is_session_id(id)))
        })
        .collect()
}

/// A running tracked tab of the same agent, for *(open in another tab)*.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenTab {
    pub instance_id: String,
    #[serde(default)]
    pub resume_id: Option<String>,
}

/// Creates the hook folder of a start (world-writable, so a container user with another UID can append; the
/// plugin directory above it is the owner's only) with Claude's settings layer; the reason when it could not.
pub fn create_folder(
    runner: &impl hole_core::cli::CliRunner,
    instance: &str,
    kind: AgentKind,
) -> Result<String, String> {
    // a leftover of the same instance ID may hold links a sandbox planted: start empty
    folders::remove_kind(runner, folders::Kind::Session, instance);
    let folder = folders::create(runner, folders::Kind::Session, instance)?;
    if kind == AgentKind::Claude
        && let Err(e) = fs::write_file(
            &format!("{folder}/{CLAUDE_SETTINGS_FILE}"),
            &agent::claude_settings(),
        )
    {
        folders::remove_kind(runner, folders::Kind::Session, instance);
        return Err(format!("the hook's settings could not be written: {e}"));
    }
    Ok(folder)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hole_core::hole::version::{CapabilityStatus, HoleVersion};
    use openidea_plugin::mock::MockHost;

    #[test]
    fn the_settings_page_wins_over_the_stored_answer() {
        let host = MockHost::install().with_capabilities(&["storage"]);
        assert_eq!(consent(AgentKind::Claude), Consent::Ask);
        set_consent(AgentKind::Claude, true).unwrap();
        assert_eq!(consent(AgentKind::Claude), Consent::Track);
        assert_eq!(consent(AgentKind::Codex), Consent::Ask);
        host.set_setting("trackClaudeSessions", "\"off\"");
        assert_eq!(consent(AgentKind::Claude), Consent::Off);
        host.set_setting("trackCodexSessions", "\"track\"");
        assert_eq!(consent(AgentKind::Codex), Consent::Track);
        host.set_setting("trackClaudeSessions", "\"ask\"");
        assert_eq!(consent(AgentKind::Claude), Consent::Track);
    }

    #[test]
    fn files_count_as_missing_once_the_call_runs_out_of_time() {
        let host = MockHost::install().with_capabilities(&["fs.read:/home/user/.claude"]);
        host.add_external_file("/home/user/.claude/a.jsonl", "x");
        let budget = Duration::from_secs(60);
        let fresh = HostFiles::new(None, Instant::now(), budget);
        assert_eq!(
            fresh.read("/home/user/.claude/a.jsonl").as_deref(),
            Some("x")
        );
        let late = HostFiles::new(None, Instant::now() - Duration::from_secs(55), budget);
        assert_eq!(late.read("/home/user/.claude/a.jsonl"), None);
        assert_eq!(late.list("/home/user/.claude"), None);
    }

    #[test]
    fn the_recheck_tells_what_the_new_probe_found() {
        let version = |major, minor| Some(HoleVersion::release(major, minor, 0));
        let supported = |v| HoleCapability::new(CapabilityStatus::Supported, "", v);
        assert_eq!(
            recheck_result(&supported(version(2, 8))),
            "Session tracking will be offered at the next start of Claude Code or Codex."
        );
        assert_eq!(
            recheck_result(&supported(version(2, 7))),
            "Still Hole 2.7.0."
        );
        assert_eq!(
            recheck_result(&HoleCapability::new(
                CapabilityStatus::NotFound,
                "Hole was not found.",
                None
            )),
            "Hole could not be checked: Hole was not found."
        );
    }

    #[test]
    fn the_current_session_is_the_last_event_of_the_hook() {
        let host = MockHost::install();
        let root = fs::plugin_dir().unwrap();
        let id = "0b7a2f2e-8c1d-4d5e-9f3a-1b2c3d4e5f60";
        host.add_external_file(
            &format!("{root}/session/abc123/events.jsonl"),
            &format!("{{\"session_id\":\"{id}\",\"source\":\"startup\"}}\n\n"),
        );
        assert_eq!(
            current_session("abc123", AgentKind::Claude).as_deref(),
            Some(id)
        );
        assert_eq!(current_session("zzz999", AgentKind::Claude), None);
        let open = [
            OpenTab {
                instance_id: "abc123".into(),
                resume_id: None,
            },
            OpenTab {
                instance_id: "zzz999".into(),
                resume_id: Some("1b7a2f2e-8c1d-4d5e-9f3a-1b2c3d4e5f60".into()),
            },
            OpenTab {
                instance_id: "yyy888".into(),
                resume_id: Some("not-a-session".into()),
            },
        ];
        assert_eq!(open_sessions(&open, AgentKind::Claude).len(), 2);
    }
}
