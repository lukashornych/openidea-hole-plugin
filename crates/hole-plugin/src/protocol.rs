//! The messages between the pages and the code, mirrored in `web-src/src/protocol.ts`; both test suites
//! parse the fixtures in `tests/protocol/`, so the two definitions cannot drift.
//!
//! The page channel also carries the host's own protocols keyed by `op` (`pty-spawn`, `pty-data`, …), so
//! a plugin message never has an `op` key: it is `{"hole": 1, "kind": "request" | "reply" | "event",
//! "id"?, "type"?, …}`, and anything without `"hole": 1` is not the plugin's.

use std::collections::BTreeMap;

use hole_core::git::{Checkout, Worktree};
use hole_core::hole::command::StartMode;
use hole_core::hole::settings::{Scope, SettingsFile};
use hole_core::hole::start::PreparedStart;
use hole_core::hole::version::HoleCapability;
use hole_core::model::{InstanceInfo, NetworkSetting, SandboxConfig};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The protocol version every plugin message carries as `hole`.
pub const VERSION: u64 = 1;

/// A request of a page: `{"hole": 1, "kind": "request", "id": "…", "type": "…", …}`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct RequestMessage {
    /// Correlates the reply with the request; chosen by the page.
    pub id: String,
    #[serde(flatten)]
    pub request: Request,
}

