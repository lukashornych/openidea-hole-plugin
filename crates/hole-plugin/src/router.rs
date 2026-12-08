//! Answers the requests of the pages. The runner is made by the caller per budget, so the tests run the
//! router against the fake `hole`; the component runs it on the host's process API.

use std::collections::BTreeMap;
use std::hash::BuildHasher;
use std::time::Duration;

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
    DirectoryReply, FavouritesReply, FoldersReply, PathReply, RootReply, StateReply,
    WorktreesReply, event,
};
use crate::protocol::{LibraryEditKind, ModifyOperation, ModifyReply, PathStatesReply};
use crate::settings_files::{self, LibraryEdit};
use crate::{DIALOGS, VIEW, files, forms, hostfs, store};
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
            // `~` needs the home directory, which only Hole can tell the component
            let home = if config.project_path.trim().starts_with('~') {
                hole.home()
            } else {
                None
            };
            let mut paste_off = None;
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
            let written = folders::decode_base64(&data)
                .ok_or_else(|| "the image could not be read".to_owned())
                .and_then(|png| folders::write_image(&instance_id, &name, &png));
            match written {
                Ok(path) => reply(&id, &PathReply { path: Some(path) }),
                Err(reason) => error_reply(&id, &reason),
            }
        }
        Request::CleanupFolders { instance_id } => {
            folders::remove(&runner(CALL_BUDGET), &instance_id);
            reply(&id, &Empty {})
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
            let opened = store::set(&store::dialog_state(&dialog), &state)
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
