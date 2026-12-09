//! A start and its form: the Hole probe and poll, the start itself and the facts the form shows.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use hole_core::HOLE_PROGRAM;
use hole_core::agent::{self, AgentKind};
use hole_core::cli::CliRunner;
use hole_core::environment;
use hole_core::git::{self, Checkout};
use hole_core::hole::Hole;
use hole_core::hole::command::{SessionHook, StartMode, parse_agent_args};
use hole_core::hole::instance_id;
use hole_core::hole::start::SessionContext;
use hole_core::model::SandboxConfig;
use openidea_plugin::host;
use openidea_plugin::{LogLevel, NotificationLevel};

use super::{project_root, random_below};
use crate::folders;
use crate::host_runner::{CALL_BUDGET, TASK_BUDGET};
use crate::protocol::{
    CheckoutReply, DirectoryReply, Empty, Level, ListReply, PathReply, PrepareStartReply,
    ProbeReply, RootReply, TrackingReply, TrackingRequest, WorktreesReply, error_reply, reply,
};
use crate::sessions::{self, Consent, HostFiles};
use crate::{forms, hostfs};

pub(super) fn probe<R: CliRunner>(runner: impl Fn(Duration) -> R, id: &str) -> String {
    let capability = Hole::new(&runner(CALL_BUDGET)).probe();
    if !capability.is_supported() {
        host::log(
            LogLevel::Info,
            &format!(
                "Hole probe: {:?}: {}",
                capability.status, capability.message
            ),
        );
    }
    reply(id, &ProbeReply { capability })
}

