//! Session tracking (the offer, the consent, the older-Hole notice) and the per-instance folders.

use std::time::{Duration, Instant};

use hole_core::agent::{self, AgentHome, AgentKind};
use hole_core::cli::CliRunner;
use hole_core::hole::Hole;
use hole_core::hole::command::{StartMode, parse_agent_args};
use hole_core::hole::locator::resolve_project_directory;
use hole_core::model::SandboxConfig;
use openidea_plugin::host;

use super::project_root;
use crate::folders;
use crate::host_runner::{CALL_BUDGET, TASK_BUDGET};
use crate::protocol::{CleanupReply, Empty, RecheckReply, SessionOfferReply, error_reply, reply};
use crate::sessions::{self, Consent, HostFiles};

pub(super) fn offer<R: CliRunner>(
    runner: impl Fn(Duration) -> R,
    id: &str,
    started: Instant,
    config: SandboxConfig,
    mode: StartMode,
    open: Vec<sessions::OpenTab>,
) -> String {
    let _task = host::begin_task("Listing agent sessions", false);
    let offer = session_offer(&runner(TASK_BUDGET), started, &config, mode, &open);
    reply(id, &offer)
}

/// Whether a start asks the consent question or offers the agent's sessions (see [`SessionOfferReply`]).
fn session_offer(
    runner: &impl CliRunner,
    started: Instant,
    config: &SandboxConfig,
    mode: StartMode,
    open: &[sessions::OpenTab],
) -> SessionOfferReply {
    let off = |reason: Option<String>| SessionOfferReply::Off {
        reason,
        older_hole: false,
    };
    let Some(kind) = AgentKind::of(&config.agent) else {
        return off(None);
    };
    let consent = sessions::consent(kind);
    if mode == StartMode::Debug || consent == Consent::Off {
        return off(None);
    }
    let hole = Hole::new(runner);
    let capability = hole.probe();
    if !capability.supports_resolve() {
        return SessionOfferReply::Off {
            reason: None,
            older_hole: capability.is_supported() && !sessions::older_hole_dismissed(),
        };
    }
    let wanted = |reason: String| off((consent == Consent::Track).then_some(reason));
    let user_args = parse_agent_args(&config.agent_args);
    let (Some(root), Some(home)) = (project_root(), hole.home()) else {
        return wanted("the plugin cannot tell the project or your home directory".into());
    };
    let Some(directory) = resolve_project_directory(&root, &config.project_path, &home) else {
        return off(None);
    };
    // a refusal is reported by the start that follows
    let Ok(settings) = hole.resolve_settings(&config.agent_spec(), &directory) else {
        return off(None);
    };
    let files = HostFiles::new(Some(root), started, TASK_BUDGET);
    let environment = sessions::environment(&home);
    // the question is asked whenever there is something to track, also when these arguments conflict
    if consent == Consent::Ask {
        return match AgentHome::find(&settings, kind, &directory, &home, &environment, &files) {
            Some(_) => SessionOfferReply::Consent {
                agent: kind,
                question: sessions::question(kind),
                reason: sessions::reason(kind),
            },
            None => off(None),
        };
    }
    let agent_home = match agent::tracked_home(
        &settings,
        kind,
        &user_args,
        false,
        &directory,
        &home,
        &environment,
        &files,
    ) {
        Ok(agent_home) => agent_home,
        Err(reason) => return wanted(reason),
    };
    SessionOfferReply::Offer {
        agent: kind,
        sessions: agent::sessions(&agent_home, &directory, &files, sessions::today()),
        open_elsewhere: sessions::open_sessions(open, kind).into_iter().collect(),
    }
}

pub(super) fn set_consent(id: &str, agent: String, track: bool) -> String {
    let Some(kind) = AgentKind::of(&agent) else {
        return error_reply(id, "unknown agent");
    };
    match sessions::set_consent(kind, track) {
        Ok(()) => reply(id, &Empty {}),
        Err(e) => error_reply(id, &e.to_string()),
    }
}

pub(super) fn dismiss_older_hole(id: &str) -> String {
    match sessions::dismiss_older_hole() {
        Ok(()) => reply(id, &Empty {}),
        Err(e) => error_reply(id, &e.to_string()),
    }
}

pub(super) fn recheck_hole<R: CliRunner>(runner: impl Fn(Duration) -> R, id: &str) -> String {
    let capability = Hole::new(&runner(CALL_BUDGET)).probe();
    reply(
        id,
        &RecheckReply {
            supported: capability.supports_resolve(),
            text: sessions::recheck_result(&capability),
        },
    )
}

pub(super) fn cleanup_folders<R: CliRunner>(
    runner: impl Fn(Duration) -> R,
    id: &str,
    instance_id: String,
    agent: Option<String>,
) -> String {
    let runner = runner(CALL_BUDGET);
    // the hook's last event first: the folder goes with it
    let last_session = agent
        .as_deref()
        .and_then(AgentKind::of)
        .and_then(|kind| sessions::current_session(&instance_id, kind));
    folders::remove(&runner, &instance_id);
    reply(id, &CleanupReply { last_session })
}

pub(super) fn sweep_folders<R: CliRunner>(runner: impl Fn(Duration) -> R, id: &str) -> String {
    let runner = runner(CALL_BUDGET);
    // only when Hole answers: a folder of a running sandbox is never removed on a guess
    if let Ok(instances) = Hole::new(&runner).list(None) {
        let running: Vec<String> = instances.into_iter().map(|i| i.instance_id).collect();
        folders::sweep(&runner, &running);
    }
    reply(id, &Empty {})
}
