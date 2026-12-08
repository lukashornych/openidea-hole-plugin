//! Suggestions for the New Sandbox form — the built-in agents and the profile names of Hole's settings
//! files — and the resolution of a typed project path.
//!
//! Where the settings files are is Hole's business ([`Hole::settings_file`](super::Hole::settings_file));
//! the caller reads the files at the paths Hole returned and passes their content here. Settings content
//! is only read for the keys of `profiles`; it is never logged and never edited.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::paths::{join, normalize};

/// Agents built into Hole. The keys of `agents` in the settings files only configure arguments, so they
/// are no source of agent names: they could offer a name Hole rejects and miss a real custom agent. The
/// field stays editable, and Hole reports a wrong agent at start.
pub const BUILTIN_AGENTS: [&str; 3] = ["claude", "gemini", "codex"];

/// Whether the value has the shape of a profile or agent name (`^[a-z0-9][a-z0-9-]*$`, Hole's
/// `ProfileNamePattern` / `agents.NamePattern`).
pub fn is_valid_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && bytes.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

/// The profile names defined in settings documents (the global and the project file), sorted and without
/// duplicates. Unreadable or malformed documents contribute nothing: Hole reports them at start.
pub fn profile_names<'a>(documents: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut names = BTreeSet::new();
    for document in documents {
        if let Ok(Value::Object(root)) = serde_json::from_str::<Value>(document)
            && let Some(Value::Object(profiles)) = root.get("profiles")
        {
            names.extend(profiles.keys().filter(|n| is_valid_name(n)).cloned());
        }
    }
    names.into_iter().collect()
}

/// Resolves a project path as typed in the form against the IDE project root: `.` and blank mean the
/// root, `~` and `~/…` the home directory, a relative path is resolved against the root. Only for
/// validation and the settings-file lookup; the command keeps the typed value.
///
/// Returns the normalised absolute path, or `None` when the value is not a valid path.
pub fn resolve_project_directory(
    ide_project_root: &str,
    project_path: &str,
    home: &str,
) -> Option<String> {
    let value = project_path.trim();
    if value.contains('\0') {
        return None;
    }
    let path = if value.is_empty() || value == "." {
        ide_project_root.to_owned()
    } else if value == "~" {
        home.to_owned()
    } else if let Some(rest) = value.strip_prefix("~/") {
        join(home, rest)
    } else {
        join(ide_project_root, value)
    };
    Some(normalize(&path))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOT: &str = "/work/project";
    const HOME: &str = "/home/user";

    #[test]
    fn resolves_a_project_path_against_the_ide_root() {
        let resolve = |typed: &str| resolve_project_directory(ROOT, typed, HOME).unwrap();
        assert_eq!(resolve("."), ROOT);
        assert_eq!(resolve(" "), ROOT);
        assert_eq!(resolve("../other"), "/work/other");
        assert_eq!(resolve("/abs/path"), "/abs/path");
        assert_eq!(resolve("~/src"), "/home/user/src");
        assert_eq!(resolve("~"), HOME);
        assert_eq!(resolve_project_directory(ROOT, "a\0b", HOME), None);
    }

    #[test]
    fn profile_names_from_both_documents() {
        let global = r#"{"profiles": {"research": {}, "docker": {"extends": "research"}},
             "agents": {"claude": {"args": ["--x"]}, "my-agent": {}}}"#;
        let project = r#"{"profiles": {"review": {}, "research": {}, "Bad Name": {}}, "agents": {"aider": {}}}"#;
        assert_eq!(
            profile_names([global, project]),
            vec!["docker", "research", "review"]
        );
        assert_eq!(profile_names([r#"{"profiles": {"ci": {}}}"#]), vec!["ci"]);
    }

    #[test]
    fn malformed_documents_give_no_suggestions() {
        assert!(
            profile_names(["{ not json", r#"{"profiles": ["research"]}"#, "", "[]"]).is_empty()
        );
        assert!(profile_names(std::iter::empty()).is_empty());
    }

    #[test]
    fn names() {
        assert!(is_valid_name("claude"));
        assert!(is_valid_name("0-x"));
        assert!(!is_valid_name("-x"));
        assert!(!is_valid_name("Bad"));
        assert!(!is_valid_name("a_b"));
        assert!(!is_valid_name(""));
        assert_eq!(BUILTIN_AGENTS, ["claude", "gemini", "codex"]);
    }
}
