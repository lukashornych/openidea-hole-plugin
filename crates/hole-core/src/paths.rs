//! Hole's rules for path values in settings files, so the plugin reads `hole settings resolve` output the
//! way `hole start` reads the same values, and lexical path helpers (the component cannot ask the file
//! system).
//!
//! A port of Hole's `internal/hostenv`: [`expand_env_vars`] mirrors `ExpandEnvVars`,
//! [`strip_trailing_slashes`] `StripTrailingSlashes`, [`resolve_host_path`] and [`resolve_container_path`]
//! `Host.ResolveHostPath` / `Host.ResolveContainerPath`, [`expand_container_value`] `expandContainerValue`
//! of `internal/sandbox/composegen.go`, and [`home`] the home of `DetectHost`. The plugin's only copy of
//! these rules; keep it in step with Hole.
//!
//! Variables come from the environment of the start, which is the environment Hole runs with. The
//! container home equals the host home in Hole. All paths are Unix paths.

use std::collections::HashMap;

/// The home directory Hole uses: `$HOME` of the environment; `None` when it is missing or blank.
pub fn home(environment: &HashMap<String, String>) -> Option<&str> {
    environment
        .get("HOME")
        .map(String::as_str)
        .filter(|home| !home.trim().is_empty())
}

/// Expands `$VAR` and `${VAR}`; an undefined variable stays as written, and an expanded value is not
/// scanned again.
pub fn expand_env_vars(input: &str, environment: &HashMap<String, String>) -> String {
    let mut result = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(dollar) = rest.find('$') {
        result.push_str(&rest[..dollar]);
        let after = &rest[dollar + 1..];
        let (name, written_len) = if let Some(braced) = after.strip_prefix('{') {
            match braced.find('}') {
                Some(end) if is_variable_name(&braced[..end]) => (&braced[..end], end + 2),
                _ => ("", 0),
            }
        } else {
            let len = variable_name_len(after);
            (&after[..len], len)
        };
        if name.is_empty() {
            result.push('$');
            rest = after;
            continue;
        }
        let written = &rest[dollar..dollar + 1 + written_len];
        result.push_str(environment.get(name).map_or(written, String::as_str));
        rest = &after[written_len..];
    }
    result.push_str(rest);
    result
}

fn variable_name_len(text: &str) -> usize {
    let bytes = text.as_bytes();
    if !bytes
        .first()
        .is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_')
    {
        return 0;
    }
    bytes
        .iter()
        .take_while(|c| c.is_ascii_alphanumeric() || **c == b'_')
        .count()
}

fn is_variable_name(text: &str) -> bool {
    !text.is_empty() && variable_name_len(text) == text.len()
}

/// Removes trailing slashes; `/` stays `/`.
pub fn strip_trailing_slashes(path: &str) -> &str {
    let stripped = path.trim_end_matches('/');
    if stripped.is_empty() && path.starts_with('/') {
        "/"
    } else {
        stripped
    }
}

/// Resolves a host path of a settings file: trailing slashes stripped, variables expanded, `~` and `~/`
/// against the home, empty as the project directory, a relative path against the project directory.
///
/// Returns the normalised absolute path, or `None` when the value is not a valid path.
pub fn resolve_host_path(
    raw: &str,
    project_directory: &str,
    home: &str,
    environment: &HashMap<String, String>,
) -> Option<String> {
    resolve(raw, project_directory, home, environment)
}

/// Resolves a container path of a settings file by the same rules as [`resolve_host_path`]; the container
/// home is the host home and the project is mounted at its host path.
pub fn resolve_container_path(
    raw: &str,
    project_directory: &str,
    home: &str,
    environment: &HashMap<String, String>,
) -> Option<String> {
    resolve(raw, project_directory, home, environment)
}

/// Expands a value Hole hands to the container (`environment`, configured agent arguments): `$HOME` and
/// `${HOME}` become the home, other variables come from the environment.
pub fn expand_container_value(
    value: &str,
    home: &str,
    environment: &HashMap<String, String>,
) -> String {
    let replaced = value.replace("${HOME}", home).replace("$HOME", home);
    expand_env_vars(&replaced, environment)
}

