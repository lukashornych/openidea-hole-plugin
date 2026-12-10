//! The Send to Agent dialog's *Send*.

use hole_core::hole::instance_id;
use hole_core::note;
use openidea_plugin::host;

use crate::VIEW;
use crate::protocol::{Empty, NoteReference, SendNote, error_reply, event, reply};

/// The longest path a reference may carry.
const PATH_MAX: usize = 4096;

/// Passes the note to the tool window that takes it, and brings that tool window to the front. Neither the
/// note nor the path is ever quoted in a reply or the log.
pub(super) fn send_note(
    id: &str,
    origin: String,
    instance_id: String,
    references: Vec<NoteReference>,
    note: String,
) -> String {
    if !instance_id::is_valid(&instance_id) || !note::is_page_token(&origin) {
        return error_reply(id, "The sandbox of the note is not valid.");
    }
    if !note::references_fit(references.iter().map(|r| r.file.as_str()))
        || !references.iter().all(is_valid)
    {
        return error_reply(id, "The reference of the note is not valid.");
    }
    if note.encode_utf16().count() > note::NOTE_MAX_UTF16 {
        return error_reply(
            id,
            &format!(
                "The note is longer than {} characters.",
                note::NOTE_MAX_UTF16
            ),
        );
    }
    let sent = host::post_view_message(
        VIEW,
        &event(
            "sendNote",
            &SendNote {
                origin,
                instance_id,
                references,
                note,
            },
        ),
    );
    match sent {
        Ok(()) => {
            let _ = host::reveal_view(VIEW);
            reply(id, &Empty {})
        }
        Err(e) => error_reply(id, &e.to_string()),
    }
}

/// A path, with both lines (`1 <= first <= last`) or neither.
fn is_valid(reference: &NoteReference) -> bool {
    !reference.file.is_empty()
        && reference.file.len() <= PATH_MAX
        && match (reference.first_line, reference.last_line) {
            (Some(first), Some(last)) => first > 0 && first <= last,
            (None, None) => true,
            _ => false,
        }
}
