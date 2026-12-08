//! Answers the requests of the pages. The runner is made by the caller per budget, so the tests run the
//! router against the fake `hole`; the component runs it on the host's process API.

use std::collections::BTreeMap;
use std::hash::BuildHasher;
use std::time::{Duration, Instant};

use hole_core::HOLE_PROGRAM;
use hole_core::cli::CliRunner;
use hole_core::hole::Hole;
use hole_core::hole::instance_id;
use openidea_plugin::host;
use openidea_plugin::{LogLevel, NotificationLevel};

use hole_core::git::{self, Checkout};
use hole_core::hole::settings::{Scope, SettingsFile, SettingsFileOutcome};

use crate::folders;
use crate::host_runner::{CALL_BUDGET, TASK_BUDGET};
use crate::protocol::{
    CheckoutReply, Empty, Incoming, Level, ListReply, OpenFileReply, PrepareStartReply, ProbeReply,
    Request, RequestMessage, SettingsFileReply, error_reply, parse_incoming, reply,
};
use crate::protocol::{
    CleanupReply, RecheckReply, SessionOfferReply, TrackingReply, TrackingRequest,
};
use crate::protocol::{
    DirectoryReply, FavouritesReply, FoldersReply, PathReply, RootReply, StateReply,
    WorktreesReply, event,
};
use crate::protocol::{LibraryEditKind, ModifyOperation, ModifyReply, PathStatesReply};
use crate::sessions::{self, Consent, HostFiles};
use crate::settings_files::{self, LibraryEdit};
use crate::{DIALOGS, VIEW, files, forms, hostfs, store};
use hole_core::agent::{self, AgentHome, AgentKind};
use hole_core::hole::command::{SessionHook, StartMode, parse_agent_args};
use hole_core::hole::locator::resolve_project_directory;
use hole_core::hole::start::SessionContext;
use serde_json::Value;

/// The reply to a message of a page, or `None` when it is not a plugin request (or one without an id,
/// which cannot be answered). `runner(budget)` makes a runner for a call of that budget.
pub fn handle_message<R: CliRunner>(runner: impl Fn(Duration) -> R, text: &str) -> Option<String> {
    match parse_incoming(text) {
        Incoming::Ignored => None,
        Incoming::Malformed { id: None, .. } => {
            // the page cannot be answered without an id; its request times out. The parser's message can
            // quote agent arguments, so it is not logged.
            host::log(LogLevel::Warn, "A request without a string id was ignored");
            None
        }
        Incoming::Malformed {
            id: Some(id),
            error,
        } => Some(error_reply(&id, &error)),
        Incoming::Request(request) => Some(answer(runner, request)),
    }
}

