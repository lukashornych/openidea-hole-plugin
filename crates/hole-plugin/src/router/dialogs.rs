//! The dialogs and the pages' storage: dialog state, starts posted to the tool window, favourites, recent
//! folders and page state.

use hole_core::hole::command::StartMode;
use hole_core::hole::instance_id;
use hole_core::model::SandboxConfig;
use openidea_plugin::host;
use serde_json::Value;

use super::project_root;
use crate::protocol::{
    Empty, FavouritesReply, FoldersReply, PathReply, StateReply, error_reply, event, reply,
};
use crate::{DIALOGS, VIEW, store};

pub(super) fn open_dialog(id: &str, dialog: String, state: Value) -> String {
    if !DIALOGS.contains(&dialog.as_str()) {
        return error_reply(id, &format!("Unknown dialog '{dialog}'"));
    }
    // an offer a dialog of an earlier opening left (its close never came) is not this opening's
    let opened = store::set(&store::close_offer(&dialog), &Value::Null)
        .and_then(|()| store::set(&store::dialog_state(&dialog), &state))
        .and_then(|()| host::reveal_view(&dialog));
    match opened {
        Ok(()) => reply(id, &Empty {}),
        Err(e) => error_reply(id, &e.to_string()),
    }
}

pub(super) fn dialog_state(id: &str, dialog: String) -> String {
    if !DIALOGS.contains(&dialog.as_str()) {
        return error_reply(id, &format!("Unknown dialog '{dialog}'"));
    }
    reply(
        id,
        &StateReply {
            state: store::get(&store::dialog_state(&dialog)),
        },
    )
}

pub(super) fn start_sandbox(
    id: &str,
    config: SandboxConfig,
    mode: StartMode,
    origin: Option<String>,
) -> String {
    match post_start(config, mode, origin) {
        Ok(()) => reply(id, &Empty {}),
        Err(e) => error_reply(id, &e.to_string()),
    }
}

pub(super) fn start_in_picked_folder(
    id: &str,
    title: String,
    mut config: SandboxConfig,
    mode: StartMode,
    origin: Option<String>,
) -> String {
    let path = match host::pick_directory(&title, None) {
        Ok(Some(path)) => path,
        Ok(None) => return reply(id, &PathReply { path: None }),
        Err(e) => return error_reply(id, &e.to_string()),
    };
    let folders = store::added_folder(&store::get(store::RECENT_FOLDERS), &path);
    let _ = store::set(store::RECENT_FOLDERS, &folders);
    config.project_path = path.clone();
    match post_start(config, mode, origin) {
        Ok(()) => reply(id, &PathReply { path: Some(path) }),
        Err(e) => error_reply(id, &e.to_string()),
    }
}

/// Asks the tool windows to start a sandbox (the one whose token is `origin` takes it).
fn post_start(
    config: SandboxConfig,
    mode: StartMode,
    origin: Option<String>,
) -> Result<(), openidea_plugin::Error> {
    #[derive(serde::Serialize)]
    struct Start {
        config: SandboxConfig,
        mode: StartMode,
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

pub(super) fn offer_restart_on_close(
    id: &str,
    dialog: String,
    instance_id: Option<String>,
) -> String {
    if !DIALOGS.contains(&dialog.as_str()) {
        return error_reply(id, &format!("Unknown dialog '{dialog}'"));
    }
    let value = instance_id
        .filter(|i| instance_id::is_valid(i))
        .map_or(Value::Null, Value::String);
    match store::set(&store::close_offer(&dialog), &value) {
        Ok(()) => reply(id, &Empty {}),
        Err(e) => error_reply(id, &e.to_string()),
    }
}

pub(super) fn favourites(id: &str) -> String {
    let project = project_root()
        .map(|root| store::get(&store::project_favourites(&root)))
        .unwrap_or(Value::Null);
    let global = store::get(store::GLOBAL_FAVOURITES);
    reply(id, &FavouritesReply { project, global })
}

pub(super) fn save_favourites(id: &str, project: Value, global: Value) -> String {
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
            reply(id, &Empty {})
        }
        Err(e) => error_reply(id, &e.to_string()),
    }
}

pub(super) fn recent_folders(id: &str) -> String {
    reply(
        id,
        &FoldersReply {
            folders: store::get(store::RECENT_FOLDERS),
        },
    )
}

pub(super) fn save_recent_folders(id: &str, folders: Value) -> String {
    match store::set(store::RECENT_FOLDERS, &folders) {
        Ok(()) => reply(id, &Empty {}),
        Err(e) => error_reply(id, &e.to_string()),
    }
}

pub(super) fn page_state(id: &str, key: String) -> String {
    match store::page_state(&key) {
        Some(key) => reply(
            id,
            &StateReply {
                state: store::get(&key),
            },
        ),
        None => error_reply(id, "invalid key"),
    }
}

pub(super) fn save_page_state(id: &str, key: String, value: Value) -> String {
    match store::page_state(&key) {
        Some(key) => match store::set(&key, &value) {
            Ok(()) => reply(id, &Empty {}),
            Err(e) => error_reply(id, &e.to_string()),
        },
        None => error_reply(id, "invalid key"),
    }
}
