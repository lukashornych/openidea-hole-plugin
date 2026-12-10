//! What a terminal asks: opening a printed path, which printed paths exist, the clipboard, a pasted image.

use std::time::Duration;

use hole_core::cli::CliRunner;
use openidea_plugin::{NotificationLevel, host};

use super::project_root;
use crate::host_runner::CALL_BUDGET;
use crate::protocol::{Empty, OpenFileReply, PathReply, PathStatesReply, error_reply, reply};
use crate::{files, folders, hostfs};

pub(super) fn open_file<R: CliRunner>(
    runner: impl Fn(Duration) -> R,
    id: &str,
    path: String,
    line: Option<u32>,
    column: Option<u32>,
) -> String {
    let opened = files::open_at(
        &runner(CALL_BUDGET),
        &path,
        project_root().as_deref(),
        line.unwrap_or(1),
        column.unwrap_or(1),
    );
    reply(id, &OpenFileReply { opened })
}

/// Longer URLs are not opened (the page links none either).
const MAX_URL_LENGTH: usize = 2_048;

pub(super) fn open_url(id: &str, url: String) -> String {
    let lower = url.to_ascii_lowercase();
    let web = (lower.starts_with("https://") || lower.starts_with("http://"))
        && url.len() <= MAX_URL_LENGTH
        && !url.chars().any(|c| c.is_whitespace() || c.is_control());
    if !web {
        return error_reply(id, "only an http(s) URL is opened");
    }
    if host::open_url(&url).is_err() {
        // the URL is not shown: a sign-in link may carry a token
        if host::copy_to_clipboard(&url).is_ok() {
            host::notify(
                NotificationLevel::Info,
                "Link not opened",
                "Copied the link; open it in your browser.",
            );
        } else {
            host::notify(
                NotificationLevel::Warning,
                "Link not opened",
                "The browser could not be opened and the plugin may not copy the link.",
            );
        }
    }
    reply(id, &Empty {})
}

pub(super) fn path_states(id: &str, paths: Vec<String>) -> String {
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
    reply(id, &PathStatesReply { states })
}

pub(super) fn copy(id: &str, text: String) -> String {
    match host::copy_to_clipboard(&text) {
        Ok(()) => reply(id, &Empty {}),
        Err(e) => error_reply(id, &e.to_string()),
    }
}

pub(super) fn copy_from_sandbox(id: &str, text: String, title: String) -> String {
    let status = match host::copy_to_clipboard(&text) {
        Ok(()) => format!(
            "Hole: copied {} characters from {title}",
            text.chars().count()
        ),
        Err(_) => "Hole: copying is not permitted".to_owned(),
    };
    show_status(&status);
    reply(id, &Empty {})
}

pub(super) fn copy_too_large(id: &str, title: String) -> String {
    show_status(&format!("Hole: text from {title} too large to copy"));
    reply(id, &Empty {})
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

pub(super) fn paste_image(id: &str, instance_id: String, name: String, data: String) -> String {
    // the size first: a 10 MB image is about 13 Mi characters of base64, decoded in this call
    if data.len() > folders::MAX_IMAGE / 3 * 4 + 4 {
        return error_reply(id, "the image is larger than 10 MB");
    }
    let _task = host::begin_task("Pasting an image into a Hole sandbox", false);
    let written = folders::decode_base64(&data)
        .ok_or_else(|| "the image could not be read".to_owned())
        .and_then(|png| folders::write_image(&instance_id, &name, &png));
    match written {
        Ok(path) => reply(id, &PathReply { path: Some(path) }),
        Err(reason) => error_reply(id, &reason),
    }
}
