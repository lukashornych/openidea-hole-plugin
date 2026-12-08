//! Reading, adding, changing and removing entries of the top-level `libraries` setting of a Hole settings
//! document, for the Libraries dialog.
//!
//! `libraries` maps a host path to a container path, either as the read-only shorthand
//! `"~/lib": "/libs/lib"` or as `{"path": "/libs/lib", "readwrite": true}` (Hole's `config.Library`). As
//! in [`super::entries`], the whole document is written back with Hole's formatting, unknown keys are kept,
//! untouched entries keep their form and `profiles` is never read or changed.
//!
//! Hole merges the global and the project document per *literal* key (`config.Merge`): the same key in
//! both is one library, two objects merge field by field (a project object without `readwrite` keeps a
//! global `"readwrite": true`), any other combination takes the project value whole. `~/lib` and
//! `/home/me/lib` are two keys there; Hole resolves them to one directory only when it mounts and keeps
//! one of them, so [`HostResolver`] exists only to warn about such duplicates.

use serde::Serialize;
use serde_json::{Map, Value};

use super::entries::{SettingsEditError, parse, render};
use crate::paths::{join, normalize};

/// The top-level key.
pub const KEY: &str = "libraries";

/// Which settings files an effective library comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Origin {
    /// Only the global settings file.
    Global,
    /// Only the project settings file.
    Project,
    /// The same literal key in both files; the project value overrides or merges into the global one.
    ProjectOverridesGlobal,
}

/// One library as Hole reads it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsLibrary {
    /// The literal key, as written in the file.
    pub host_path: String,
    /// Container path; empty when the value has none.
    pub mount_path: String,
    pub read_write: bool,
    /// The value is a string or an object with a non-empty `path`.
    pub valid: bool,
    pub origin: Origin,
}

/// The libraries of one document in file order, each with `origin`.
pub fn libraries(json: &str, origin: Origin) -> Result<Vec<SettingsLibrary>, SettingsEditError> {
    Ok(raw(json)?
        .iter()
        .map(|(key, value)| decode(key, value, origin))
        .collect())
}

/// The libraries Hole sees after merging the documents (blank when there is none): the global ones in
/// file order (a key also in the project document with the merged value), then the project-only ones in
/// file order.
pub fn merged(global: &str, project: &str) -> Result<Vec<SettingsLibrary>, SettingsEditError> {
    let global = raw(global)?;
    let project = raw(project)?;
    let mut libraries: Vec<SettingsLibrary> = global
        .iter()
        .map(|(key, value)| match project.get(key) {
            None => decode(key, value, Origin::Global),
            Some(over) => decode(key, &merge(value, over), Origin::ProjectOverridesGlobal),
        })
        .collect();
    libraries.extend(
        project
            .iter()
            .filter(|(key, _)| !global.contains_key(*key))
            .map(|(key, value)| decode(key, value, Origin::Project)),
    );
    Ok(libraries)
}

/// The document with a new library: read-only as the string shorthand, read-write in the object form.
/// Missing `libraries` is created; a blank document counts as `{}`. Refused when the key, or a key that
/// names the same directory, is already in the document.
pub fn with_library(
    json: &str,
    host_path: &str,
    mount_path: &str,
    read_write: bool,
    resolver: &HostResolver,
) -> Result<String, SettingsEditError> {
    let mut root = parse(json)?;
    let libraries = object(&mut root, true)?.expect("created");
    let resolved = resolver.resolve(host_path);
    if let Some(key) = libraries
        .keys()
        .find(|key| key.as_str() == host_path || resolver.resolve(key) == resolved)
    {
        return Err(SettingsEditError(format!("{key} is already in this file")));
    }
    libraries.insert(host_path.to_owned(), value(mount_path, read_write));
    Ok(render(&root))
}

/// The document with the mount path and access of a library changed, or `None` when they are already
/// so. A string becomes an object only when it turns read-write; an object stays an object and gets both
/// `path` and `readwrite` written out, because a project object without `readwrite` would keep a global
/// `true`. Refused when the key is not in the document.
pub fn with_changed_library(
    json: &str,
    host_path: &str,
    mount_path: &str,
    read_write: bool,
) -> Result<Option<String>, SettingsEditError> {
    let mut root = parse(json)?;
    let gone = || SettingsEditError(format!("{host_path} is no longer in this file"));
    let libraries = object(&mut root, false)?.ok_or_else(gone)?;
    let existing = libraries.get(host_path).ok_or_else(gone)?;
    let changed = match existing {
        Value::Object(fields) => {
            let mut fields = fields.clone();
            fields.insert("path".into(), Value::String(mount_path.to_owned()));
            fields.insert("readwrite".into(), Value::Bool(read_write));
            Value::Object(fields)
        }
        _ => value(mount_path, read_write),
    };
    if &changed == existing {
        return Ok(None);
    }
    libraries.insert(host_path.to_owned(), changed);
    Ok(Some(render(&root)))
}