/// What a page asks the code for.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Request {
    /// Probe Hole with `hole version`. Reply: [`ProbeReply`].
    Probe,
    /// `hole list --json --no-gc [instanceId]`. Reply: [`ListReply`].
    #[serde(rename_all = "camelCase")]
    List {
        #[serde(default)]
        instance_id: Option<String>,
    },
    /// Probe Hole, resolve the settings and build `hole start` for the page to run in a terminal.
    /// Reply: [`PrepareStartReply`]. A failure is always shown to the user by the code (a notification);
    /// the error reply only tells the page that nothing may start.
    #[serde(rename_all = "camelCase")]
    PrepareStart {
        config: SandboxConfig,
        mode: StartMode,
        /// A restart of an existing tab (only the texts differ).
        #[serde(default)]
        restart: bool,
        /// Track the agent's session, and which session to start in; absent for an untracked start.
        #[serde(default)]
        tracking: Option<TrackingRequest>,
        /// The variable names a PTY of the page has (its `printenv`); absent when the page could not tell,
        /// and then nothing is added to the PTY's environment.
        #[serde(default)]
        inherited_env: Option<Vec<String>>,
    },
    /// Whether a start asks the consent question or offers the agent's sessions. Reply:
    /// [`SessionOfferReply`].
    SessionOffer {
        config: SandboxConfig,
        mode: StartMode,
        /// The running tracked tabs of the project, for *(open in another tab)*.
        #[serde(default)]
        open: Vec<crate::sessions::OpenTab>,
    },
    /// Stores the answer to the consent question. Reply: no payload.
    SetConsent { agent: String, track: bool },
    /// *Don't show again* on the notice for an older Hole. Reply: no payload.
    DismissOlderHole,
    /// *I have updated* on the notice for an older Hole: probes again. Reply: [`RecheckReply`].
    RecheckHole,
    /// The git checkout a sandbox's project directory lies in. Reply: [`CheckoutReply`].
    Checkout { directory: String },
    /// Where a Hole settings file is (`hole settings get`). Reply: [`SettingsFileReply`]; a failure has been
    /// shown to the user.
    #[serde(rename_all = "camelCase")]
    SettingsFile {
        scope: Scope,
        project_directory: String,
    },
    /// Creates a missing settings file from Hole's template, then answers like `settingsFile`.
    #[serde(rename_all = "camelCase")]
    CreateSettingsFile {
        scope: Scope,
        project_directory: String,
    },
    /// Opens a file: inside the IDE project in an editor, otherwise in the system's editor, otherwise its
    /// path goes to the clipboard. Reply: [`OpenFileReply`].
    OpenFile {
        path: String,
        /// 1-based line and column of a `path:line:column` link; a file outside the project opens without them.
        #[serde(default)]
        line: Option<u32>,
        #[serde(default)]
        column: Option<u32>,
    },
    /// Opens a web link of the sandbox output in the browser, otherwise copies it. Reply: no payload; an error
    /// for anything but an `http(s)` URL.
    OpenUrl { url: String },
    /// A program in a sandbox wrote text to the clipboard (OSC 52). Reply: no payload; the status bar says
    /// what happened.
    CopyFromSandbox { text: String, title: String },
    /// A program in a sandbox wrote clipboard text over the limit; the status bar says so. Reply: no payload.
    CopyTooLarge { title: String },
    /// A pasted image for a sandbox: PNG bytes in base64, named by the page. Reply: [`PathReply`] with the
    /// path in the sandbox; an error with the reason.
    #[serde(rename_all = "camelCase")]
    PasteImage {
        instance_id: String,
        name: String,
        data: String,
    },
    /// The program of an instance has ended: its folders go, after the session its hook reported last was
    /// read (with `agent`). Reply: [`CleanupReply`].
    #[serde(rename_all = "camelCase")]
    CleanupFolders {
        instance_id: String,
        #[serde(default)]
        agent: Option<String>,
    },
    /// Removes folders of instances that are gone (the tool window's page loaded). Reply: no payload.
    SweepFolders,
    /// What absolute paths are, as far as the plugin may tell: `file`, `directory` or `null`. Reply:
    /// [`PathStatesReply`].
    PathStates { paths: Vec<String> },
    /// Copies text to the clipboard. Reply: no payload; an error when the plugin may not.
    Copy { text: String },
    /// The IDE project root and its git worktrees (not prunable). Reply: [`WorktreesReply`].
    Worktrees,
    /// What the sandbox form shows and validates. Reply: `crate::forms::FormChecks`.
    FormChecks { config: SandboxConfig },
    /// The command preview of the sandbox form. Reply: `crate::forms::Preview`.
    Preview { config: SandboxConfig },
    /// The IDE's folder chooser (blocks the plugin until answered). Reply: [`PathReply`].
    PickDirectory {
        title: String,
        #[serde(default)]
        initial: Option<String>,
    },
    /// Whether a path is a directory, as far as the plugin may tell. Reply: [`DirectoryReply`].
    IsDirectory { path: String },
    /// The stored favourites of this project and of all projects, as stored. Reply: [`FavouritesReply`].
    Favourites,
    /// Stores the favourites; every Hole page of the window hears `favouritesChanged`. Reply: no payload.
    SaveFavourites { project: Value, global: Value },
    /// The recent external folders, as stored. Reply: [`FoldersReply`].
    RecentFolders,
    /// Stores the recent external folders. Reply: no payload.
    SaveRecentFolders { folders: Value },
    /// Opens one of the plugin's dialogs with a state it reads with `dialogState`. Reply: no payload.
    OpenDialog {
        dialog: String,
        #[serde(default)]
        state: Value,
    },
    /// The state a dialog was opened with. Reply: [`StateReply`].
    DialogState { dialog: String },
    /// A dialog asks the tool window to start a sandbox: the code passes it on as the event
    /// `startSandbox`. Reply: no payload.
    StartSandbox {
        config: SandboxConfig,
        mode: StartMode,
        /// The token of the tool window that opened the dialog: every window's tool window hears the event,
        /// and only that one starts the sandbox.
        #[serde(default)]
        origin: Option<String>,
    },
    /// Picks a folder with the IDE's chooser, records it as a recent external folder and asks the tool
    /// window to start the favourite there — all in the code, because the location popup closes when the
    /// chooser takes the focus. Reply: [`PathReply`] (none when dismissed).
    StartInPickedFolder {
        title: String,
        config: SandboxConfig,
        mode: StartMode,
        #[serde(default)]
        origin: Option<String>,
    },
    /// The IDE project root, without asking git. Reply: [`RootReply`].
    ProjectRoot,
    /// `hole modify` of a running sandbox (inside a task). Reply: [`ModifyReply`].
    #[serde(rename_all = "camelCase")]
    Modify {
        operation: ModifyOperation,
        project_directory: String,
        instance_id: String,
        setting: NetworkSetting,
        #[serde(default)]
        values: Vec<String>,
    },
    /// The entries of a network setting in both settings files and the profile. Reply:
    /// `crate::settings_files::NetworkFiles`.
    #[serde(rename_all = "camelCase")]
    NetworkFiles {
        project_directory: String,
        setting: NetworkSetting,
        #[serde(default)]
        agent_spec: Option<String>,
    },
    /// Appends entries to (`remove: false`) or removes them from (`remove: true`) the top-level setting
    /// of a settings file. Reply: no payload; an error with the reason.
    #[serde(rename_all = "camelCase")]
    EditEntries {
        scope: Scope,
        project_directory: String,
        setting: NetworkSetting,
        values: Vec<String>,
        #[serde(default)]
        remove: bool,
    },
    /// The libraries of both settings files and of the profile. Reply:
    /// `crate::settings_files::LibraryFiles`.
    #[serde(rename_all = "camelCase")]
    LibraryFiles {
        project_directory: String,
        #[serde(default)]
        agent_spec: Option<String>,
    },
    /// Adds, changes or removes a library of a settings file. Reply: no payload; an error with the reason.
    #[serde(rename_all = "camelCase")]
    EditLibrary {
        scope: Scope,
        project_directory: String,
        /// Not `kind`: that key is the envelope's.
        edit: LibraryEditKind,
        host_path: String,
        #[serde(default)]
        mount_path: String,
        #[serde(default)]
        read_write: bool,
    },
    /// When the dialog closes, the tool window asks to restart the sandbox (`instanceId`, or none). Reply: no
    /// payload.
    #[serde(rename_all = "camelCase")]
    OfferRestartOnClose {
        dialog: String,
        #[serde(default)]
        instance_id: Option<String>,
    },
    /// A small state a page keeps across its openings (e.g. a dialog's per-instance marks). The key is
    /// `[a-z0-9/-]`, at most 128 characters. Reply: [`StateReply`].
    PageState { key: String },
    /// Stores a page state; `null` removes it. Reply: no payload.
    SavePageState { key: String, value: Value },
    /// Show a notification in the window. Reply: no payload.
    Notify {
        level: Level,
        title: String,
        body: String,
    },
    /// The Send to Agent dialog sends a note: the tool window `origin` types it into the tab of `instanceId`.
    /// Reply: no payload. A malformed one is answered without the parser's message (it could quote the note).
    #[serde(rename_all = "camelCase")]
    SendNote {
        origin: String,
        instance_id: String,
        references: Vec<NoteReference>,
        note: String,
    },
}

