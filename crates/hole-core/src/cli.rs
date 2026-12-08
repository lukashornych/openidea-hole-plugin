//! Running short-lived command line programs (`hole list`, `hole version`, `git worktree list`): the
//! [`CliRunner`] seam, its result and its error.
//!
//! The component runs programs through the host (`hole-plugin`); tests run them with
//! `std::process::Command` (`testing::StdCliRunner`). Not for `hole start`, which is the PTY program of a
//! tab and never runs through a runner.

use std::fmt;
use std::time::Duration;

/// Runs a program to its end and captures its output.
pub trait CliRunner {
    /// Runs `program` with `args`, passed as they are (no shell), with `env` added to the environment it
    /// inherits, and waits at most `timeout`. A variable the environment has already makes the call fail
    /// ([`CliErrorKind::NotRunnable`]): the host only adds variables, it never replaces one.
    ///
    /// Returns the result whatever the exit code; fails only when the program could not run, did not
    /// finish in time or its output could not be read. Implementations never put the environment into
    /// the error.
    fn run_with_env(
        &self,
        program: &str,
        args: &[String],
        env: &[(String, String)],
        timeout: Duration,
    ) -> Result<CliResult, CliError>;

    /// [`run_with_env`](Self::run_with_env) without added variables.
    fn run(
        &self,
        program: &str,
        args: &[String],
        timeout: Duration,
    ) -> Result<CliResult, CliError> {
        self.run_with_env(program, args, &[], timeout)
    }
}

/// The outcome of a finished program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CliResult {
    /// The program followed by its arguments.
    pub command: Vec<String>,
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Prefix of Hole's error lines (uncoloured: Hole colours them only on a terminal).
const ERROR_PREFIX: &str = "[ERROR]";

impl CliResult {
    /// Returns `true` when the program exited with code 0.
    pub fn is_success(&self) -> bool {
        self.exit_code == 0
    }

    /// Returns the first non-blank line of stderr, trimmed, or an empty string. Used in error messages;
    /// the full stderr may be long.
    pub fn first_stderr_line(&self) -> String {
        self.stderr
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or_default()
            .to_owned()
    }

    /// Returns Hole's error message: the first `[ERROR] …` line of stderr without the prefix (Hole may
    /// print `[INFO] …` lines before it), or [`first_stderr_line`](Self::first_stderr_line) when there is
    /// none.
    pub fn error_message(&self) -> String {
        self.stderr
            .lines()
            .map(str::trim)
            .find_map(|line| line.strip_prefix(ERROR_PREFIX))
            .map(|message| message.trim().to_owned())
            .unwrap_or_else(|| self.first_stderr_line())
    }
}

/// Why a program call failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CliErrorKind {
    /// The program could not be started: it is missing, or the plugin may not run it.
    NotRunnable,
    /// The program did not finish in time and was ended.
    TimedOut,
    /// The output could not be read.
    Io,
    /// The program exited with a non-zero code.
    Failed,
    /// The program printed something that is not what was expected.
    Unreadable,
}

/// A program could not be run, did not finish in time, failed or printed something that could not be
/// understood. Its [`Display`](fmt::Display) always names the command, and the exit code when there is
/// one, so it can be logged as it is; it never holds the environment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CliError {
    pub kind: CliErrorKind,
    /// What went wrong, without the command.
    pub message: String,
    /// The program followed by its arguments.
    pub command: Vec<String>,
    /// The exit code, `None` when the program did not start or did not finish.
    pub exit_code: Option<i32>,
    /// The first non-blank stderr line of the program, empty when unknown.
    pub error_output: String,
}

impl CliError {
    /// An error without an exit code (the program did not start or did not finish).
    pub fn new(kind: CliErrorKind, message: impl Into<String>, command: Vec<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            command,
            exit_code: None,
            error_output: String::new(),
        }
    }

    /// The error for a program that exited with a non-zero code; the first stderr line is appended to
    /// the message and kept as [`error_output`](Self::error_output).
    pub fn failed(result: &CliResult, message: &str) -> Self {
        let line = result.first_stderr_line();
        Self {
            kind: CliErrorKind::Failed,
            message: if line.is_empty() {
                message.to_owned()
            } else {
                format!("{message}: {line}")
            },
            command: result.command.clone(),
            exit_code: Some(result.exit_code),
            error_output: line,
        }
    }

    /// The error for output that could not be understood. `reason` must not quote the output.
    pub fn unreadable(result: &CliResult, reason: &str) -> Self {
        Self {
            kind: CliErrorKind::Unreadable,
            message: reason.to_owned(),
            command: result.command.clone(),
            exit_code: Some(result.exit_code),
            error_output: String::new(),
        }
    }
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} [command: {}", self.message, self.command.join(" "))?;
        if let Some(code) = self.exit_code {
            write!(f, ", exit code: {code}")?;
        }
        write!(f, "]")
    }
}

impl std::error::Error for CliError {}

/// The program followed by its arguments, as a command line for messages.
pub fn command_of(program: &str, args: &[String]) -> Vec<String> {
    let mut command = Vec::with_capacity(args.len() + 1);
    command.push(program.to_owned());
    command.extend(args.iter().cloned());
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(exit_code: i32, stderr: &str) -> CliResult {
        CliResult {
            command: vec!["hole".into(), "list".into()],
            exit_code,
            stdout: String::new(),
            stderr: stderr.into(),
        }
    }

    #[test]
    fn hole_error_line_wins_over_earlier_info_lines() {
        let r = result(
            1,
            "\n  \n[INFO] building\n[ERROR]  no docker \n[ERROR] second\n",
        );
        assert_eq!(r.first_stderr_line(), "[INFO] building");
        assert_eq!(r.error_message(), "no docker");
        assert_eq!(
            result(1, " plain failure\n").error_message(),
            "plain failure"
        );
        assert_eq!(result(1, "").error_message(), "");
    }

    #[test]
    fn failure_names_the_command_exit_code_and_first_stderr_line() {
        let e = CliError::failed(&result(3, "\n[ERROR] boom\n"), "`hole list --json` failed");
        assert_eq!(e.kind, CliErrorKind::Failed);
        assert_eq!(e.exit_code, Some(3));
        assert_eq!(e.error_output, "[ERROR] boom");
        assert_eq!(
            e.to_string(),
            "`hole list --json` failed: [ERROR] boom [command: hole list, exit code: 3]"
        );
        let started = CliError::new(CliErrorKind::NotRunnable, "denied", command_of("git", &[]));
        assert_eq!(started.to_string(), "denied [command: git]");
    }
}