/// The document without the library, or `None` when the key is not in it. Other keys keep their order.
pub fn without_library(json: &str, host_path: &str) -> Result<Option<String>, SettingsEditError> {
    let mut root = parse(json)?;
    let Some(libraries) = object(&mut root, false)? else {
        return Ok(None);
    };
    if libraries.shift_remove(host_path).is_none() {
        return Ok(None);
    }
    Ok(Some(render(&root)))
}

/// Why a mount path is not accepted, or `None`. Hole's settings take any container path; the dialog asks
/// for an absolute one, one in the sandbox home (`~/…`) or one starting with a variable (`$HOME/…`), which
/// Hole expands from its environment before resolving the path.
pub fn mount_path_problem(mount_path: &str) -> Option<&'static str> {
    let trimmed = mount_path.trim();
    if trimmed.is_empty() {
        return Some("Enter the path inside the sandbox");
    }
    if !trimmed.starts_with('/')
        && trimmed != "~"
        && !trimmed.starts_with("~/")
        && !trimmed.starts_with('$')
    {
        return Some(
            "The mount path must be absolute (/libs/lib), in the sandbox home (~/lib) or start with a variable ($HOME/lib)",
        );
    }
    None
}

fn value(mount_path: &str, read_write: bool) -> Value {
    if !read_write {
        return Value::String(mount_path.to_owned());
    }
    let mut object = Map::new();
    object.insert("path".into(), Value::String(mount_path.to_owned()));
    object.insert("readwrite".into(), Value::Bool(true));
    Value::Object(object)
}

/// Hole's `mergeValues` for one key: two objects merge field by field with the project winning, anything
/// else is replaced by the project value.
fn merge(global: &Value, project: &Value) -> Value {
    match (global, project) {
        (Value::Object(global), Value::Object(project)) => {
            let mut merged = global.clone();
            for (key, value) in project {
                merged.insert(key.clone(), value.clone());
            }
            Value::Object(merged)
        }
        _ => project.clone(),
    }
}

fn decode(key: &str, value: &Value, origin: Origin) -> SettingsLibrary {
    let (mount_path, read_write, is_library) = match value {
        Value::String(path) => (path.clone(), false, true),
        Value::Object(fields) => (
            fields
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            matches!(fields.get("readwrite"), Some(Value::Bool(true))),
            true,
        ),
        _ => (String::new(), false, false),
    };
    SettingsLibrary {
        host_path: key.to_owned(),
        valid: is_library && !mount_path.is_empty(),
        mount_path,
        read_write,
        origin,
    }
}

fn raw(json: &str) -> Result<Map<String, Value>, SettingsEditError> {
    let mut root = parse(json)?;
    Ok(object(&mut root, false)?
        .map(std::mem::take)
        .unwrap_or_default())
}

/// `libraries` of the document (`null` counts as missing), created when `create` is set.
fn object(
    root: &mut Map<String, Value>,
    create: bool,
) -> Result<Option<&mut Map<String, Value>>, SettingsEditError> {
    if matches!(root.get(KEY), None | Some(Value::Null)) {
        if !create {
            return Ok(None);
        }
        root.insert(KEY.into(), Value::Object(Map::new()));
    }
    match root.get_mut(KEY) {
        Some(Value::Object(libraries)) => Ok(Some(libraries)),
        _ => Err(SettingsEditError(format!("`{KEY}` is not an object"))),
    }
}

/// Resolves a host path roughly as Hole's `ResolveHostPath` does: trailing slashes stripped, `~` and `~/…`
/// in the user's home, a relative path in the project directory, then normalised. `$VAR` is not expanded
/// (the plugin does not know Hole's environment for sure), so such keys are compared as written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostResolver {
    pub home: String,
    pub project_directory: String,
}