/// What a note refers to: the lines of a file (1-based, `firstLine <= lastLine`; also the intention's `data`), or
/// a whole file or folder (no lines; a folder's path ends with `/`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteReference {
    pub file: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_line: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_line: Option<u32>,
}

/// The event of the intention and of *Send to Hole…*: the tool window of the IDE window whose project is
/// `projectRoot` opens the Send to Agent dialog. Without a project, the tool window `origin` (the one used last)
/// does; without a token every tool window does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteRequested {
    pub project_root: Option<String>,
    pub origin: Option<String>,
    pub references: Vec<NoteReference>,
}

/// The event of the dialog's *Send*: the tool window `origin` types the note into the tab of `instanceId`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SendNote {
    pub origin: String,
    pub instance_id: String,
    pub references: Vec<NoteReference>,
    pub note: String,
}

/// What a [`Request::Modify`] does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ModifyOperation {
    List,
    ListBlocked,
    Add,
    Remove,
}

/// What a [`Request::EditLibrary`] does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LibraryEditKind {
    Add,
    Change,
    Remove,
}

/// The reply to [`Request::Modify`]: the entries or blocked names, or Hole's failure.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ModifyReply {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entries: Option<Vec<hole_core::model::NetworkEntry>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocked: Option<Vec<hole_core::model::BlockedName>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure: Option<hole_core::hole::modify::ModifyError>,
}

/// The level of a notification.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Level {
    Info,
    Warning,
    Error,
}