fn answer<R: CliRunner>(runner: impl Fn(Duration) -> R, message: RequestMessage) -> String {
    let started = Instant::now();
    let id = message.id;
    match message.request {
        Request::Probe => {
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
            reply(&id, &ProbeReply { capability })
        }
        Request::List { instance_id } => {
            // the ID becomes a positional argument: never let it pass for an option
            if let Some(instance) = instance_id.as_deref().filter(|i| !instance_id::is_valid(i)) {
                return error_reply(&id, &format!("Invalid instance ID '{instance}'"));
            }
            match Hole::new(&runner(CALL_BUDGET)).list(instance_id.as_deref()) {
                Ok(instances) => reply(&id, &ListReply { instances }),
                Err(e) => {
                    // the error names the command and the exit code, never the environment
                    host::log(LogLevel::Warn, &e.to_string());
                    error_reply(&id, &e.to_string())
                }
            }
        }
        Request::PrepareStart {
            config,
            mode,
            restart,
            tracking,
        } => {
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
                    &id,
                    &PrepareStartReply {
                        program: HOLE_PROGRAM.to_owned(),
                        env: BTreeMap::from([("TERM".to_owned(), "xterm-256color".to_owned())]),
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
                    error_reply(&id, refusal.reason)
                }
            }
        }
        Request::Checkout { directory } => {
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
            reply(&id, &CheckoutReply { checkout })
        }
        Request::SettingsFile {
            scope,
            project_directory,
        } => match Hole::new(&runner(CALL_BUDGET)).settings_file(scope, &project_directory) {
            Ok(file) => reply(&id, &SettingsFileReply { file }),
            Err(message) => settings_failed(&id, scope, &message),
        },
        Request::CreateSettingsFile {
            scope,
            project_directory,
        } => {
            let _task = host::begin_task("Creating Hole settings file", false);
            match Hole::new(&runner(TASK_BUDGET)).create_settings_file(scope, &project_directory) {
                SettingsFileOutcome::Created { path } | SettingsFileOutcome::Exists { path } => {
                    reply(
                        &id,
                        &SettingsFileReply {
                            file: SettingsFile { path, exists: true },
                        },
                    )
                }
                SettingsFileOutcome::Failed { message, .. } => {
                    settings_failed(&id, scope, &message)
                }
                SettingsFileOutcome::Cancelled { .. } => error_reply(&id, "cancelled"),
            }
        }
        Request::OpenFile { path, line, column } => {
            let opened = files::open_at(
                &runner(CALL_BUDGET),
                &path,
                project_root().as_deref(),
                line.unwrap_or(1),
                column.unwrap_or(1),
            );
            reply(&id, &OpenFileReply { opened })
        }
        Request::CopyFromSandbox { text, title } => {
            let status = match host::copy_to_clipboard(&text) {
                Ok(()) => format!(
                    "Hole: copied {} characters from {title}",
                    text.chars().count()
                ),
                Err(_) => "Hole: copying is not permitted".to_owned(),
            };
            show_status(&status);
            reply(&id, &Empty {})
        }
        Request::CopyTooLarge { title } => {
            show_status(&format!("Hole: text from {title} too large to copy"));
            reply(&id, &Empty {})
        }
        Request::PasteImage {
            instance_id,
            name,
            data,
        } => {
            // the size first: a 10 MB image is about 13 Mi characters of base64, decoded in this call
            if data.len() > folders::MAX_IMAGE / 3 * 4 + 4 {
                return error_reply(&id, "the image is larger than 10 MB");
            }
            let _task = host::begin_task("Pasting an image into a Hole sandbox", false);
            let written = folders::decode_base64(&data)
                .ok_or_else(|| "the image could not be read".to_owned())
                .and_then(|png| folders::write_image(&instance_id, &name, &png));
            match written {
                Ok(path) => reply(&id, &PathReply { path: Some(path) }),
                Err(reason) => error_reply(&id, &reason),
            }
        }
        Request::CleanupFolders { instance_id, agent } => {
            let runner = runner(CALL_BUDGET);
            // the hook's last event first: the folder goes with it
            let last_session = agent
                .as_deref()
                .and_then(AgentKind::of)
                .and_then(|kind| sessions::current_session(&instance_id, kind));
            folders::remove(&runner, &instance_id);
            reply(&id, &CleanupReply { last_session })
        }
        Request::SessionOffer { config, mode, open } => {
            let _task = host::begin_task("Listing agent sessions", false);
            let offer = session_offer(&runner(TASK_BUDGET), started, &config, mode, &open);
            reply(&id, &offer)
        }
        Request::SetConsent { agent, track } => {
            let Some(kind) = AgentKind::of(&agent) else {
                return error_reply(&id, "unknown agent");
            };
            match sessions::set_consent(kind, track) {
                Ok(()) => reply(&id, &Empty {}),
                Err(e) => error_reply(&id, &e.to_string()),
            }
        }
        Request::DismissOlderHole => match sessions::dismiss_older_hole() {
            Ok(()) => reply(&id, &Empty {}),
            Err(e) => error_reply(&id, &e.to_string()),
        },
        Request::RecheckHole => {
            let capability = Hole::new(&runner(CALL_BUDGET)).probe();
            reply(
                &id,
                &RecheckReply {
                    supported: capability.supports_resolve(),
                    text: sessions::recheck_result(&capability),
                },
            )
        }
        Request::SweepFolders => {
            let runner = runner(CALL_BUDGET);
            // only when Hole answers: a folder of a running sandbox is never removed on a guess
            if let Ok(instances) = Hole::new(&runner).list(None) {
                let running: Vec<String> = instances.into_iter().map(|i| i.instance_id).collect();
                folders::sweep(&runner, &running);
            }
            reply(&id, &Empty {})
        }
        Request::PathStates { paths } => {
            let root = project_root();
            let states = paths
                .iter()
                .take(200)
                .map(|path| {
                    if !path.starts_with('/') {
                        return None;
                    }
                    match hostfs::stat(path, root.as_deref()) {
                        hostfs::PathState::File => Some("file"),
                        hostfs::PathState::Directory => Some("directory"),
                        _ => None,
                    }
                })
                .collect();
            reply(&id, &PathStatesReply { states })
        }
        Request::Copy { text } => match host::copy_to_clipboard(&text) {
            Ok(()) => reply(&id, &Empty {}),
            Err(e) => error_reply(&id, &e.to_string()),
        },
        Request::Worktrees => {
            let project_root = project_root();
            let worktrees = project_root
                .as_deref()
                .and_then(|root| git::list(&runner(CALL_BUDGET), root).ok())
                .unwrap_or_default();
            reply(
                &id,
                &WorktreesReply {
                    project_root,
                    worktrees,
                },
            )
        }
        Request::FormChecks { config } => reply(
            &id,
            &forms::checks(&runner(CALL_BUDGET), &config, project_root().as_deref()),
        ),
        Request::Preview { config } => {
            let root = openidea_plugin::host::fs::plugin_dir().ok();
            reply(&id, &forms::preview(&config, root.as_deref()))
        }
        Request::PickDirectory { title, initial } => {
            match host::pick_directory(&title, initial.as_deref()) {
                Ok(path) => reply(&id, &PathReply { path }),
                Err(e) => error_reply(&id, &e.to_string()),
            }
        }
        Request::IsDirectory { path } => {
            let directory = hostfs::stat(&path, project_root().as_deref()).is_directory();
            reply(&id, &DirectoryReply { directory })
        }
        Request::Favourites => {
            let project = project_root()
                .map(|root| store::get(&store::project_favourites(&root)))
                .unwrap_or(Value::Null);
            let global = store::get(store::GLOBAL_FAVOURITES);
            reply(&id, &FavouritesReply { project, global })
        }
        Request::SaveFavourites { project, global } => {
            let saved = match project_root() {
                Some(root) => store::set(&store::project_favourites(&root), &project),
                None if project.as_array().is_none_or(Vec::is_empty) => Ok(()),
                None => Err(openidea_plugin::Error::Invalid(
                    "project favourites need a project".into(),
                )),
            }
            .and_then(|()| store::set(store::GLOBAL_FAVOURITES, &global));
            match saved {
                Ok(()) => {
                    // the tool window of this window follows at once; others reload when shown
                    let _ = host::post_view_message(VIEW, &event("favouritesChanged", &Empty {}));
                    reply(&id, &Empty {})
                }
                Err(e) => error_reply(&id, &e.to_string()),
            }
        }
        Request::RecentFolders => reply(
            &id,
            &FoldersReply {
                folders: store::get(store::RECENT_FOLDERS),
            },
        ),
        Request::SaveRecentFolders { folders } => match store::set(store::RECENT_FOLDERS, &folders)
        {
            Ok(()) => reply(&id, &Empty {}),
            Err(e) => error_reply(&id, &e.to_string()),
        },
        Request::OpenDialog { dialog, state } => {
            if !DIALOGS.contains(&dialog.as_str()) {
                return error_reply(&id, &format!("Unknown dialog '{dialog}'"));
            }
            // an offer a dialog of an earlier opening left (its close never came) is not this opening's
            let opened = store::set(&store::close_offer(&dialog), &Value::Null)
                .and_then(|()| store::set(&store::dialog_state(&dialog), &state))
                .and_then(|()| host::reveal_view(&dialog));
            match opened {
                Ok(()) => reply(&id, &Empty {}),
                Err(e) => error_reply(&id, &e.to_string()),
            }
        }
        Request::DialogState { dialog } => {
            if !DIALOGS.contains(&dialog.as_str()) {
                return error_reply(&id, &format!("Unknown dialog '{dialog}'"));
            }
            reply(
                &id,
                &StateReply {
                    state: store::get(&store::dialog_state(&dialog)),
                },
            )
        }
        Request::StartSandbox {
            config,
            mode,
            origin,
        } => match post_start(config, mode, origin) {
            Ok(()) => reply(&id, &Empty {}),
            Err(e) => error_reply(&id, &e.to_string()),
        },
        Request::StartInPickedFolder {
            title,
            mut config,
            mode,
            origin,
        } => {
            let path = match host::pick_directory(&title, None) {
                Ok(Some(path)) => path,
                Ok(None) => return reply(&id, &PathReply { path: None }),
                Err(e) => return error_reply(&id, &e.to_string()),
            };
            let folders = store::added_folder(&store::get(store::RECENT_FOLDERS), &path);
            let _ = store::set(store::RECENT_FOLDERS, &folders);
            config.project_path = path.clone();
            match post_start(config, mode, origin) {
                Ok(()) => reply(&id, &PathReply { path: Some(path) }),
                Err(e) => error_reply(&id, &e.to_string()),
            }
        }
        Request::ProjectRoot => reply(
            &id,
            &RootReply {
                project_root: project_root(),
            },
        ),
        Request::Modify {
            operation,
            project_directory,
            instance_id,
            setting,
            values,
        } => {
            // a gateway apply takes seconds, `list-blocked` reads the whole gateway log
            let _task = host::begin_task("Hole network", false);
            let runner = runner(TASK_BUDGET);
            let hole = Hole::new(&runner);
            let mut answer = ModifyReply::default();
            let result = match operation {
                ModifyOperation::List => hole
                    .modify_list(&project_directory, &instance_id, setting)
                    .map(|entries| answer.entries = Some(entries)),
                ModifyOperation::ListBlocked => hole
                    .modify_list_blocked(&project_directory, &instance_id)
                    .map(|blocked| answer.blocked = Some(blocked)),
                ModifyOperation::Add => {
                    hole.modify_add(&project_directory, &instance_id, setting, &values)
                }
                ModifyOperation::Remove => {
                    hole.modify_remove(&project_directory, &instance_id, setting, &values)
                }
            };
            if let Err(e) = result {
                // entries are domains, not secrets
                host::log(
                    LogLevel::Info,
                    &format!(
                        "`hole modify` failed for instance {instance_id}: {:?}: {}",
                        e.failure, e.message
                    ),
                );
                answer.failure = Some(e);
            }
            reply(&id, &answer)
        }
        Request::NetworkFiles {
            project_directory,
            setting,
            agent_spec,
        } => {
            let _task = host::begin_task("Reading Hole settings", false);
            let files = settings_files::network_files(
                &runner(TASK_BUDGET),
                &project_directory,
                setting,
                agent_spec.as_deref(),
                project_root().as_deref(),
            );
            reply(&id, &files)
        }
        Request::EditEntries {
            scope,
            project_directory,
            setting,
            values,
            remove,
        } => {
            let _task = host::begin_task("Saving Hole settings", false);
            let runner = runner(TASK_BUDGET);
            let root = project_root();
            let edited = if remove {
                settings_files::remove_entries(
                    &runner,
                    scope,
                    &project_directory,
                    setting,
                    &values,
                    root.as_deref(),
                )
            } else {
                settings_files::save_entries(
                    &runner,
                    scope,
                    &project_directory,
                    setting,
                    &values,
                    root.as_deref(),
                )
            };
            match edited {
                Ok(()) => reply(&id, &Empty {}),
                Err(reason) => error_reply(&id, &reason),
            }
        }
        Request::LibraryFiles {
            project_directory,
            agent_spec,
        } => {
            let _task = host::begin_task("Reading Hole settings", false);
            let files = settings_files::library_files(
                &runner(TASK_BUDGET),
                &project_directory,
                agent_spec.as_deref(),
                project_root().as_deref(),
            );
            reply(&id, &files)
        }
        Request::EditLibrary {
            scope,
            project_directory,
            edit,
            host_path,
            mount_path,
            read_write,
        } => {
            let _task = host::begin_task("Saving Hole settings", false);
            let edit = match edit {
                LibraryEditKind::Add => LibraryEdit::Add {
                    host_path: &host_path,
                    mount_path: &mount_path,
                    read_write,
                },
                LibraryEditKind::Change => LibraryEdit::Change {
                    host_path: &host_path,
                    mount_path: &mount_path,
                    read_write,
                },
                LibraryEditKind::Remove => LibraryEdit::Remove {
                    host_path: &host_path,
                },
            };
            match settings_files::edit_library(
                &runner(TASK_BUDGET),
                scope,
                &project_directory,
                edit,
                project_root().as_deref(),
            ) {
                Ok(()) => reply(&id, &Empty {}),
                Err(reason) => error_reply(&id, &reason),
            }
        }
        Request::OfferRestartOnClose {
            dialog,
            instance_id,
        } => {
            if !DIALOGS.contains(&dialog.as_str()) {
                return error_reply(&id, &format!("Unknown dialog '{dialog}'"));
            }
            let value = instance_id
                .filter(|i| instance_id::is_valid(i))
                .map_or(Value::Null, Value::String);
            match store::set(&store::close_offer(&dialog), &value) {
                Ok(()) => reply(&id, &Empty {}),
                Err(e) => error_reply(&id, &e.to_string()),
            }
        }
        Request::PageState { key } => match store::page_state(&key) {
            Some(key) => reply(
                &id,
                &StateReply {
                    state: store::get(&key),
                },
            ),
            None => error_reply(&id, "invalid key"),
        },
        Request::SavePageState { key, value } => match store::page_state(&key) {
            Some(key) => match store::set(&key, &value) {
                Ok(()) => reply(&id, &Empty {}),
                Err(e) => error_reply(&id, &e.to_string()),
            },
            None => error_reply(&id, "invalid key"),
        },
        Request::Notify { level, title, body } => {
            let level = match level {
                Level::Info => NotificationLevel::Info,
                Level::Warning => NotificationLevel::Warning,
                Level::Error => NotificationLevel::Error,
            };
            host::notify(level, &title, &body);
            reply(&id, &Empty {})
        }
    }
}

