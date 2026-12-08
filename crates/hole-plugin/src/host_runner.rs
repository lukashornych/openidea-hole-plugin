//! [`CliRunner`] on the host's process API: `hole` and `git` under their `process:` grants.
//!
//! A call of the code has a wall-clock budget (5 s, 60 s inside `host::begin_task`); exceeding it crashes
//! the instance, and a crash ends every PTY of the page — every sandbox. So the runner never waits past
//! its deadline: it starts the program with `host::start_stream`, waits on it with `Child::wait` (which
//! takes a timeout) at most until the deadline and kills it then. `host::run_command` has no timeout of its
//! own and is not used; `host::start` may drop the head of a long output, `start_stream` keeps all of it
//! (up to 16 MiB, then reading fails) and pauses the program while the runner has not read.

use std::time::{Duration, Instant};

use hole_core::cli::{CliError, CliErrorKind, CliResult, CliRunner, command_of};
use openidea_plugin::Error;
use openidea_plugin::host::{self, Command};

/// The wall-clock budget of a call that is not inside a task.
pub const CALL_BUDGET: Duration = Duration::from_secs(5);
/// The wall-clock budget of a call while a `host::begin_task` is open.
pub const TASK_BUDGET: Duration = Duration::from_secs(60);
/// Kept free of the budget for what the call does after the program (parsing, replying) and for the time
/// the call had already run when the runner was made.
pub const MARGIN: Duration = Duration::from_secs(1);

/// Runs programs through the host until a deadline.
pub struct HostCliRunner {
    deadline: Instant,
}

impl HostCliRunner {
    /// A runner for a call with the given budget, made at the start of the call.
    pub fn for_call(budget: Duration) -> Self {
        Self {
            deadline: Instant::now() + budget.saturating_sub(MARGIN),
        }
    }
}

impl CliRunner for HostCliRunner {
    fn run_with_env(
        &self,
        program: &str,
        args: &[String],
        env: &[(String, String)],
        timeout: Duration,
    ) -> Result<CliResult, CliError> {
        let command = command_of(program, args);
        let end = (Instant::now() + timeout).min(self.deadline);
        let limit = end.saturating_duration_since(Instant::now());
        if limit.is_zero() {
            return Err(CliError::new(
                CliErrorKind::TimedOut,
                "No time left in this call",
                command,
            ));
        }
        let child = host::start_stream(
            &env.iter().fold(
                Command::new(program).args(args.iter()),
                |command, (name, value)| command.env(name, value),
            ),
            None,
            None,
        )
        .map_err(|e| {
            let kind = match e {
                // the grant is missing, or it names no executable (the program is not installed)
                Error::Denied(_) | Error::NotFound(_) | Error::Failed(_) => {
                    CliErrorKind::NotRunnable
                }
                _ => CliErrorKind::Io,
            };
            CliError::new(kind, e.to_string(), command.clone())
        })?;
        let _ = child.close_stdin();
        let mut stdout = String::new();
        let mut stderr = String::new();
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let wait = u32::try_from(left.as_millis()).unwrap_or(u32::MAX);
            let chunk = child.wait(wait).map_err(|e| {
                let _ = child.kill();
                CliError::new(
                    CliErrorKind::Io,
                    format!("Process output could not be read: {e}"),
                    command.clone(),
                )
            })?;
            stdout.push_str(&chunk.stdout);
            stderr.push_str(&chunk.stderr);
            if let Some(exit_code) = chunk.status {
                return Ok(CliResult {
                    command,
                    exit_code,
                    stdout,
                    stderr,
                });
            }
            if Instant::now() >= end {
                let _ = child.kill();
                return Err(CliError::new(
                    CliErrorKind::TimedOut,
                    format!("Process did not finish within {} ms", limit.as_millis()),
                    command,
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::mock::MockHost;

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn runs_the_program_under_its_grant_and_collects_its_output() {
        let _host = MockHost::install().with_capabilities(&["process:hole"]);
        let runner = HostCliRunner::for_call(CALL_BUDGET);
        let result = runner
            .run("hole", &args(&["version"]), Duration::from_secs(10))
            .unwrap();
        // the mock's program prints that it started and ends with 0 on the first wait
        assert_eq!(result.exit_code, 0);
        assert_eq!(result.stdout, "started: hole\n");
        assert_eq!(result.command, args(&["hole", "version"]));
    }

    #[test]
    fn a_missing_grant_is_not_runnable() {
        let _host = MockHost::install().with_capabilities(&[]);
        let error = HostCliRunner::for_call(CALL_BUDGET)
            .run("hole", &args(&["version"]), Duration::from_secs(10))
            .unwrap_err();
        assert_eq!(error.kind, CliErrorKind::NotRunnable);
        assert!(
            error.to_string().contains("[command: hole version]"),
            "{error}"
        );
    }

    #[test]
    fn no_time_left_starts_nothing() {
        let _host = MockHost::install().with_capabilities(&["process:hole"]);
        let error = HostCliRunner::for_call(MARGIN)
            .run("hole", &args(&["version"]), Duration::from_secs(10))
            .unwrap_err();
        assert_eq!(error.kind, CliErrorKind::TimedOut);
    }
}