/// The reply to [`Request::Probe`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ProbeReply {
    pub capability: HoleCapability,
}

/// The reply to [`Request::List`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ListReply {
    pub instances: Vec<InstanceInfo>,
}

/// The reply to [`Request::PrepareStart`]: the program, arguments and added environment of the terminal.
#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrepareStartReply {
    pub program: String,
    /// Variables added to the terminal's environment; none, as the IDE sets `TERM` itself and refuses a
    /// name its own environment has (an IDE launched from a shell has `TERM`).
    pub env: BTreeMap<String, String>,
    /// The login-shell variables the PTY lacks, added to `env`. They may hold secrets: never logged or kept.
    pub shell_env: BTreeMap<String, String>,
    #[serde(flatten)]
    pub prepared: PreparedStart,
    /// Why the sandbox starts without image paste although it is on (told once, at the first paste).
    pub paste_off: Option<String>,
    /// The session tracking of the start, `None` when it is not tracked.
    pub tracking: Option<TrackingReply>,
    /// Why a start the user wants tracked is not (shown in the tab).
    pub tracking_off: Option<String>,
}

/// Which session a tracked start begins in.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "policy", rename_all = "camelCase")]
pub enum TrackingRequest {
    New,
    #[serde(rename_all = "camelCase")]
    Resume {
        session_id: String,
    },
    /// A restart: the session the exited attempt was running, when it can be resumed.
    #[serde(rename_all = "camelCase")]
    Continue {
        #[serde(default)]
        exited_session: Option<String>,
        #[serde(default)]
        exited_resume_failed: bool,
        /// The attempt still runs: the session its hook reported last wins over `exited_session`.
        #[serde(default)]
        running_instance: Option<String>,
    },
}

impl TrackingRequest {
    /// The policy of a start of `kind_agent`; a running attempt's last hook event is read here.
    pub fn policy(&self, kind_agent: &str) -> hole_core::agent::ResumePolicy {
        use hole_core::agent::ResumePolicy;
        match self {
            Self::New => ResumePolicy::New,
            Self::Resume { session_id } => ResumePolicy::Resume(session_id.clone()),
            Self::Continue {
                exited_session,
                exited_resume_failed,
                running_instance,
            } => {
                let running = running_instance.as_deref().and_then(|instance| {
                    hole_core::agent::AgentKind::of(kind_agent)
                        .and_then(|kind| crate::sessions::current_session(instance, kind))
                });
                ResumePolicy::Continue {
                    exited_session: running.or_else(|| exited_session.clone()),
                    exited_resume_failed: *exited_resume_failed,
                }
            }
        }
    }
}

/// The tracking of a prepared start.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackingReply {
    pub agent: hole_core::agent::AgentKind,
    /// The session the start resumes, `None` for a new one.
    pub resume_id: Option<String>,
    /// The hook folder was made: the start reports its sessions.
    pub hooked: bool,
}

/// The reply to [`Request::SessionOffer`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum SessionOfferReply {
    /// Nothing to ask: the start is not tracked. `reason` is told when the user wants tracking;
    /// `older_hole` asks the page to show the notice for an older Hole.
    #[serde(rename_all = "camelCase")]
    Off {
        reason: Option<String>,
        older_hole: bool,
    },
    /// Ask the consent question first.
    Consent {
        agent: hole_core::agent::AgentKind,
        question: String,
        reason: String,
    },
    /// The agent's sessions of the project, newest first.
    #[serde(rename_all = "camelCase")]
    Offer {
        agent: hole_core::agent::AgentKind,
        sessions: Vec<hole_core::agent::SessionSummary>,
        open_elsewhere: Vec<String>,
    },
}

/// The reply to [`Request::CleanupFolders`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupReply {
    pub last_session: Option<String>,
}

/// The reply to [`Request::RecheckHole`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecheckReply {
    pub supported: bool,
    pub text: String,
}

/// The reply to [`Request::PathStates`], in the order of the request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PathStatesReply {
    pub states: Vec<Option<&'static str>>,
}

