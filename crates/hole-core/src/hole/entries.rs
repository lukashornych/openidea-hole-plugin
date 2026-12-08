//! Reading, adding and removing entries of a network setting (e.g. `network.allow`) of a Hole settings
//! document, for the Network dialog.
//!
//! Hole has no CLI that writes a settings file, so the plugin edits it itself: Hole reads it as plain JSON
//! (`encoding/json`) and keeps unknown keys, so the document is parsed, the array changed and the whole
//! document written back with Hole's own formatting (two-space indent, key order kept, trailing newline).
//! Only the top-level setting is read and changed, never one in `profiles`. Entries are compared in the
//! canonical form `hole modify … list` reports ([`canonical`]), so `Example.com` in a file matches the
//! listed `example.com:80,443`.

use std::collections::BTreeSet;
use std::fmt;

use serde_json::{Map, Value};

use crate::model::NetworkSetting;

/// A settings document that cannot be edited, or a change that cannot be made. The message names a key
/// or a value the user gave, never the document's content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsEditError(pub String);

impl fmt::Display for SettingsEditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SettingsEditError {}

/// Ports of an allow entry without a port list, as Hole's `network.DefaultPorts`.
const DEFAULT_PORTS: &str = "80,443";

/// An entry in the form Hole lists it: host in lower case, ports sorted without duplicates, and for
/// `network.allow` the ports `80,443` when none are given. A value that is not an entry is returned
/// trimmed (it matches nothing Hole lists).
pub fn canonical(setting: NetworkSetting, value: &str) -> String {
    let trimmed = value.trim();
    let Some((host, ports)) = trimmed.rsplit_once(':') else {
        let host = trimmed.to_lowercase();
        return if setting == NetworkSetting::Allow {
            format!("{host}:{DEFAULT_PORTS}")
        } else {
            host
        };
    };
    if ports.is_empty() {
        return trimmed.to_owned();
    }
    // like Java's `String.split`, which the reference implementation used: trailing empty pieces are dropped
    let mut pieces: Vec<&str> = ports.split(',').collect();
    while pieces.last() == Some(&"") {
        pieces.pop();
    }
    let mut sorted = BTreeSet::new();
    for port in pieces {
        match port.trim().parse::<i32>() {
            Ok(port) => sorted.insert(port),
            Err(_) => return trimmed.to_owned(),
        };
    }
    let ports: Vec<String> = sorted.iter().map(i32::to_string).collect();
    format!("{}:{}", host.to_lowercase(), ports.join(","))
}

/// The canonical entries of the top-level setting, in file order without duplicates; empty when the
/// document has none.
pub fn entries(json: &str, setting: NetworkSetting) -> Result<Vec<String>, SettingsEditError> {
    let mut root = parse(json)?;
    let mut entries: Vec<String> = Vec::new();
    if let Some(array) = array(&mut root, setting, false)? {
        for value in array.iter().filter_map(Value::as_str) {
            let entry = canonical(setting, value);
            if !entries.contains(&entry) {
                entries.push(entry);
            }
        }
    }
    Ok(entries)
}

/// The document without the values that match the entry (compared canonically), or `None` when none
/// does.
pub fn without_entry(
    json: &str,
    setting: NetworkSetting,
    entry: &str,
) -> Result<Option<String>, SettingsEditError> {
    let mut root = parse(json)?;
    let wanted = canonical(setting, entry);
    let Some(array) = array(&mut root, setting, false)? else {
        return Ok(None);
    };
    let before = array.len();
    array.retain(|value| {
        value
            .as_str()
            .is_none_or(|v| canonical(setting, v) != wanted)
    });
    if array.len() == before {
        return Ok(None);
    }
    Ok(Some(render(&root)))
}

/// The document with the values appended to the setting's array, or `None` when every value is already
/// there. Missing objects and the array are created; a blank document counts as `{}`. Values are written
/// as given, in Hole's syntax, e.g. `example.com:443,80`.
pub fn with_entries(
    json: &str,
    setting: NetworkSetting,
    values: &[String],
) -> Result<Option<String>, SettingsEditError> {
    let mut root = parse(json)?;
    let array = array(&mut root, setting, true)?.expect("created");
    let mut present: Vec<String> = array
        .iter()
        .filter_map(Value::as_str)
        .map(|v| canonical(setting, v))
        .collect();
    let mut changed = false;
    for value in values {
        let entry = canonical(setting, value);
        if !present.contains(&entry) {
            present.push(entry);
            array.push(Value::String(value.clone()));
            changed = true;
        }
    }
    Ok(changed.then(|| render(&root)))
}