/// Asks the tool windows to start a sandbox (the one whose token is `origin` takes it).
fn post_start(
    config: hole_core::model::SandboxConfig,
    mode: hole_core::hole::command::StartMode,
    origin: Option<String>,
) -> Result<(), openidea_plugin::Error> {
    #[derive(serde::Serialize)]
    struct Start {
        config: hole_core::model::SandboxConfig,
        mode: hole_core::hole::command::StartMode,
        origin: Option<String>,
    }
    host::post_view_message(
        VIEW,
        &event(
            "startSandbox",
            &Start {
                config,
                mode,
                origin,
            },
        ),
    )
}

/// The status bar item of the window that says what the clipboard got.
fn show_status(text: &str) {
    let item = openidea_plugin::StatusItem {
        text: text.to_owned(),
        tooltip: None,
        command: None,
    };
    if host::set_window_status_item("hole-clipboard", &item).is_err() {
        host::set_status_item("hole-clipboard", &item);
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
    config: &hole_core::model::SandboxConfig,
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

/// Whether a start asks the consent question or offers the agent's sessions (see [`SessionOfferReply`]).
fn session_offer(
    runner: &impl CliRunner,
    started: Instant,
    config: &hole_core::model::SandboxConfig,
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

/// The root of the invoking window's project, when the plugin may read it.
fn project_root() -> Option<String> {
    host::invoking_project().and_then(|project| project.root().ok())
}

/// Tells the user that a settings file could not be found or created; Hole's message is shown, not logged.
fn settings_failed(id: &str, scope: Scope, message: &str) -> String {
    host::notify(
        NotificationLevel::Error,
        &format!("Hole {} settings not opened", scope.label()),
        if message.trim().is_empty() {
            "Hole gave no reason."
        } else {
            message
        },
    );
    error_reply(id, "the settings file could not be found")
}

/// A random number in `0..n` for instance IDs. `std` seeds `RandomState` from the system's randomness
/// (WASI `random` in the component) and gives every new one other keys; uniqueness is Hole's to check.
fn random_below(n: usize) -> usize {
    (std::collections::hash_map::RandomState::new().hash_one(0u8) % n as u64) as usize
}

#[cfg(test)]
mod tests {
    use super::*;
    use hole_core::testing::FakeHole;
    use openidea_plugin::mock::MockHost;
    use serde_json::Value;

    fn ask(hole: &FakeHole, message: &str) -> Value {
        let reply = handle_message(|_| hole.runner(), message).expect("a reply");
        serde_json::from_str(&reply).unwrap()
    }

    fn host() -> MockHost {
        let host = MockHost::install().with_capabilities(&["project.read"]);
        host.set_project_root(Some("/work/acme-cms"));
        host
    }

    #[test]
    fn probe_answers_with_the_capability() {
        let _host = host();
        let hole = FakeHole::install();
        hole.set_env("FAKE_HOLE_VERSION", "hole 2.8.0");
        let reply = ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "a", "type": "probe"}"#,
        );
        assert_eq!(reply["id"], "a");
        assert_eq!(reply["ok"], true);
        assert_eq!(reply["capability"]["status"], "supported");
        assert_eq!(reply["capability"]["version"], "2.8.0");

        hole.set_env("FAKE_HOLE_MODE", "old");
        hole.remove_env("FAKE_HOLE_VERSION");
        let old = ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "b", "type": "probe"}"#,
        );
        assert_eq!(old["capability"]["status"], "unsupported");
        assert_eq!(
            old["capability"]["message"],
            "This plugin needs Hole 2.6.0 or newer. Run `hole update`."
        );
    }

    #[test]
    fn list_answers_with_the_instances_or_holes_error() {
        let host = host();
        let hole = FakeHole::install();
        hole.put_instance("r8tq2c", "running");
        let reply = ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "1", "type": "list"}"#,
        );
        assert_eq!(reply["ok"], true);
        assert_eq!(reply["instances"][0]["instanceId"], "r8tq2c");
        assert_eq!(reply["instances"][0]["status"], "running");

        let filtered = ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "2", "type": "list", "instanceId": "zzzzzz"}"#,
        );
        assert_eq!(filtered["instances"], Value::Array(vec![]));

        hole.set_env("FAKE_HOLE_MODE", "fail");
        let failed = ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "3", "type": "list"}"#,
        );
        assert_eq!(failed["ok"], false);
        assert!(
            failed["error"]
                .as_str()
                .unwrap()
                .contains("neither docker nor podman"),
            "{failed}"
        );
        assert!(
            host.logs()
                .iter()
                .any(|(_, line)| line.contains("exit code: 1"))
        );
    }

    #[test]
    fn an_instance_id_that_could_pass_for_an_option_is_refused_before_hole_runs() {
        let _host = host();
        let hole = FakeHole::install();
        let reply = ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "1", "type": "list", "instanceId": "--help"}"#,
        );
        assert_eq!(reply["ok"], false);
        assert!(hole.calls().is_empty());
    }

    #[test]
    fn prepare_start_gives_the_terminal_program_in_a_task() {
        let host = host();
        let hole = FakeHole::install();
        let reply = ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "s", "type": "prepareStart",
                "config": {"agent": "codex", "agentArgs": "--full-auto"}, "mode": "agent"}"#,
        );
        assert_eq!(reply["ok"], true, "{reply}");
        assert_eq!(reply["program"], "hole");
        assert_eq!(reply["env"]["TERM"], "xterm-256color");
        assert_eq!(reply["projectDirectory"], "/work/acme-cms");
        let id = reply["instanceId"].as_str().unwrap();
        assert!(instance_id::is_valid(id), "{id}");
        assert_eq!(
            reply["args"],
            serde_json::json!([
                "start",
                "codex",
                ".",
                "--instance-id",
                id,
                "--",
                "--no-alt-screen",
                "--full-auto"
            ])
        );
        assert_eq!(host.tasks()[0].title, "Starting Hole sandbox");
        assert!(host.notifications().is_empty());
    }

    /// A fake Hole 2.8.0 whose settings mount `~/.claude`, and a Claude transcript of the project in the
    /// mock's files; the session's ID.
    fn tracked_claude(host: &MockHost, hole: &FakeHole) -> &'static str {
        let home = hole.root().path().display().to_string();
        hole.set_env("FAKE_HOLE_VERSION", "hole 2.8.0");
        let settings = hole.root().path().join("resolved.json");
        std::fs::write(
            &settings,
            r#"{"files": {"include": {"~/.claude": "~/.claude"}}}"#,
        )
        .unwrap();
        hole.set_env("FAKE_HOLE_RESOLVE_JSON", &settings.display().to_string());
        let id = "6f1c2d3e-4a5b-4c6d-8e7f-001122334455";
        host.add_external_file(
            &format!(
                "{home}/.claude/projects/{}/{id}.jsonl",
                agent::claude_folder_name(&project(hole))
            ),
            // the transcript is of this project
            &hole_core::testing::sample("agent-sessions/claude/normal.jsonl")
                .replace("/home/user/project", &project(hole)),
        );
        id
    }

    fn tracking_host(hole: &FakeHole) -> MockHost {
        let home = hole.root().path().display().to_string();
        let host = MockHost::install().with_capabilities(&[
            "project.read",
            "storage",
            &format!("fs.read:{home}/.claude"),
        ]);
        host.set_project_root(Some(&project(hole)));
        host
    }

    fn project(hole: &FakeHole) -> String {
        hole.root().dir("acme-cms").display().to_string()
    }

    const OFFER: &str = r#"{"hole": 1, "kind": "request", "id": "o", "type": "sessionOffer",
        "config": {"agent": "claude"}, "mode": "agent"}"#;

    #[test]
    fn a_start_asks_for_consent_then_offers_the_sessions() {
        let hole = FakeHole::install();
        let host = tracking_host(&hole);
        let id = tracked_claude(&host, &hole);
        let consent = ask(&hole, OFFER);
        assert_eq!(consent["state"], "consent", "{consent}");
        assert_eq!(
            consent["question"],
            "Track Claude Code sessions in Hole sandboxes?"
        );

        let stored = ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "c", "type": "setConsent", "agent": "claude", "track": true}"#,
        );
        assert_eq!(stored["ok"], true);
        let offer = ask(&hole, OFFER);
        assert_eq!(offer["state"], "offer", "{offer}");
        assert_eq!(offer["sessions"][0]["id"], id);
        assert_eq!(host.tasks()[0].title, "Listing agent sessions");

        let debug = ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "o", "type": "sessionOffer",
                "config": {"agent": "claude"}, "mode": "debug"}"#,
        );
        assert_eq!(debug["state"], "off");
        let other = ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "o", "type": "sessionOffer",
                "config": {"agent": "gemini"}, "mode": "agent"}"#,
        );
        assert_eq!(other["state"], "off");
    }

    #[test]
    fn a_conflict_is_told_once_tracking_is_wanted() {
        let hole = FakeHole::install();
        let host = tracking_host(&hole);
        tracked_claude(&host, &hole);
        let conflict = r#"{"hole": 1, "kind": "request", "id": "o", "type": "sessionOffer",
            "config": {"agent": "claude", "agentArgs": "--continue"}, "mode": "agent"}"#;
        // the question comes first, as in the reference: the conflict is told once tracking is wanted
        assert_eq!(ask(&hole, conflict)["state"], "consent");
        sessions::set_consent(AgentKind::Claude, true).unwrap();
        assert_eq!(
            ask(&hole, conflict)["reason"],
            "the agent arguments contain --continue"
        );
    }

    #[test]
    fn an_older_hole_shows_its_notice_until_dismissed() {
        let hole = FakeHole::install();
        let _host = tracking_host(&hole);
        let older = ask(&hole, OFFER);
        assert_eq!(
            (older["state"].as_str(), older["olderHole"].as_bool()),
            (Some("off"), Some(true))
        );
        ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "d", "type": "dismissOlderHole"}"#,
        );
        assert_eq!(ask(&hole, OFFER)["olderHole"], false);
        let recheck = ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "r", "type": "recheckHole"}"#,
        );
        assert_eq!(recheck["supported"], false);
        assert_eq!(recheck["text"], "Still Hole 2.6.0.");
    }

    #[test]
    fn a_running_attempts_last_event_wins_and_cleanup_reads_it_before_removing() {
        let hole = FakeHole::install();
        let host = tracking_host(&hole);
        let id = tracked_claude(&host, &hole);
        sessions::set_consent(AgentKind::Claude, true).unwrap();
        let root = openidea_plugin::host::fs::plugin_dir().unwrap();
        host.add_external_file(
            &format!("{root}/session/abc123/events.jsonl"),
            &format!("{{\"session_id\":\"{id}\",\"source\":\"clear\"}}\n"),
        );
        let reply = ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "s", "type": "prepareStart",
                "config": {"agent": "claude"}, "mode": "agent", "restart": true,
                "tracking": {"policy": "continue", "exitedSession": "7a1c2d3e-4a5b-4c6d-8e7f-001122334455",
                             "runningInstance": "abc123"}}"#,
        );
        assert_eq!(reply["tracking"]["resumeId"], id, "{reply}");
        let cleaned = ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "c", "type": "cleanupFolders", "instanceId": "abc123", "agent": "claude"}"#,
        );
        assert_eq!(cleaned["lastSession"], id);
        let without = ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "c", "type": "cleanupFolders", "instanceId": "abc123"}"#,
        );
        assert_eq!(without["lastSession"], Value::Null);
    }

    #[test]
    fn a_tracked_restart_continues_the_session_with_a_conversation() {
        let hole = FakeHole::install();
        let host = tracking_host(&hole);
        let id = tracked_claude(&host, &hole);
        sessions::set_consent(AgentKind::Claude, true).unwrap();
        let start = |exited: &str| {
            ask(
                &hole,
                &format!(
                    r#"{{"hole": 1, "kind": "request", "id": "s", "type": "prepareStart",
                    "config": {{"agent": "claude"}}, "mode": "agent", "restart": true,
                    "tracking": {{"policy": "continue", "exitedSession": "{exited}"}}}}"#
                ),
            )
        };
        let reply = start(id);
        assert_eq!(reply["ok"], true, "{reply}");
        assert_eq!(reply["tracking"]["resumeId"], id);
        let args: Vec<&str> = reply["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.as_str().unwrap())
            .collect();
        assert!(args.ends_with(&["--resume", id]), "{args:?}");
        // the mock's plugin directory cannot be created on this machine: the start only resumes
        assert_eq!(reply["tracking"]["hooked"], false);

        let unknown = start("7a1c2d3e-4a5b-4c6d-8e7f-001122334455");
        assert_eq!(unknown["tracking"]["resumeId"], Value::Null);

        host.set_setting("trackClaudeSessions", "\"off\"");
        let off = start(id);
        assert_eq!(off["tracking"], Value::Null);
        assert_eq!(off["trackingOff"], Value::Null);
    }

    #[test]
    fn the_network_and_libraries_requests_run_in_tasks_and_validate_their_input() {
        let hole = FakeHole::install();
        let host = tracking_host(&hole);
        let dir = project(&hole);
        hole.put_instance("r8tq2c", "running");
        hole.set_env(
            "FAKE_HOLE_MODIFY_BASE",
            "network.allow=example.com:80,443@global",
        );
        let listed = ask(
            &hole,
            &format!(
                r#"{{"hole": 1, "kind": "request", "id": "m", "type": "modify", "operation": "list",
                "projectDirectory": "{dir}", "instanceId": "r8tq2c", "setting": "network.allow"}}"#
            ),
        );
        assert_eq!(listed["ok"], true, "{listed}");
        assert_eq!(listed["entries"][0]["entry"], "example.com:80,443");
        assert_eq!(host.tasks()[0].title, "Hole network");

        let files = ask(
            &hole,
            &format!(
                r#"{{"hole": 1, "kind": "request", "id": "l", "type": "libraryFiles", "projectDirectory": "{dir}"}}"#
            ),
        );
        assert_eq!(files["ok"], true, "{files}");
        assert_eq!(files["merged"], serde_json::json!([]));

        let refused = ask(
            &hole,
            &format!(
                r#"{{"hole": 1, "kind": "request", "id": "e", "type": "editLibrary", "scope": "project",
                "projectDirectory": "{dir}", "edit": "add", "hostPath": "~/lib", "mountPath": "relative"}}"#
            ),
        );
        assert_eq!(refused["ok"], false, "{refused}");

        let bad_key = ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "p", "type": "savePageState", "key": "../x", "value": 1}"#,
        );
        assert_eq!(bad_key["ok"], false);
        ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "p", "type": "savePageState", "key": "network/r8tq2c", "value": ["a"]}"#,
        );
        let memory = ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "p", "type": "pageState", "key": "network/r8tq2c"}"#,
        );
        assert_eq!(memory["state"], serde_json::json!(["a"]));

        // an ID that is not one is not kept for the close
        ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "o", "type": "offerRestartOnClose", "dialog": "network", "instanceId": "--all"}"#,
        );
        assert!(!host.storage().contains_key("close-offer/network"));
        let unknown = ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "o", "type": "offerRestartOnClose", "dialog": "other", "instanceId": "r8tq2c"}"#,
        );
        assert_eq!(unknown["ok"], false);
    }

    #[test]
    fn an_oversized_image_is_refused_before_it_is_decoded_and_path_states_need_absolute_paths() {
        let hole = FakeHole::install();
        let host = tracking_host(&hole);
        let data = "A".repeat(folders::MAX_IMAGE / 3 * 4 + 8);
        let refused = ask(
            &hole,
            &format!(
                r#"{{"hole": 1, "kind": "request", "id": "i", "type": "pasteImage", "instanceId": "k3x9a2", "name": "a", "data": "{data}"}}"#
            ),
        );
        assert_eq!(refused["error"], "the image is larger than 10 MB");
        assert!(host.tasks().is_empty());
        let dir = project(&hole);
        host.add_file(&format!("{dir}/a.txt"), "x");
        let states = ask(
            &hole,
            &format!(
                r#"{{"hole": 1, "kind": "request", "id": "s", "type": "pathStates", "paths": ["{dir}/a.txt", "a.txt", "{dir}/none"]}}"#
            ),
        );
        assert_eq!(states["states"], serde_json::json!(["file", null, null]));
    }

    #[test]
    fn a_refused_start_is_notified_and_answered_with_an_error() {
        let host = host();
        let hole = FakeHole::install();
        hole.set_env("FAKE_HOLE_VERSION", "hole 2.8.0");
        hole.set_env("FAKE_HOLE_RESOLVE_EXIT", "1");
        hole.set_env(
            "FAKE_HOLE_RESOLVE_MESSAGE",
            "invalid settings: secret-value",
        );
        let reply = ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "s", "type": "prepareStart",
                "config": {}, "mode": "debug", "restart": true}"#,
        );
        assert_eq!(reply["ok"], false);
        let notification = &host.notifications()[0];
        assert_eq!(notification.title, "Hole sandbox not restarted");
        assert_eq!(
            notification.body,
            "Cannot restart 'claude' in 'acme-cms': invalid settings: secret-value"
        );
        assert!(
            host.logs()
                .iter()
                .all(|(_, line)| !line.contains("secret-value")),
            "Hole's message is never logged"
        );
        assert!(!reply.to_string().contains("secret-value"));
    }

    #[test]
    fn without_project_read_the_start_goes_on_without_resolving() {
        let host = MockHost::install().with_capabilities(&[]);
        host.set_project_root(Some("/work/acme-cms"));
        let hole = FakeHole::install();
        hole.set_env("FAKE_HOLE_VERSION", "hole 2.8.0");
        let reply = ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "s", "type": "prepareStart", "config": {}, "mode": "agent"}"#,
        );
        assert_eq!(reply["ok"], true, "{reply} {:?}", host.notifications());
        assert_eq!(reply["projectDirectory"], Value::Null);
        assert!(
            hole.calls()
                .iter()
                .all(|c| !c.starts_with("settings resolve"))
        );
    }

    #[test]
    fn notify_shows_the_pages_notification() {
        let host = host();
        let hole = FakeHole::install();
        let reply = ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "n", "type": "notify", "level": "warning",
                "title": "Hole sandbox not started", "body": "At most 8 sandboxes can run in one window."}"#,
        );
        assert_eq!(reply["ok"], true);
        assert_eq!(
            host.notifications()[0].body,
            "At most 8 sandboxes can run in one window."
        );
    }

    #[test]
    fn other_messages_get_no_reply_and_malformed_requests_an_error() {
        let host = host();
        let hole = FakeHole::install();
        assert_eq!(
            handle_message(|_| hole.runner(), r#"{"op": "pty-ack"}"#),
            None
        );
        assert_eq!(
            handle_message(
                |_| hole.runner(),
                r#"{"hole": 1, "kind": "request", "id": 5, "type": "prepareStart", "config": {"agentArgs": "--key secret-value"}}"#
            ),
            None
        );
        assert!(
            host.logs()
                .iter()
                .all(|(_, line)| !line.contains("secret-value"))
        );
        let reply = ask(
            &hole,
            r#"{"hole": 1, "kind": "request", "id": "9", "type": "unknown"}"#,
        );
        assert_eq!(reply["ok"], false);
        assert_eq!(reply["id"], "9");
        assert!(hole.calls().is_empty());
    }

    #[test]
    fn random_numbers_stay_below_the_bound() {
        assert!((0..100).all(|_| random_below(36) < 36));
    }
}