pub(super) fn list<R: CliRunner>(
    runner: impl Fn(Duration) -> R,
    id: &str,
    instance_id: Option<String>,
) -> String {
    // the ID becomes a positional argument: never let it pass for an option
    if let Some(instance) = instance_id.as_deref().filter(|i| !instance_id::is_valid(i)) {
        return error_reply(id, &format!("Invalid instance ID '{instance}'"));
    }
    match Hole::new(&runner(CALL_BUDGET)).list(instance_id.as_deref()) {
        Ok(instances) => reply(id, &ListReply { instances }),
        Err(e) => {
            // the error names the command and the exit code, never the environment
            host::log(LogLevel::Warn, &e.to_string());
            error_reply(id, &e.to_string())
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn prepare_start<R: CliRunner>(
    runner: impl Fn(Duration) -> R,
    id: &str,
    started: Instant,
    config: SandboxConfig,
    mode: StartMode,
    restart: bool,
    tracking: Option<TrackingRequest>,
    inherited_env: Option<Vec<String>>,
) -> String {
    // the probe and `settings resolve` together may take longer than a call
    let _task = host::begin_task(
        if restart {
            "Restarting Hole sandbox"
        } else {
            "Starting Hole sandbox"
        },
        false,
    );
    let root = project_root();
    let runner = runner(TASK_BUDGET);
    let hole = Hole::new(&runner);
    // `~` and the agent's folder need the home directory, which only Hole can tell the component
    let home = if config.project_path.trim().starts_with('~') || tracking.is_some() {
        hole.home()
    } else {
        None
    };
    let mut paste_off = None;
    let mut tracked = None;
    let mut tracking_off = None;
    let prepared = hole.prepare_start_with(
        &config,
        mode,
        restart,
        root.as_deref(),
        home.as_deref(),
        |instance| match folders::create(&runner, folders::Kind::Paste, instance) {
            Ok(folder) => Some(folder),
            Err(reason) => {
                paste_off = Some(reason);
                None
            }
        },
        |context| {
            let request = tracking.as_ref()?;
            let kind = AgentKind::of(&config.agent)?;
            match track(
                &runner,
                started,
                context,
                kind,
                request,
                &config,
                home.as_deref(),
            ) {
                Ok((hook, reply)) => {
                    tracked = Some(reply);
                    Some(hook)
                }
                Err(reason) => {
                    tracking_off = reason;
                    None
                }
            }
        },
        &mut random_below,
    );
    match prepared {
        Ok(prepared) => reply(
            id,
            &PrepareStartReply {
                program: HOLE_PROGRAM.to_owned(),
                env: BTreeMap::from([("TERM".to_owned(), "xterm-256color".to_owned())]),
                shell_env: match inherited_env {
                    Some(names) => shell_env(&runner, &names.into_iter().collect()),
                    None => {
                        host::log(
                            LogLevel::Info,
                            "Sandbox starts without the login-shell variables: the tool window could not \
                             list its terminal's variables (printenv in a PTY)",
                        );
                        BTreeMap::new()
                    }
                },
                prepared,
                paste_off,
                tracking: tracked,
                tracking_off,
            },
        ),
        Err(refusal) => {
            // the body may quote a settings value: shown, never logged
            host::log(
                LogLevel::Info,
                &format!("Sandbox not started: {}", refusal.reason),
            );
            host::notify(NotificationLevel::Error, &refusal.title, &refusal.body);
            error_reply(id, refusal.reason)
        }
    }
}

/// The login-shell variables the page's PTY lacks; none when they cannot be read, so the start goes on as
/// it would without them. Only counts are logged: the values may be secrets.
fn shell_env(runner: &impl CliRunner, inherited: &BTreeSet<String>) -> BTreeMap<String, String> {
    match environment::read_missing(runner, inherited) {
        Ok(missing) => {
            host::log(
                LogLevel::Info,
                &format!(
                    "Sandbox start: {} login-shell variables added, {} left out (PTY limits); the terminal has {}",
                    missing.variables.len(),
                    missing.left_out,
                    inherited.len()
                ),
            );
            missing.variables
        }
        Err(e) => {
            host::log(
                LogLevel::Info,
                &format!("Sandbox starts without the login-shell variables: {e}"),
            );
            BTreeMap::new()
        }
    }
}

/// The session hook of a tracked start; `Err(Some(reason))` when the user wants it tracked but it cannot
/// be, `Err(None)` when the user does not want it tracked.
#[allow(clippy::too_many_arguments)]
fn track(
    runner: &impl CliRunner,
    started: Instant,
    context: &SessionContext<'_>,
    kind: AgentKind,
    request: &TrackingRequest,
    config: &SandboxConfig,
    home: Option<&str>,
) -> Result<(SessionHook, TrackingReply), Option<String>> {
    // the settings page may have turned it off since the tab started
    if sessions::consent(kind) != Consent::Track {
        return Err(None);
    }
    let home = home.ok_or("the plugin cannot tell your home directory".to_owned())?;
    let files = HostFiles::new(project_root(), started, TASK_BUDGET);
    let agent_home = agent::tracked_home(
        context.settings,
        kind,
        &parse_agent_args(&config.agent_args),
        context.debug,
        context.project_directory,
        home,
        &sessions::environment(home),
        &files,
    )?;
    let resume = agent::resume_id(&request.policy(kind.agent()), |session| {
        agent::has_conversation(&agent_home, context.project_directory, session, &files)
    });
    let folder = match sessions::create_folder(runner, context.instance_id, kind) {
        Ok(folder) => Some(folder),
        Err(reason) => {
            host::log(
                LogLevel::Info,
                &format!(
                    "Sandbox {} starts without its session hook: {reason}",
                    context.instance_id
                ),
            );
            None
        }
    };
    let reply = TrackingReply {
        agent: kind,
        resume_id: resume.clone(),
        hooked: folder.is_some(),
    };
    Ok((agent::session_hook(kind, folder, resume.as_deref()), reply))
}

pub(super) fn checkout<R: CliRunner>(
    runner: impl Fn(Duration) -> R,
    id: &str,
    directory: String,
) -> String {
    let runner = runner(CALL_BUDGET);
    let checkout = match git::list(&runner, &directory) {
        Ok(worktrees) => {
            // git prints physical paths: the root's repository is asked, not compared by path
            let own = project_root()
                .and_then(|root| git::list(&runner, &root).ok())
                .unwrap_or_default();
            git::checkout(&worktrees, &directory, &own)
        }
        // outside git, git missing or not permitted: the folder name is shown
        Err(_) => Checkout::None,
    };
    reply(id, &CheckoutReply { checkout })
}

pub(super) fn worktrees<R: CliRunner>(runner: impl Fn(Duration) -> R, id: &str) -> String {
    let project_root = project_root();
    let worktrees = project_root
        .as_deref()
        .and_then(|root| git::list(&runner(CALL_BUDGET), root).ok())
        .unwrap_or_default();
    reply(
        id,
        &WorktreesReply {
            project_root,
            worktrees,
        },
    )
}

pub(super) fn project_root_reply(id: &str) -> String {
    reply(
        id,
        &RootReply {
            project_root: project_root(),
        },
    )
}

pub(super) fn form_checks<R: CliRunner>(
    runner: impl Fn(Duration) -> R,
    id: &str,
    config: SandboxConfig,
) -> String {
    reply(
        id,
        &forms::checks(&runner(CALL_BUDGET), &config, project_root().as_deref()),
    )
}

pub(super) fn preview(id: &str, config: SandboxConfig) -> String {
    let root = openidea_plugin::host::fs::plugin_dir().ok();
    reply(id, &forms::preview(&config, root.as_deref()))
}

pub(super) fn pick_directory(id: &str, title: String, initial: Option<String>) -> String {
    match host::pick_directory(&title, initial.as_deref()) {
        Ok(path) => reply(id, &PathReply { path }),
        Err(e) => error_reply(id, &e.to_string()),
    }
}

pub(super) fn is_directory(id: &str, path: String) -> String {
    let directory = hostfs::stat(&path, project_root().as_deref()).is_directory();
    reply(id, &DirectoryReply { directory })
}

pub(super) fn notify(id: &str, level: Level, title: String, body: String) -> String {
    let level = match level {
        Level::Info => NotificationLevel::Info,
        Level::Warning => NotificationLevel::Warning,
        Level::Error => NotificationLevel::Error,
    };
    host::notify(level, &title, &body);
    reply(id, &Empty {})
}
