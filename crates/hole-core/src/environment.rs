//! The login-shell variables `hole start` would otherwise miss.
//!
//! OpenIDEA gives a program started through the process API the IDE's environment plus the variables of
//! the user's login shell, but a PTY program only the IDE's own environment (on macOS launched from the
//! Dock that lacks everything the rc files export). Hole expands `$VAR` in its settings, finds its runtime
//! and its settings files from its own environment, so the plugin reads the environment a process gets
//! (`printenv`), takes away the names the PTY already has (the page lists them by running `printenv` in a
//! PTY) and adds the rest to the PTY's environment.
//!
//! The PTY environment may only add variables (one name the IDE's environment has refuses the whole
//! spawn), at most 64 of them, each value at most 4 KiB, and never one that controls program loading.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use crate::cli::{CliError, CliRunner};

/// The program that lists the environment; unlike `env` it cannot run another program.
pub const PRINTENV_PROGRAM: &str = "printenv";

pub const PRINTENV_TIMEOUT: Duration = Duration::from_secs(5);

/// Variables the PTY environment takes at most: 64, one of them the plugin's own `TERM`.
pub const MAX_ADDED: usize = 63;
const MAX_NAME_BYTES: usize = 256;
const MAX_VALUE_BYTES: usize = 4096;

/// Names the IDE's terminal sets itself, or that belong to the shell that ran `printenv`.
const TERMINAL_OWN: &[&str] = &[
    "TERM",
    "COLORTERM",
    "TERM_PROGRAM",
    "TERM_PROGRAM_VERSION",
    "PWD",
    "OLDPWD",
    "SHLVL",
    "_",
];

/// The variables to add to the PTY environment of `hole start`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Missing {
    pub variables: BTreeMap<String, String>,
    /// Missing variables left out because they exceed the PTY's limits.
    pub left_out: usize,
}

/// The variables a process has and the PTY (whose names are `inherited`) lacks, within the PTY's limits.
pub fn read_missing(
    runner: &impl CliRunner,
    inherited: &BTreeSet<String>,
) -> Result<Missing, CliError> {
    let listing = runner.run(PRINTENV_PROGRAM, &[], PRINTENV_TIMEOUT)?;
    if listing.exit_code != 0 {
        return Err(CliError::failed(
            &listing,
            "The environment could not be listed",
        ));
    }
    let parsed = entries(&listing.stdout);
    let mut seen = BTreeSet::new();
    // a name twice means a line of a value looked like an assignment
    let ambiguous = !parsed.iter().all(|(name, _)| seen.insert(name.as_str()))
        || listing
            .stdout
            .lines()
            .any(|line| assignment_name(line).is_none());
    let mut candidates: Vec<(String, String)> = parsed
        .into_iter()
        .filter(|(name, _)| !inherited.contains(name) && may_add(name))
        .collect();
    let mut kept = BTreeSet::new();
    candidates.retain(|(name, _)| kept.insert(name.clone()));
    let variables = if ambiguous {
        // a value spans lines: only `printenv NAME` tells where each one ends (BSD's takes a single name);
        // a name that cannot be read is left out, the others still go
        candidates
            .into_iter()
            .filter_map(|(name, _)| {
                let result = runner
                    .run(
                        PRINTENV_PROGRAM,
                        std::slice::from_ref(&name),
                        PRINTENV_TIMEOUT,
                    )
                    .ok()
                    .filter(|result| result.exit_code == 0)?;
                let value = result.stdout.strip_suffix('\n').unwrap_or(&result.stdout);
                Some((name, value.to_owned()))
            })
            .collect()
    } else {
        candidates
    };
    Ok(within_limits(variables))
}

fn within_limits(variables: Vec<(String, String)>) -> Missing {
    let total = variables.len();
    let mut fitting: Vec<(String, String)> = variables
        .into_iter()
        .filter(|(name, value)| {
            name.len() <= MAX_NAME_BYTES && value.len() <= MAX_VALUE_BYTES && !value.contains('\0')
        })
        .collect();
    // Hole's own switches first, then by name: a cut is the same on every start
    fitting
        .sort_by(|(a, _), (b, _)| (!a.starts_with("HOLE_"), a).cmp(&(!b.starts_with("HOLE_"), b)));
    fitting.truncate(MAX_ADDED);
    Missing {
        left_out: total - fitting.len(),
        variables: fitting.into_iter().collect(),
    }
}

/// `NAME=value` entries; a line that is not an assignment continues the value before it.
fn entries(listing: &str) -> Vec<(String, String)> {
    let mut entries: Vec<(String, String)> = Vec::new();
    for line in listing.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        match assignment_name(line) {
            Some(name) => entries.push((name.to_owned(), line[name.len() + 1..].to_owned())),
            None => {
                if let Some((_, value)) = entries.last_mut() {
                    value.push('\n');
                    value.push_str(line);
                }
            }
        }
    }
    // the listing ends with a newline, which is no part of the last value
    if let Some((_, value)) = entries.last_mut()
        && listing.ends_with('\n')
        && value.ends_with('\n')
    {
        value.pop();
    }
    entries
}