impl std::fmt::Debug for PrepareStartReply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // the arguments hold the agent arguments, which may hold secrets
        write!(f, "PrepareStartReply({:?})", self.prepared)
    }
}

/// The reply to [`Request::Checkout`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CheckoutReply {
    pub checkout: Checkout,
}

/// The reply to [`Request::SettingsFile`] and [`Request::CreateSettingsFile`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SettingsFileReply {
    pub file: SettingsFile,
}

/// How [`Request::OpenFile`] opened the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Opened {
    /// In an editor of the IDE.
    Editor,
    /// In the system's editor.
    External,
    /// Its path is on the clipboard.
    Copied,
    /// Not at all (a notification said why).
    No,
}

/// The reply to [`Request::OpenFile`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OpenFileReply {
    pub opened: Opened,
}

/// The reply to [`Request::Worktrees`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreesReply {
    pub project_root: Option<String>,
    pub worktrees: Vec<Worktree>,
}

/// The reply to [`Request::ProjectRoot`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RootReply {
    pub project_root: Option<String>,
}

/// The reply to [`Request::PickDirectory`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PathReply {
    pub path: Option<String>,
}

/// The reply to [`Request::IsDirectory`]: `None` when the plugin may not tell.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DirectoryReply {
    pub directory: Option<bool>,
}

/// The reply to [`Request::Favourites`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FavouritesReply {
    pub project: Value,
    pub global: Value,
}

/// The reply to [`Request::RecentFolders`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FoldersReply {
    pub folders: Value,
}

/// The reply to [`Request::DialogState`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StateReply {
    pub state: Value,
}

/// An event of the code to a page: `{"hole": 1, "kind": "event", "type", …payload}`.
pub fn event(kind: &str, payload: &impl Serialize) -> String {
    let mut message = Map::new();
    message.insert("hole".into(), Value::from(VERSION));
    message.insert("kind".into(), Value::String("event".into()));
    message.insert("type".into(), Value::String(kind.to_owned()));
    if let Ok(Value::Object(fields)) = serde_json::to_value(payload) {
        message.extend(fields);
    }
    Value::Object(message).to_string()
}

/// The event of *Hole: Start Favourite…*: the tool window whose token is `origin` (the one used last) shows its
/// favourites popup; without a token every tool window does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ShowFavourites {
    pub origin: Option<String>,
}

/// A reply without a payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Empty {}

/// What a message of a page is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Incoming {
    /// A request the code answers.
    Request(RequestMessage),
    /// A plugin request the code cannot read: answered with an error when it carries an id.
    Malformed { id: Option<String>, error: String },
    /// Not a plugin request (a host protocol message, a reply, an event): ignored.
    Ignored,
}

/// Classifies a message a page sent.
pub fn parse_incoming(text: &str) -> Incoming {
    let Ok(Value::Object(message)) = serde_json::from_str::<Value>(text) else {
        return Incoming::Ignored;
    };
    if message.get("hole").and_then(Value::as_u64) != Some(VERSION)
        || message.get("kind").and_then(Value::as_str) != Some("request")
    {
        return Incoming::Ignored;
    }
    let id = message.get("id").and_then(Value::as_str).map(str::to_owned);
    let message_type = message
        .get("type")
        .and_then(Value::as_str)
        .map(str::to_owned);
    match serde_json::from_value::<RequestMessage>(Value::Object(message)) {
        Ok(request) => Incoming::Request(request),
        // serde's message can quote a value of the request (agent arguments): it is never logged
        Err(_) if message_type.as_deref() == Some("sendNote") => Incoming::Malformed {
            id,
            error: "Malformed request".into(),
        },
        Err(e) => Incoming::Malformed {
            id,
            error: format!("Malformed request: {e}"),
        },
    }
}

/// A successful reply: `{"hole": 1, "kind": "reply", "id", "ok": true, …payload}`.
pub fn reply(id: &str, payload: &impl Serialize) -> String {
    let mut message = envelope(id, true);
    if let Ok(Value::Object(fields)) = serde_json::to_value(payload) {
        message.extend(fields);
    }
    Value::Object(message).to_string()
}

