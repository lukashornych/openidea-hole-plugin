//! Lenient readers of JSON printed by Hole: a missing or mistyped field gets an empty default instead of
//! failing the document, so a newer (or older) Hole cannot break the plugin.

use serde_json::{Map, Value};

/// A string field; a number or boolean is taken as its text, anything else is empty.
pub fn string(object: &Map<String, Value>, name: &str) -> String {
    match object.get(name) {
        Some(Value::String(value)) => value.clone(),
        Some(Value::Number(value)) => value.to_string(),
        Some(Value::Bool(value)) => value.to_string(),
        _ => String::new(),
    }
}

/// A string field only when it is a JSON string.
pub fn strict_string(value: Option<&Value>) -> Option<&str> {
    match value {
        Some(Value::String(text)) => Some(text),
        _ => None,
    }
}

/// A number field (a fraction is cut off); 0 when missing or not a number.
pub fn number(object: &Map<String, Value>, name: &str) -> i64 {
    match object.get(name) {
        Some(Value::Number(value)) => value
            .as_i64()
            .or_else(|| value.as_f64().map(|f| f as i64))
            .unwrap_or(0),
        _ => 0,
    }
}

/// A boolean field; `false` when missing or not a boolean.
pub fn boolean(object: &Map<String, Value>, name: &str) -> bool {
    matches!(object.get(name), Some(Value::Bool(true)))
}

/// The items of an array field that are strings, numbers or booleans, as text.
pub fn strings(object: &Map<String, Value>, name: &str) -> Vec<String> {
    match object.get(name) {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| match item {
                Value::String(text) => Some(text.clone()),
                Value::Number(number) => Some(number.to_string()),
                Value::Bool(flag) => Some(flag.to_string()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// An RFC 3339 date-time field as written (Go marshals `time.Time` with nanoseconds and `Z`); `None`
/// when missing or not a valid date-time.
pub fn date_time(object: &Map<String, Value>, name: &str) -> Option<String> {
    let value = string(object, name);
    is_offset_date_time(&value).then_some(value)
}

/// Whether the text is an ISO 8601 date-time with an offset, e.g. `2026-10-21T10:14:03+02:00` or
/// `2026-10-21T08:30:00.123456789Z` (seconds and fraction optional, as `OffsetDateTime.parse` accepts).
pub fn is_offset_date_time(text: &str) -> bool {
    let b = text.as_bytes();
    let digits = |from: usize, count: usize| -> Option<u32> {
        let slice = b.get(from..from + count)?;
        slice.iter().try_fold(0u32, |acc, c| {
            c.is_ascii_digit().then(|| acc * 10 + u32::from(c - b'0'))
        })
    };
    let (Some(year), Some(month), Some(day)) = (digits(0, 4), digits(5, 2), digits(8, 2)) else {
        return false;
    };
    if b.get(4) != Some(&b'-') || b.get(7) != Some(&b'-') || !matches!(b.get(10), Some(b'T' | b't'))
    {
        return false;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    if day == 0 || day > days {
        return false;
    }
    let (Some(hour), Some(minute)) = (digits(11, 2), digits(14, 2)) else {
        return false;
    };
    if b.get(13) != Some(&b':') || hour > 23 || minute > 59 {
        return false;
    }
    let mut at = 16;
    if b.get(at) == Some(&b':') {
        match digits(at + 1, 2) {
            Some(second) if second <= 59 => at += 3,
            _ => return false,
        }
        if b.get(at) == Some(&b'.') {
            let fraction = b[at + 1..]
                .iter()
                .take_while(|c| c.is_ascii_digit())
                .count();
            if fraction == 0 || fraction > 9 {
                return false;
            }
            at += 1 + fraction;
        }
    }
    match b.get(at) {
        Some(b'Z' | b'z') => at + 1 == b.len(),
        Some(b'+' | b'-') => match (digits(at + 1, 2), b.get(at + 3), digits(at + 4, 2)) {
            (Some(h), Some(b':'), Some(m)) if h <= 18 && m <= 59 => at + 6 == b.len(),
            _ => false,
        },
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn date_times_in_the_shapes_go_and_hole_print() {
        for valid in [
            "2026-10-21T10:14:03+02:00",
            "2026-10-21T08:30:00.123456789Z",
            "2026-10-21T08:00:00Z",
            "2024-02-29T00:00Z",
            "2026-10-21t10:14:03-05:30",
        ] {
            assert!(is_offset_date_time(valid), "{valid}");
        }
        for invalid in [
            "",
            "not a date",
            "garbage",
            "2026-10-21",
            "2026-10-21T10:14:03",
            "2026-02-29T00:00:00Z",
            "2026-13-01T00:00:00Z",
            "2026-10-21T24:00:00Z",
            "2026-10-21T10:14:03.Z",
            "2026-10-21T10:14:03.1234567890Z",
            "2026-10-21T10:14:03+0200",
            "2026-10-21T10:14:03Z ",
        ] {
            assert!(!is_offset_date_time(invalid), "{invalid}");
        }
    }

    #[test]
    fn mistyped_fields_get_defaults() {
        let object: Map<String, Value> = serde_json::from_str(
            r#"{"s": 12, "b": "yes", "n": "12", "f": 2.9, "a": ["x", 1, null, {"y": 1}], "t": "no date"}"#,
        )
        .unwrap();
        assert_eq!(string(&object, "s"), "12");
        assert_eq!(string(&object, "a"), "");
        assert!(!boolean(&object, "b"));
        assert_eq!(number(&object, "n"), 0);
        assert_eq!(number(&object, "f"), 2);
        assert_eq!(strings(&object, "a"), vec!["x", "1"]);
        assert_eq!(strings(&object, "missing"), Vec::<String>::new());
        assert_eq!(date_time(&object, "t"), None);
    }
}
