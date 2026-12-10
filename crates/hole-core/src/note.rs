//! A selection sent to the agent of a sandbox: the lines of the reference and the limits of a note.

/// The longest note, in UTF-16 code units: the PTY of a page buffers at most 64 Ki of them for a program that
/// does not read, and two notes into a busy program must not end the sandbox.
pub const NOTE_MAX_UTF16: usize = 8 * 1024;

/// The 1-based first and last line of a selection given as 0-based `(line, character)` positions; `None` when
/// it is empty. A reversed selection counts the same; an end at the start of a later line leaves that line out.
pub fn selected_lines(start: (u32, u32), end: (u32, u32)) -> Option<(u32, u32)> {
    let (from, to) = if end < start {
        (end, start)
    } else {
        (start, end)
    };
    if from == to {
        return None;
    }
    let last = if to.1 == 0 && to.0 > from.0 {
        to.0 - 1
    } else {
        to.0
    };
    Some((from.0.saturating_add(1), last.saturating_add(1)))
}

/// Whether a value is a page token (`Channel.token` of the page).
pub fn is_page_token(token: &str) -> bool {
    !token.is_empty()
        && token.len() <= 64
        && token
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_of_a_selection() {
        assert_eq!(selected_lines((4, 2), (4, 9)), Some((5, 5)));
        assert_eq!(selected_lines((2, 0), (6, 3)), Some((3, 7)));
        // whole lines selected: the end sits at the start of the next line
        assert_eq!(selected_lines((2, 0), (5, 0)), Some((3, 5)));
        assert_eq!(selected_lines((6, 3), (2, 0)), Some((3, 7)), "reversed");
        assert_eq!(selected_lines((3, 4), (3, 4)), None, "empty");
        // a line break alone: the line it ends
        assert_eq!(selected_lines((3, 7), (4, 0)), Some((4, 4)));
    }

    #[test]
    fn page_tokens() {
        assert!(is_page_token("a1b2c3d4e5f6"));
        assert!(!is_page_token(""));
        assert!(!is_page_token("A1"));
        assert!(!is_page_token("a/b"));
        assert!(!is_page_token(&"a".repeat(65)));
    }
}