fn resolve(
    raw: &str,
    project_directory: &str,
    home: &str,
    environment: &HashMap<String, String>,
) -> Option<String> {
    let path = expand_env_vars(strip_trailing_slashes(raw), environment);
    if path.contains('\0') {
        return None;
    }
    let resolved = if path == "~" {
        home.to_owned()
    } else if let Some(rest) = path.strip_prefix("~/") {
        join(home, rest)
    } else if path.is_empty() {
        project_directory.to_owned()
    } else if !path.starts_with('/') {
        join(project_directory, &path)
    } else {
        path
    };
    Some(normalize(&resolved))
}

/// Joins a relative path to a base; an absolute `relative` replaces the base.
pub fn join(base: &str, relative: &str) -> String {
    if relative.starts_with('/') || base.is_empty() {
        relative.to_owned()
    } else if base.ends_with('/') {
        format!("{base}{relative}")
    } else {
        format!("{base}/{relative}")
    }
}

/// Normalises a path lexically: removes `.` and empty components and folds `..` into its parent
/// (`/..` stays `/`; a relative path keeps leading `..`). Symlinks are not resolved.
pub fn normalize(path: &str) -> String {
    let absolute = path.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|last| *last != "..") {
                    parts.pop();
                } else if !absolute {
                    parts.push("..");
                }
            }
            other => parts.push(other),
        }
    }
    let joined = parts.join("/");
    if absolute {
        format!("/{joined}")
    } else {
        joined
    }
}

