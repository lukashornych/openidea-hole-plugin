//! Bounded, lenient reads of JSON lines.

use serde_json::{Map, Value};

/// The lines that start within the first `budget` bytes, at most `max_lines`.
pub fn head(text: &str, budget: usize, max_lines: usize) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut consumed = 0;
    for line in text.split('\n') {
        if lines.len() >= max_lines || consumed >= budget {
            break;
        }
        consumed += line.len() + 1;
        lines.push(line);
    }
    lines
}

/// The complete lines of the last `budget` bytes; the cut first line is left out.
pub fn tail(text: &str, budget: usize) -> Vec<&str> {
    if text.len() <= budget {
        return text.lines().collect();
    }
    let mut start = text.len() - budget;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    text[start..].lines().skip(1).collect()
}

pub fn object(line: &str) -> Option<Map<String, Value>> {
    match serde_json::from_str(line.trim()) {
        Ok(Value::Object(object)) => Some(object),
        _ => None,
    }
}

pub fn string<'a>(object: Option<&'a Map<String, Value>>, member: &str) -> Option<&'a str> {
    object?.get(member)?.as_str()
}

pub fn child<'a>(
    object: Option<&'a Map<String, Value>>,
    member: &str,
) -> Option<&'a Map<String, Value>> {
    object?.get(member)?.as_object()
}