fn assignment_name(line: &str) -> Option<&str> {
    let (name, _) = line.split_once('=')?;
    let mut chars = name.chars();
    let first = chars.next()?;
    (first.is_ascii_alphabetic() || first == '_')
        .then_some(())
        .filter(|()| chars.all(|c| c.is_ascii_alphanumeric() || c == '_'))
        .map(|()| name)
}

fn may_add(name: &str) -> bool {
    !TERMINAL_OWN.contains(&name) && !controls_loading(name)
}

/// The names OpenIDEA refuses in a PTY environment because they change what a program loads.
fn controls_loading(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    upper.starts_with("LD_")
        || upper.starts_with("DYLD_")
        || matches!(
            upper.as_str(),
            "GCONV_PATH"
                | "PYTHONSTARTUP"
                | "GIT_SSH_COMMAND"
                | "GIT_SSH"
                | "GIT_EXEC_PATH"
                | "GIT_CONFIG_PARAMETERS"
                | "GIT_CONFIG_COUNT"
                | "NODE_OPTIONS"
                | "NODE_PATH"
                | "PYTHONPATH"
                | "PYTHONHOME"
                | "RUBYOPT"
                | "RUBYLIB"
                | "PERL5OPT"
                | "PERL5LIB"
                | "JAVA_TOOL_OPTIONS"
                | "_JAVA_OPTIONS"
                | "JDK_JAVA_OPTIONS"
                | "BASH_ENV"
                | "ENV"
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::StdCliRunner;

    fn runner(variables: &[(&str, &str)]) -> StdCliRunner {
        let mut runner = StdCliRunner::with_path();
        for (name, value) in variables {
            runner
                .environment
                .insert((*name).to_owned(), (*value).to_owned());
        }
        runner
    }

    fn inherited(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|n| (*n).to_owned()).collect()
    }

    #[test]
    fn adds_what_the_pty_lacks() {
        let runner = runner(&[
            ("PROJECT_PATH", "/home/user/project"),
            ("HOME", "/home/user"),
        ]);
        let missing = read_missing(&runner, &inherited(&["PATH", "HOME"])).unwrap();
        assert_eq!(
            missing.variables,
            BTreeMap::from([("PROJECT_PATH".to_owned(), "/home/user/project".to_owned())])
        );
        assert_eq!(missing.left_out, 0);
    }

    #[test]
    fn never_adds_terminal_or_loader_variables() {
        let runner = runner(&[
            ("TERM", "dumb"),
            ("COLORTERM", "24bit"),
            ("LD_LIBRARY_PATH", "/opt/lib"),
            ("DYLD_LIBRARY_PATH", "/opt/lib"),
            ("BASH_ENV", "/home/user/.bashenv"),
            ("NODE_OPTIONS", "--require x"),
            ("API_URL", "https://example.com"),
        ]);
        let missing = read_missing(&runner, &inherited(&["PATH"])).unwrap();
        assert_eq!(
            missing.variables.keys().collect::<Vec<_>>(),
            vec!["API_URL"]
        );
    }

    #[test]
    fn a_multi_line_value_is_read_exactly() {
        // the second line of the value looks like a variable of its own
        let runner = runner(&[
            ("CERT", "-----BEGIN-----\nFORGED=yes\nABCD==\n-----END-----"),
            ("PLAIN", "a=b"),
        ]);
        let missing = read_missing(&runner, &inherited(&["PATH"])).unwrap();
        assert_eq!(
            missing.variables,
            BTreeMap::from([
                (
                    "CERT".to_owned(),
                    "-----BEGIN-----\nFORGED=yes\nABCD==\n-----END-----".to_owned()
                ),
                ("PLAIN".to_owned(), "a=b".to_owned()),
            ])
        );
    }

    #[test]
    fn a_value_line_that_looks_like_a_variable_never_replaces_it() {
        // every line is an assignment, but `PLAIN` appears twice
        let runner = runner(&[("A", "x\nPLAIN=forged"), ("PLAIN", "real")]);
        let missing = read_missing(&runner, &inherited(&["PATH"])).unwrap();
        assert_eq!(
            missing.variables,
            BTreeMap::from([
                ("A".to_owned(), "x\nPLAIN=forged".to_owned()),
                ("PLAIN".to_owned(), "real".to_owned()),
            ])
        );
    }

    #[test]
    fn keeps_to_the_pty_limits() {
        let mut variables: Vec<(String, String)> = (0..70)
            .map(|i| (format!("VAR_{i:02}"), "x".to_owned()))
            .collect();
        variables.push(("HOLE_RUNTIME".to_owned(), "podman".to_owned()));
        variables.push(("LONG".to_owned(), "y".repeat(MAX_VALUE_BYTES + 1)));
        let missing = within_limits(variables);
        assert_eq!(missing.variables.len(), MAX_ADDED);
        assert!(missing.variables.contains_key("HOLE_RUNTIME"));
        assert!(missing.variables.contains_key("VAR_00"));
        assert!(!missing.variables.contains_key("VAR_69"));
        assert!(!missing.variables.contains_key("LONG"));
        assert_eq!(missing.left_out, 72 - MAX_ADDED);
    }

    #[test]
    fn a_failed_listing_is_an_error() {
        let mut runner = runner(&[]);
        runner
            .programs
            .insert(PRINTENV_PROGRAM.to_owned(), "/nonexistent/printenv".into());
        assert!(read_missing(&runner, &inherited(&[])).is_err());
    }
}