/// Whether `path` lies in `parent` or is it, comparing whole components (`/work/app-x` is not in
/// `/work/app`). Both are normalised first.
pub fn is_within(path: &str, parent: &str) -> bool {
    if parent.is_empty() {
        return false;
    }
    let path = normalize(path);
    let parent = normalize(parent);
    parent == "/"
        || path == parent
        || path
            .strip_prefix(&parent)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// The number of components of a normalised path (`/` has none).
pub fn component_count(path: &str) -> usize {
    normalize(path).split('/').filter(|p| !p.is_empty()).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env() -> HashMap<String, String> {
        [
            ("HOLE_TEST_ONE", "one"),
            ("HOLE_TEST_TWO", "two"),
            ("HOLE_TEST_SELF", "${HOLE_TEST_SELF}"),
            ("HOLE_OUTER", "$HOLE_INNER"),
            ("HOLE_INNER", "boom"),
            ("HOLE_TEST_DIR", "/opt/data"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect()
    }

    const HOME: &str = "/home/tester";
    const PROJECT: &str = "/projects/demo";

    fn host(raw: &str) -> String {
        resolve_host_path(raw, PROJECT, HOME, &env()).unwrap()
    }

    #[test]
    fn expands_braced_and_bare_variables_and_leaves_undefined_ones() {
        let env = env();
        assert_eq!(expand_env_vars("${HOLE_TEST_ONE}/x", &env), "one/x");
        assert_eq!(expand_env_vars("$HOLE_TEST_ONE/x", &env), "one/x");
        assert_eq!(
            expand_env_vars("$HOLE_TEST_ONE/$HOLE_TEST_ONE", &env),
            "one/one"
        );
        assert_eq!(
            expand_env_vars("${HOLE_TEST_ONE}-${HOLE_TEST_TWO}", &env),
            "one-two"
        );
        assert_eq!(
            expand_env_vars("${HOLE_TEST_MISSING}/x", &env),
            "${HOLE_TEST_MISSING}/x"
        );
        assert_eq!(
            expand_env_vars("$HOLE_TEST_MISSING/x", &env),
            "$HOLE_TEST_MISSING/x"
        );
        assert_eq!(
            expand_env_vars("$HOLE_TEST_ONE/$HOLE_TEST_MISSING", &env),
            "one/$HOLE_TEST_MISSING"
        );
        assert_eq!(expand_env_vars("/plain/path", &env), "/plain/path");
        assert_eq!(expand_env_vars("/a$/b", &env), "/a$/b");
        assert_eq!(expand_env_vars("${1BAD}/${}/$", &env), "${1BAD}/${}/$");
        assert_eq!(expand_env_vars("žluť/$HOLE_TEST_ONE", &env), "žluť/one");
    }

    #[test]
    fn expanded_values_are_not_scanned_again() {
        assert_eq!(
            expand_env_vars("${HOLE_TEST_SELF}", &env()),
            "${HOLE_TEST_SELF}"
        );
        assert_eq!(expand_env_vars("${HOLE_OUTER}", &env()), "$HOLE_INNER");
    }

    #[test]
    fn strips_trailing_slashes() {
        assert_eq!(strip_trailing_slashes("/a/b/"), "/a/b");
        assert_eq!(strip_trailing_slashes("/a/b///"), "/a/b");
        assert_eq!(strip_trailing_slashes("/"), "/");
        assert_eq!(strip_trailing_slashes("a/"), "a");
        assert_eq!(strip_trailing_slashes(""), "");
    }

    #[test]
    fn resolves_host_paths() {
        assert_eq!(host("/etc/hosts"), "/etc/hosts");
        assert_eq!(host("~/.npmrc"), "/home/tester/.npmrc");
        assert_eq!(host("~"), "/home/tester");
        assert_eq!(host("sub/dir"), "/projects/demo/sub/dir");
        assert_eq!(host("${HOLE_TEST_DIR}/file"), "/opt/data/file");
        assert_eq!(host("/etc/dir/"), "/etc/dir");
        assert_eq!(host("$HOLE_TEST_DIR"), "/opt/data");
        assert_eq!(host(""), "/projects/demo");
        assert_eq!(host("~/.claude/"), "/home/tester/.claude");
        assert_eq!(host("../other/./x"), "/projects/other/x");
        assert_eq!(resolve_host_path("/a\0b", PROJECT, HOME, &env()), None);
    }

    #[test]
    fn resolves_container_paths() {
        let env = env();
        assert_eq!(
            resolve_container_path("~/.config", PROJECT, HOME, &env).unwrap(),
            "/home/tester/.config"
        );
        assert_eq!(
            resolve_container_path("libs/dep", PROJECT, HOME, &env).unwrap(),
            "/projects/demo/libs/dep"
        );
        assert_eq!(
            resolve_container_path("/opt/libs", PROJECT, HOME, &env).unwrap(),
            "/opt/libs"
        );
    }

    #[test]
    fn container_values_expand_home_to_the_sandbox_home() {
        let elsewhere: HashMap<String, String> =
            [("HOME".to_owned(), "/elsewhere".to_owned())].into();
        assert_eq!(
            expand_container_value("$HOME/.claude-work", HOME, &elsewhere),
            "/home/tester/.claude-work"
        );
        assert_eq!(
            expand_container_value("${HOME}/$HOLE_TEST_ONE", HOME, &env()),
            "/home/tester/one"
        );
    }

    #[test]
    fn home_comes_from_the_environment() {
        let env = |home: &str| -> HashMap<String, String> {
            [("HOME".to_owned(), home.to_owned())].into()
        };
        assert_eq!(home(&env("/home/someone")), Some("/home/someone"));
        assert_eq!(home(&env(" ")), None);
        assert_eq!(home(&HashMap::new()), None);
    }

    #[test]
    fn normalises_lexically() {
        assert_eq!(normalize("/home/user/./lib"), "/home/user/lib");
        assert_eq!(normalize("/home/user/project/../lib"), "/home/user/lib");
        assert_eq!(normalize("/.."), "/");
        assert_eq!(normalize("//a//b/"), "/a/b");
        assert_eq!(normalize("../a/../../b"), "../../b");
        assert!(is_within("/work/app/module", "/work/app"));
        assert!(is_within("/work/app", "/work/app/"));
        assert!(!is_within("/work/app-x", "/work/app"));
        assert!(is_within("/x", "/"));
        assert!(!is_within("/x", ""));
        assert_eq!(component_count("/"), 0);
        assert_eq!(component_count("/work/app/"), 2);
    }
}
