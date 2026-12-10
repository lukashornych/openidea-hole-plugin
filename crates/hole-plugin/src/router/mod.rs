//! Answers the requests of the pages. The runner is made by the caller per budget, so the tests run the
//! router against the fake `hole`; the component runs it on the host's process API.

mod dialogs;
mod notes;
mod settings;
mod start;
mod terminal;
mod tracking;

use std::hash::BuildHasher;
use std::time::{Duration, Instant};

use hole_core::cli::CliRunner;
use openidea_plugin::LogLevel;
use openidea_plugin::host;

use crate::protocol::{Incoming, Request, RequestMessage, error_reply, parse_incoming};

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

/// One arm per request, no logic: each handler makes its own runner when its budget starts.
fn answer<R: CliRunner>(runner: impl Fn(Duration) -> R, message: RequestMessage) -> String {
    let started = Instant::now();
    let id = message.id.as_str();
    match message.request {
        Request::Probe => start::probe(&runner, id),
        Request::List { instance_id } => start::list(&runner, id, instance_id),
        Request::PrepareStart {
            config,
            mode,
            restart,
            tracking,
            inherited_env,
        } => start::prepare_start(
            &runner,
            id,
            started,
            config,
            mode,
            restart,
            tracking,
            inherited_env,
        ),
        Request::Checkout { directory } => start::checkout(&runner, id, directory),
        Request::SettingsFile {
            scope,
            project_directory,
        } => settings::settings_file(&runner, id, scope, project_directory),
        Request::CreateSettingsFile {
            scope,
            project_directory,
        } => settings::create_settings_file(&runner, id, scope, project_directory),
        Request::OpenFile { path, line, column } => {
            terminal::open_file(&runner, id, path, line, column)
        }
        Request::OpenUrl { url } => terminal::open_url(id, url),
        Request::CopyFromSandbox { text, title } => terminal::copy_from_sandbox(id, text, title),
        Request::CopyTooLarge { title } => terminal::copy_too_large(id, title),
        Request::PasteImage {
            instance_id,
            name,
            data,
        } => terminal::paste_image(id, instance_id, name, data),
        Request::CleanupFolders { instance_id, agent } => {
            tracking::cleanup_folders(&runner, id, instance_id, agent)
        }
        Request::SessionOffer { config, mode, open } => {
            tracking::offer(&runner, id, started, config, mode, open)
        }
        Request::SetConsent { agent, track } => tracking::set_consent(id, agent, track),
        Request::DismissOlderHole => tracking::dismiss_older_hole(id),
        Request::RecheckHole => tracking::recheck_hole(&runner, id),
        Request::SweepFolders => tracking::sweep_folders(&runner, id),
        Request::PathStates { paths } => terminal::path_states(id, paths),
        Request::Copy { text } => terminal::copy(id, text),
        Request::Worktrees => start::worktrees(&runner, id),
        Request::FormChecks { config } => start::form_checks(&runner, id, config),
        Request::Preview { config } => start::preview(id, config),
        Request::PickDirectory { title, initial } => start::pick_directory(id, title, initial),
        Request::IsDirectory { path } => start::is_directory(id, path),
        Request::Favourites => dialogs::favourites(id),
        Request::SaveFavourites { project, global } => {
            dialogs::save_favourites(id, project, global)
        }
        Request::RecentFolders => dialogs::recent_folders(id),
        Request::SaveRecentFolders { folders } => dialogs::save_recent_folders(id, folders),
        Request::OpenDialog { dialog, state } => dialogs::open_dialog(id, dialog, state),
        Request::DialogState { dialog } => dialogs::dialog_state(id, dialog),
        Request::StartSandbox {
            config,
            mode,
            origin,
        } => dialogs::start_sandbox(id, config, mode, origin),
        Request::StartInPickedFolder {
            title,
            config,
            mode,
            origin,
        } => dialogs::start_in_picked_folder(id, title, config, mode, origin),
        Request::ProjectRoot => start::project_root_reply(id),
        Request::Modify {
            operation,
            project_directory,
            instance_id,
            setting,
            values,
        } => settings::modify(
            &runner,
            id,
            operation,
            project_directory,
            instance_id,
            setting,
            values,
        ),
        Request::NetworkFiles {
            project_directory,
            setting,
            agent_spec,
        } => settings::network_files(&runner, id, project_directory, setting, agent_spec),
        Request::EditEntries {
            scope,
            project_directory,
            setting,
            values,
            remove,
        } => settings::edit_entries(
            &runner,
            id,
            scope,
            project_directory,
            setting,
            values,
            remove,
        ),
        Request::LibraryFiles {
            project_directory,
            agent_spec,
        } => settings::library_files(&runner, id, project_directory, agent_spec),
        Request::EditLibrary {
            scope,
            project_directory,
            edit,
            host_path,
            mount_path,
            read_write,
        } => settings::edit_library(
            &runner,
            id,
            scope,
            project_directory,
            edit,
            host_path,
            mount_path,
            read_write,
        ),
        Request::OfferRestartOnClose {
            dialog,
            instance_id,
        } => dialogs::offer_restart_on_close(id, dialog, instance_id),
        Request::PageState { key } => dialogs::page_state(id, key),
        Request::SavePageState { key, value } => dialogs::save_page_state(id, key, value),
        Request::Notify { level, title, body } => start::notify(id, level, title, body),
        Request::SendNote {
            origin,
            instance_id,
            references,
            note,
        } => notes::send_note(id, origin, instance_id, references, note),
    }
}

/// The root of the invoking window's project, when the plugin may read it.
fn project_root() -> Option<String> {
    host::invoking_project().and_then(|project| project.root().ok())
}

/// A random number in `0..n` for instance IDs. `std` seeds `RandomState` from the system's randomness
/// (WASI `random` in the component) and gives every new one other keys; uniqueness is Hole's to check.
fn random_below(n: usize) -> usize {
    (std::collections::hash_map::RandomState::new().hash_one(0u8) % n as u64) as usize
}

#[cfg(test)]
mod tests;