/// A failed reply: `{"hole": 1, "kind": "reply", "id", "ok": false, "error"}`.
pub fn error_reply(id: &str, error: &str) -> String {
    let mut message = envelope(id, false);
    message.insert("error".into(), Value::String(error.to_owned()));
    Value::Object(message).to_string()
}

fn envelope(id: &str, ok: bool) -> Map<String, Value> {
    let mut message = Map::new();
    message.insert("hole".into(), Value::from(VERSION));
    message.insert("kind".into(), Value::String("reply".into()));
    message.insert("id".into(), Value::String(id.to_owned()));
    message.insert("ok".into(), Value::Bool(ok));
    message
}

#[cfg(test)]
mod tests {
    use super::*;
    use hole_core::agent::AgentKind;
    use hole_core::hole::version::{CapabilityStatus, HoleVersion};
    use hole_core::model::{InstanceFlags, InstanceStatus};
    use std::path::Path;

    fn fixture(name: &str) -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/protocol")
            .join(name);
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    fn json(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn the_show_favourites_event_matches_its_fixture() {
        let event = event(
            "showFavourites",
            &ShowFavourites {
                origin: Some("tw2".into()),
            },
        );
        assert_eq!(json(&event), json(&fixture("show-favourites-event.json")));
    }

    #[test]
    fn request_fixtures_parse() {
        assert_eq!(
            parse_incoming(&fixture("probe-request.json")),
            Incoming::Request(RequestMessage {
                id: "1".into(),
                request: Request::Probe
            })
        );
        assert_eq!(
            parse_incoming(&fixture("list-request.json")),
            Incoming::Request(RequestMessage {
                id: "2".into(),
                request: Request::List { instance_id: None }
            })
        );
        assert_eq!(
            parse_incoming(
                r#"{"hole": 1, "kind": "request", "id": "3", "type": "list", "instanceId": "r8tq2c"}"#
            ),
            Incoming::Request(RequestMessage {
                id: "3".into(),
                request: Request::List {
                    instance_id: Some("r8tq2c".into())
                }
            })
        );
    }

    #[test]
    fn start_and_notify_fixtures_parse() {
        let Incoming::Request(RequestMessage {
            id,
            request:
                Request::PrepareStart {
                    config,
                    mode,
                    restart,
                    tracking,
                    inherited_env,
                },
        }) = parse_incoming(&fixture("prepare-start-request.json"))
        else {
            panic!("expected prepareStart");
        };
        assert_eq!(id, "3");
        assert_eq!((mode, restart), (StartMode::Agent, false));
        assert_eq!(
            inherited_env,
            Some(vec!["HOME".to_owned(), "PATH".to_owned()])
        );
        assert_eq!(config.agent_spec(), "claude:research");
        assert_eq!(config.libraries[0].to_argument(), "~/lib:rw");
        assert_eq!(config.agent_args, "--model opus");
        assert_eq!(
            tracking.unwrap().policy("claude"),
            hole_core::agent::ResumePolicy::Continue {
                exited_session: Some(SESSION.into()),
                exited_resume_failed: false
            }
        );
        assert_eq!(
            parse_incoming(&fixture("notify-request.json")),
            Incoming::Request(RequestMessage {
                id: "4".into(),
                request: Request::Notify {
                    level: Level::Warning,
                    title: "Hole sandbox not started".into(),
                    body: "At most 8 sandboxes can run in one window.".into()
                }
            })
        );
        let args: Vec<String> = [
            "start",
            "claude:research",
            ".",
            "--library",
            "~/lib:rw",
            "--library",
            "/home/user/plugin data/paste/r8tq2c:/tmp/hole-idea-paste",
            "--library",
            "/home/user/plugin data/session/r8tq2c:/tmp/hole-idea-session:rw",
            "--instance-id",
            "r8tq2c",
            "--",
            "--model",
            "opus",
            "--settings",
            "/tmp/hole-idea-session/claude-settings.json",
            "--resume",
            SESSION,
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
        assert_eq!(
            json(&reply(
                "3",
                &PrepareStartReply {
                    program: "hole".into(),
                    env: BTreeMap::new(),
                    shell_env: BTreeMap::from([(
                        "PROJECT_PATH".to_owned(),
                        "/home/user/demo".to_owned()
                    )]),
                    prepared: PreparedStart {
                        instance_id: "r8tq2c".into(),
                        args,
                        project_directory: Some("/home/user/demo".into()),
                        paste_folder: Some("/home/user/plugin data/paste/r8tq2c".into()),
                    },
                    paste_off: None,
                    tracking: Some(TrackingReply {
                        agent: AgentKind::Claude,
                        resume_id: Some(SESSION.into()),
                        hooked: true,
                    }),
                    tracking_off: None,
                }
            )),
            json(&fixture("prepare-start-reply.json"))
        );
    }

    const SESSION: &str = "6f1c2d3e-4a5b-4c6d-8e7f-001122334455";

    #[test]
    fn session_fixtures() {
        let Incoming::Request(RequestMessage {
            request: Request::SessionOffer { config, mode, open },
            ..
        }) = parse_incoming(&fixture("session-offer-request.json"))
        else {
            panic!("expected sessionOffer");
        };
        assert_eq!((config.agent.as_str(), mode), ("claude", StartMode::Agent));
        assert_eq!(open[0].instance_id, "k3m9xz");
        assert_eq!(
            json(&reply(
                "7",
                &SessionOfferReply::Offer {
                    agent: AgentKind::Claude,
                    sessions: vec![hole_core::agent::SessionSummary {
                        id: SESSION.into(),
                        title: Some("Fix the cart total".into()),
                        first_prompt: "The cart total ignores discounts".into(),
                        git_branch: Some("main".into()),
                        last_activity: 1_765_190_000,
                    }],
                    open_elsewhere: vec![],
                }
            )),
            json(&fixture("session-offer-reply.json"))
        );
        assert_eq!(
            json(&reply(
                "8",
                &CleanupReply {
                    last_session: Some(SESSION.into())
                }
            )),
            json(&fixture("cleanup-reply.json"))
        );
    }

    #[test]
    fn header_fixtures() {
        assert_eq!(
            parse_incoming(&fixture("open-url-request.json")),
            Incoming::Request(RequestMessage {
                id: "8".into(),
                request: Request::OpenUrl {
                    url: "https://example.com/docs?page=2#top".into()
                }
            })
        );
        assert_eq!(
            parse_incoming(&fixture("settings-file-request.json")),
            Incoming::Request(RequestMessage {
                id: "6".into(),
                request: Request::SettingsFile {
                    scope: Scope::Project,
                    project_directory: "/home/user/demo".into()
                }
            })
        );
        assert_eq!(
            json(&reply(
                "6",
                &SettingsFileReply {
                    file: SettingsFile {
                        path: "/home/user/demo/.hole/settings.json".into(),
                        exists: false
                    }
                }
            )),
            json(&fixture("settings-file-reply.json"))
        );
        assert_eq!(
            json(&reply(
                "5",
                &CheckoutReply {
                    checkout: Checkout::ExternalWorktree
                }
            )),
            json(&fixture("checkout-reply.json"))
        );
        assert_eq!(
            json(&reply(
                "7",
                &OpenFileReply {
                    opened: Opened::Copied
                }
            )),
            json(&fixture("open-file-reply.json"))
        );
    }

    #[test]
    fn reply_fixtures_are_what_the_code_sends() {
        assert_eq!(
            json(&reply(
                "1",
                &ProbeReply {
                    capability: HoleCapability::new(
                        CapabilityStatus::Supported,
                        "",
                        Some(HoleVersion::RESOLVE)
                    )
                }
            )),
            json(&fixture("probe-reply.json"))
        );
        let instance = InstanceInfo {
            instance_id: "r8tq2c".into(),
            instance_name: "demo-r8tq2c".into(),
            status: InstanceStatus::Running,
            agent: "claude".into(),
            profile: "research".into(),
            project_path: "/home/user/demo".into(),
            project_name: "demo".into(),
            started_at: Some("2026-10-21T10:14:03+02:00".into()),
            uptime_seconds: 754,
            docker: false,
            networks: vec!["hole-demo-r8tq2c_sandbox".into()],
            settings: vec!["global(~/.hole/settings.json)".into(), "project".into()],
            settings_files: vec!["/home/user/.hole/settings.json".into()],
            flags: InstanceFlags {
                debug: true,
                ..InstanceFlags::default()
            },
            pid: 48211,
            version: "2.8.0".into(),
            runtime_entry_count: 2,
        };
        assert_eq!(
            json(&reply(
                "2",
                &ListReply {
                    instances: vec![instance]
                }
            )),
            json(&fixture("list-reply.json"))
        );
        assert_eq!(
            json(&error_reply("2", "`hole list --json` failed")),
            json(&fixture("error-reply.json"))
        );
    }

    fn reference() -> NoteReference {
        NoteReference {
            file: "/home/user/demo/src/main.rs".into(),
            first_line: Some(12),
            last_line: Some(18),
        }
    }

    #[test]
    fn note_fixtures_parse_and_match() {
        assert_eq!(
            json(&event(
                "noteRequested",
                &NoteRequested {
                    project_root: Some("/home/user/demo".into()),
                    origin: Some("a1b2c3d4e5f6".into()),
                    references: vec![reference()]
                }
            )),
            json(&fixture("note-requested-event.json"))
        );
        let whole = |file: &str| NoteReference {
            file: file.into(),
            first_line: None,
            last_line: None,
        };
        assert_eq!(
            json(&event(
                "noteRequested",
                &NoteRequested {
                    project_root: Some("/home/user/demo".into()),
                    origin: None,
                    references: vec![
                        whole("/home/user/demo/src/main.rs"),
                        whole("/home/user/demo/docs/")
                    ]
                }
            )),
            json(&fixture("note-requested-files-event.json"))
        );
        let note = "Why does this loop\nnever end?";
        assert_eq!(
            parse_incoming(&fixture("send-note-request.json")),
            Incoming::Request(RequestMessage {
                id: "9".into(),
                request: Request::SendNote {
                    origin: "a1b2c3d4e5f6".into(),
                    instance_id: "r8tq2c".into(),
                    references: vec![reference()],
                    note: note.into()
                }
            })
        );
        assert_eq!(
            json(&event(
                "sendNote",
                &SendNote {
                    origin: "a1b2c3d4e5f6".into(),
                    instance_id: "r8tq2c".into(),
                    references: vec![reference()],
                    note: note.into()
                }
            )),
            json(&fixture("send-note-event.json"))
        );
    }

    #[test]
    fn a_malformed_note_is_not_quoted() {
        let Incoming::Malformed { id, error } = parse_incoming(
            r#"{"hole": 1, "kind": "request", "id": "9", "type": "sendNote", "instanceId": "r8tq2c", "note": "secret", "reference": "secret"}"#,
        ) else {
            panic!("expected Malformed");
        };
        assert_eq!(
            (id.as_deref(), error.as_str()),
            (Some("9"), "Malformed request")
        );
    }

    #[test]
    fn messages_that_are_not_plugin_requests_are_ignored() {
        for text in [
            "not json",
            "[]",
            r#"{"op": "pty-data", "data": "x"}"#,
            r#"{"hole": 2, "kind": "request", "id": "1", "type": "probe"}"#,
            r#"{"hole": 1, "kind": "reply", "id": "1", "ok": true}"#,
        ] {
            assert_eq!(parse_incoming(text), Incoming::Ignored, "{text}");
        }
    }

    #[test]
    fn unreadable_requests_are_malformed() {
        let Incoming::Malformed { id, error } =
            parse_incoming(r#"{"hole": 1, "kind": "request", "id": "7", "type": "nope"}"#)
        else {
            panic!("expected Malformed");
        };
        assert_eq!(id.as_deref(), Some("7"));
        assert!(error.starts_with("Malformed request"), "{error}");
        assert!(matches!(
            parse_incoming(r#"{"hole": 1, "kind": "request", "type": "probe"}"#),
            Incoming::Malformed { id: None, .. }
        ));
    }
}