impl HostResolver {
    pub fn resolve(&self, host_path: &str) -> String {
        let mut path = host_path.trim();
        while path.len() > 1 && path.ends_with('/') {
            path = &path[..path.len() - 1];
        }
        let resolved = if path == "~" {
            self.home.clone()
        } else if let Some(rest) = path.strip_prefix("~/") {
            join(&self.home, rest)
        } else if path.is_empty() {
            self.project_directory.clone()
        } else {
            join(&self.project_directory, path)
        };
        normalize(&resolved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolver() -> HostResolver {
        HostResolver {
            home: "/home/user".into(),
            project_directory: "/home/user/project".into(),
        }
    }

    fn library(
        host: &str,
        mount: &str,
        read_write: bool,
        valid: bool,
        origin: Origin,
    ) -> SettingsLibrary {
        SettingsLibrary {
            host_path: host.into(),
            mount_path: mount.into(),
            read_write,
            valid,
            origin,
        }
    }

    #[test]
    fn both_forms_are_read() {
        let document = r#"{"libraries": {"~/a": "/libs/a", "~/b": {"path": "/libs/b", "readwrite": true}, "~/c": {"path": "/libs/c"},
             "~/d": 42, "~/e": {"readwrite": true}}}"#;
        assert_eq!(
            libraries(document, Origin::Global).unwrap(),
            vec![
                library("~/a", "/libs/a", false, true, Origin::Global),
                library("~/b", "/libs/b", true, true, Origin::Global),
                library("~/c", "/libs/c", false, true, Origin::Global),
                library("~/d", "", false, false, Origin::Global),
                library("~/e", "", true, false, Origin::Global),
            ]
        );
    }