/// Parses a settings document; a blank one counts as `{}`.
pub(crate) fn parse(json: &str) -> Result<Map<String, Value>, SettingsEditError> {
    if json.trim().is_empty() {
        return Ok(Map::new());
    }
    match serde_json::from_str::<Value>(json) {
        Ok(Value::Object(root)) => Ok(root),
        Ok(_) => Err(SettingsEditError("not a JSON object".into())),
        // serde_json names the line and column, never the content
        Err(e) => Err(SettingsEditError(format!("not valid JSON: {e}"))),
    }
}

/// The document with Hole's formatting: two-space indent, key order kept, a trailing newline.
pub(crate) fn render(root: &Map<String, Value>) -> String {
    let mut text = serde_json::to_string_pretty(root).expect("a JSON map always serialises");
    text.push('\n');
    text
}

/// The setting's array, creating it and the objects on the way when `create` is set.
fn array(
    root: &mut Map<String, Value>,
    setting: NetworkSetting,
    create: bool,
) -> Result<Option<&mut Vec<Value>>, SettingsEditError> {
    let keys: Vec<&str> = setting.key().split('.').collect();
    let (last, parents) = keys.split_last().expect("a setting key");
    let mut parent = root;
    for (i, key) in parents.iter().enumerate() {
        if !parent.contains_key(*key) {
            if !create {
                return Ok(None);
            }
            parent.insert((*key).to_owned(), Value::Object(Map::new()));
        }
        parent = match parent.get_mut(*key) {
            Some(Value::Object(child)) => child,
            _ => {
                return Err(SettingsEditError(format!(
                    "`{}` is not an object",
                    keys[..=i].join(".")
                )));
            }
        };
    }
    if !parent.contains_key(*last) {
        if !create {
            return Ok(None);
        }
        parent.insert((*last).to_owned(), Value::Array(Vec::new()));
    }
    match parent.get_mut(*last) {
        Some(Value::Array(array)) => Ok(Some(array)),
        _ => Err(SettingsEditError(format!(
            "`{}` is not an array",
            setting.key()
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn the_template_gets_the_setting_with_holes_formatting() {
        let template =
            "{\n  \"$schema\": \"https://example.invalid/hole/settings.schema.json\"\n}\n";
        assert_eq!(
            with_entries(
                template,
                NetworkSetting::Allow,
                &values(&["api.example.com:443,80"])
            )
            .unwrap(),
            Some(
                r#"{
  "$schema": "https://example.invalid/hole/settings.schema.json",
  "network": {
    "allow": [
      "api.example.com:443,80"
    ]
  }
}
"#
                .to_owned()
            )
        );
    }

    #[test]
    fn an_existing_array_is_extended_without_duplicates_and_other_keys_are_kept() {
        let document = r#"{"network": {"hostGatewayDomains": ["host.example.com"], "allow": ["a.example.com"]},
             "profiles": {"research": {"network": {"allow": ["p.example.com"]}}}, "container": {"memory": 4}}"#;
        assert_eq!(
            with_entries(
                document,
                NetworkSetting::Allow,
                &values(&["a.example.com", "b.example.com:5432"])
            )
            .unwrap()
            .unwrap(),
            r#"{
  "network": {
    "hostGatewayDomains": [
      "host.example.com"
    ],
    "allow": [
      "a.example.com",
      "b.example.com:5432"
    ]
  },
  "profiles": {
    "research": {
      "network": {
        "allow": [
          "p.example.com"
        ]
      }
    }
  },
  "container": {
    "memory": 4
  }
}
"#
        );
    }

    #[test]
    fn untouched_values_keep_their_form_except_exponents_and_integers_beyond_u64() {
        let document = r#"{"z": 1.0, "a": 1e3, "big": 12345678901234567890, "huge": 123456789012345678901234, "neg": -0.5, "s": "<&>é", "n": null, "e": [], "o": {}}"#;
        let changed = with_entries(document, NetworkSetting::Allow, &values(&["x.example.com"]))
            .unwrap()
            .unwrap();
        assert_eq!(
            changed,
            "{\n  \"z\": 1.0,\n  \"a\": 1000.0,\n  \"big\": 12345678901234567890,\n  \"huge\": 1.2345678901234567e+23,\n  \"neg\": -0.5,\n  \"s\": \"<&>é\",\n  \
             \"n\": null,\n  \"e\": [],\n  \"o\": {},\n  \"network\": {\n    \"allow\": [\n      \"x.example.com\"\n    ]\n  }\n}\n"
        );
    }

    #[test]
    fn nothing_changes_when_every_value_is_there() {
        assert_eq!(
            with_entries(
                r#"{"network": {"hostGatewayDomains": ["h.example.com"]}}"#,
                NetworkSetting::HostGatewayDomains,
                &values(&["h.example.com"])
            ),
            Ok(None)
        );
        assert_eq!(
            with_entries(
                r#"{"network": {"allow": ["Example.com"]}}"#,
                NetworkSetting::Allow,
                &values(&["example.com:443,80"])
            ),
            Ok(None)
        );
    }

    #[test]
    fn a_blank_document_counts_as_an_empty_object() {
        let changed = with_entries(
            "  \n",
            NetworkSetting::HostGatewayDomains,
            &values(&["h.example.com"]),
        )
        .unwrap()
        .unwrap();
        assert!(
            changed.contains("\"hostGatewayDomains\": [\n      \"h.example.com\"\n    ]"),
            "{changed}"
        );
    }

    #[test]
    fn unexpected_shapes_are_rejected() {
        let add =
            |json: &str| with_entries(json, NetworkSetting::Allow, &values(&["a.example.com"]));
        assert!(
            add(r#"{"network": "#)
                .unwrap_err()
                .0
                .starts_with("not valid JSON")
        );
        assert_eq!(
            add("[]"),
            Err(SettingsEditError("not a JSON object".into()))
        );
        assert_eq!(
            add(r#"{"network": true}"#),
            Err(SettingsEditError("`network` is not an object".into()))
        );
        assert_eq!(
            add(r#"{"network": null}"#),
            Err(SettingsEditError("`network` is not an object".into()))
        );
        assert_eq!(
            add(r#"{"network": {"allow": "x"}}"#),
            Err(SettingsEditError("`network.allow` is not an array".into()))
        );
    }

    #[test]
    fn entries_are_compared_in_holes_canonical_form() {
        assert_eq!(
            canonical(NetworkSetting::Allow, "Example.COM"),
            "example.com:80,443"
        );
        assert_eq!(
            canonical(NetworkSetting::Allow, " *.example.com:443,80,443 "),
            "*.example.com:80,443"
        );
        assert_eq!(
            canonical(NetworkSetting::HostGatewayDomains, "DB.example.com:5432"),
            "db.example.com:5432"
        );
        assert_eq!(
            canonical(NetworkSetting::HostGatewayDomains, "host.example.com"),
            "host.example.com"
        );
        assert_eq!(
            canonical(NetworkSetting::Allow, "a.example.com:x"),
            "a.example.com:x"
        );
        assert_eq!(
            canonical(NetworkSetting::Allow, "a.example.com:443,"),
            "a.example.com:443"
        );
    }

    #[test]
    fn top_level_entries_are_read_canonically() {
        assert_eq!(
            entries(
                r#"{"network": {"allow": ["A.example.com", "b.example.com:5432", 7, "a.example.com:443,80"]},
                    "profiles": {"research": {"network": {"allow": ["p.example.com"]}}}}"#,
                NetworkSetting::Allow
            )
            .unwrap(),
            values(&["a.example.com:80,443", "b.example.com:5432"])
        );
        assert!(entries("{}", NetworkSetting::Allow).unwrap().is_empty());
    }

    #[test]
    fn removal_takes_every_matching_value_and_keeps_the_rest_in_order() {
        assert_eq!(
            without_entry(
                r#"{"network": {"allow": ["a.example.com:443,80", "b.example.com", "A.example.com", "c.example.com"]}}"#,
                NetworkSetting::Allow,
                "a.example.com:80,443"
            )
            .unwrap()
            .unwrap(),
            "{\n  \"network\": {\n    \"allow\": [\n      \"b.example.com\",\n      \"c.example.com\"\n    ]\n  }\n}\n"
        );
        assert_eq!(
            without_entry("{}", NetworkSetting::Allow, "a.example.com:80,443"),
            Ok(None)
        );
    }
}
