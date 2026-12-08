//! Hole's settings files and the runtime network: the header's file links, the Network and Libraries dialogs.

use std::time::Duration;

use hole_core::cli::CliRunner;
use hole_core::hole::Hole;
use hole_core::hole::settings::{Scope, SettingsFile, SettingsFileOutcome};
use hole_core::model::NetworkSetting;
use openidea_plugin::host;
use openidea_plugin::{LogLevel, NotificationLevel};

use super::project_root;
use crate::host_runner::{CALL_BUDGET, TASK_BUDGET};
use crate::protocol::{
    Empty, LibraryEditKind, ModifyOperation, ModifyReply, SettingsFileReply, error_reply, reply,
};
use crate::settings_files::{self, LibraryEdit};

pub(super) fn settings_file<R: CliRunner>(
    runner: impl Fn(Duration) -> R,
    id: &str,
    scope: Scope,
    project_directory: String,
) -> String {
    match Hole::new(&runner(CALL_BUDGET)).settings_file(scope, &project_directory) {
        Ok(file) => reply(id, &SettingsFileReply { file }),
        Err(message) => settings_failed(id, scope, &message),
    }
}

pub(super) fn create_settings_file<R: CliRunner>(
    runner: impl Fn(Duration) -> R,
    id: &str,
    scope: Scope,
    project_directory: String,
) -> String {
    let _task = host::begin_task("Creating Hole settings file", false);
    match Hole::new(&runner(TASK_BUDGET)).create_settings_file(scope, &project_directory) {
        SettingsFileOutcome::Created { path } | SettingsFileOutcome::Exists { path } => reply(
            id,
            &SettingsFileReply {
                file: SettingsFile { path, exists: true },
            },
        ),
        SettingsFileOutcome::Failed { message, .. } => settings_failed(id, scope, &message),
        SettingsFileOutcome::Cancelled { .. } => error_reply(id, "cancelled"),
    }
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

pub(super) fn modify<R: CliRunner>(
    runner: impl Fn(Duration) -> R,
    id: &str,
    operation: ModifyOperation,
    project_directory: String,
    instance_id: String,
    setting: NetworkSetting,
    values: Vec<String>,
) -> String {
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
        ModifyOperation::Add => hole.modify_add(&project_directory, &instance_id, setting, &values),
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
    reply(id, &answer)
}

pub(super) fn network_files<R: CliRunner>(
    runner: impl Fn(Duration) -> R,
    id: &str,
    project_directory: String,
    setting: NetworkSetting,
    agent_spec: Option<String>,
) -> String {
    let _task = host::begin_task("Reading Hole settings", false);
    let files = settings_files::network_files(
        &runner(TASK_BUDGET),
        &project_directory,
        setting,
        agent_spec.as_deref(),
        project_root().as_deref(),
    );
    reply(id, &files)
}

pub(super) fn edit_entries<R: CliRunner>(
    runner: impl Fn(Duration) -> R,
    id: &str,
    scope: Scope,
    project_directory: String,
    setting: NetworkSetting,
    values: Vec<String>,
    remove: bool,
) -> String {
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
        Ok(()) => reply(id, &Empty {}),
        Err(reason) => error_reply(id, &reason),
    }
}

pub(super) fn library_files<R: CliRunner>(
    runner: impl Fn(Duration) -> R,
    id: &str,
    project_directory: String,
    agent_spec: Option<String>,
) -> String {
    let _task = host::begin_task("Reading Hole settings", false);
    let files = settings_files::library_files(
        &runner(TASK_BUDGET),
        &project_directory,
        agent_spec.as_deref(),
        project_root().as_deref(),
    );
    reply(id, &files)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn edit_library<R: CliRunner>(
    runner: impl Fn(Duration) -> R,
    id: &str,
    scope: Scope,
    project_directory: String,
    edit: LibraryEditKind,
    host_path: String,
    mount_path: String,
    read_write: bool,
) -> String {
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
        Ok(()) => reply(id, &Empty {}),
        Err(reason) => error_reply(id, &reason),
    }
}