    #[test]
    fn a_read_only_library_is_added_as_shorthand_and_everything_else_is_kept() {
        let document = r#"{"$schema": "x", "libraries": {"~/b": {"path": "/libs/b", "readwrite": true}},
             "profiles": {"p": {"libraries": {"~/p": "/libs/p"}}}, "container": {"memory": 4}}"#;
        assert_eq!(
            with_library(document, "~/a", "/libs/a", false, &resolver()).unwrap(),
            r#"{
  "$schema": "x",
  "libraries": {
    "~/b": {
      "path": "/libs/b",
      "readwrite": true
    },
    "~/a": "/libs/a"
  },
  "profiles": {
    "p": {
      "libraries": {
        "~/p": "/libs/p"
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
    fn a_read_write_library_is_added_in_object_form_to_a_blank_document() {
        assert_eq!(
            with_library("", "/srv/lib", "/libs/lib", true, &resolver()).unwrap(),
            "{\n  \"libraries\": {\n    \"/srv/lib\": {\n      \"path\": \"/libs/lib\",\n      \"readwrite\": true\n    }\n  }\n}\n"
        );
    }

    #[test]
    fn the_same_directory_under_another_key_is_refused() {
        let document = r#"{"libraries": {"~/lib/": "/libs/lib"}}"#;
        assert_eq!(
            with_library(document, "/home/user/lib", "/x", false, &resolver()),
            Err(SettingsEditError("~/lib/ is already in this file".into()))
        );
        assert!(with_library(document, "~/lib/", "/x", false, &resolver()).is_err());
    }

    #[test]
    fn invalid_shapes_are_refused() {
        assert!(libraries(r#"{"libraries": []}"#, Origin::Global).is_err());
        assert!(with_library("[]", "~/a", "/a", false, &resolver()).is_err());
        assert!(with_library("{", "~/a", "/a", false, &resolver()).is_err());
        assert_eq!(
            libraries(r#"{"libraries": null}"#, Origin::Global),
            Ok(vec![])
        );
    }

    #[test]
    fn removal_takes_the_literal_key_only_and_keeps_the_order() {
        let document = r#"{"libraries": {"~/a": "/libs/a", "/home/user/a": "/libs/a2", "~/c": "/libs/c"}, "z": 1}"#;
        assert_eq!(
            without_library(document, "~/a").unwrap().unwrap(),
            "{\n  \"libraries\": {\n    \"/home/user/a\": \"/libs/a2\",\n    \"~/c\": \"/libs/c\"\n  },\n  \"z\": 1\n}\n"
        );
        assert_eq!(without_library(document, "~/missing"), Ok(None));
        assert_eq!(without_library("{}", "~/a"), Ok(None));
    }

    #[test]
    fn a_change_keeps_the_shorthand_until_it_turns_read_write() {
        let document = r#"{"libraries": {"~/a": "/libs/a"}}"#;
        assert_eq!(
            with_changed_library(document, "~/a", "/libs/x", false)
                .unwrap()
                .unwrap(),
            "{\n  \"libraries\": {\n    \"~/a\": \"/libs/x\"\n  }\n}\n"
        );
        assert_eq!(
            with_changed_library(document, "~/a", "/libs/a", true)
                .unwrap()
                .unwrap(),
            "{\n  \"libraries\": {\n    \"~/a\": {\n      \"path\": \"/libs/a\",\n      \"readwrite\": true\n    }\n  }\n}\n"
        );
        assert_eq!(
            with_changed_library(document, "~/a", "/libs/a", false),
            Ok(None)
        );
    }

    #[test]
    fn a_change_of_an_object_writes_both_fields_and_keeps_others() {
        let document = r#"{"libraries": {"~/a": {"readwrite": true, "path": "/libs/a"}, "~/b": {"path": "/libs/b"}}}"#;
        assert_eq!(
            with_changed_library(document, "~/a", "/libs/a", false)
                .unwrap()
                .unwrap(),
            r#"{
  "libraries": {
    "~/a": {
      "readwrite": false,
      "path": "/libs/a"
    },
    "~/b": {
      "path": "/libs/b"
    }
  }
}
"#
        );
        // an object without `readwrite` gets an explicit false: in a project file it would otherwise keep a global true
        assert!(
            with_changed_library(document, "~/b", "/libs/b", false)
                .unwrap()
                .unwrap()
                .contains("\"path\": \"/libs/b\",\n      \"readwrite\": false")
        );
        assert!(with_changed_library(document, "~/gone", "/x", false).is_err());
        assert!(with_changed_library("{}", "~/gone", "/x", false).is_err());
    }

    #[test]
    fn merge_follows_hole_per_literal_key() {
        let global = r#"{"libraries": {"~/a": "/libs/a", "~/b": {"path": "/libs/b", "readwrite": true}, "~/c": {"path": "/libs/c", "readwrite": true},
             "~/d": "/libs/d", "/home/user/e": "/libs/e"}}"#;
        let project = r#"{"libraries": {"~/n": "/libs/n", "~/b": {"path": "/libs/b2"}, "~/c": "/libs/c2", "~/d": {"readwrite": true},
             "~/e": "/libs/e2"}}"#;
        assert_eq!(
            merged(global, project).unwrap(),
            vec![
                library("~/a", "/libs/a", false, true, Origin::Global),
                // two objects merge: the path is the project's, readwrite stays the global one
                library(
                    "~/b",
                    "/libs/b2",
                    true,
                    true,
                    Origin::ProjectOverridesGlobal
                ),
                // a string replaces the object whole
                library(
                    "~/c",
                    "/libs/c2",
                    false,
                    true,
                    Origin::ProjectOverridesGlobal
                ),
                // an object replaces a string whole and has no path then
                library("~/d", "", true, false, Origin::ProjectOverridesGlobal),
                library("/home/user/e", "/libs/e", false, true, Origin::Global),
                library("~/n", "/libs/n", false, true, Origin::Project),
                // another literal key for the same directory is another entry
                library("~/e", "/libs/e2", false, true, Origin::Project),
            ]
        );
        assert_eq!(
            merged("", r#"{"libraries": {"~/n": "/libs/n"}}"#).unwrap(),
            vec![library("~/n", "/libs/n", false, true, Origin::Project)]
        );
    }

    #[test]
    fn host_paths_resolve_like_hole() {
        let r = resolver();
        assert_eq!(r.resolve("~"), "/home/user");
        assert_eq!(r.resolve("~/lib/"), "/home/user/lib");
        assert_eq!(r.resolve("/home/user/./lib"), "/home/user/lib");
        assert_eq!(r.resolve("vendor/lib"), "/home/user/project/vendor/lib");
        assert_eq!(r.resolve("../lib"), "/home/user/lib");
        assert_eq!(r.resolve("/"), "/");
        assert_eq!(r.resolve(""), "/home/user/project");
    }

    #[test]
    fn a_mount_path_must_be_absolute_in_the_sandbox_home_or_start_with_a_variable() {
        assert_eq!(mount_path_problem("/libs/a"), None);
        assert_eq!(mount_path_problem("~/a"), None);
        assert_eq!(mount_path_problem("$HOME/lib-test"), None);
        assert_eq!(mount_path_problem("${HOME}/lib-test"), None);
        assert!(mount_path_problem("libs/a").is_some());
        assert!(mount_path_problem(" ").is_some());
    }
}
