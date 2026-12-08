//! `hole settings resolve <agent[:profile]> <dir>` (Hole 2.8.0 and newer; callers check
//! [`HoleCapability::supports_resolve`](super::version::HoleCapability::supports_resolve) first): the
//! merged settings a sandbox would run with.
//!
//! Exit 0 prints the JSON document on stdout; Hole logs to stderr even then, so stderr is ignored. Any
//! other exit carries the message `hole start` would print. Both streams can hold literal secrets: they
//! never reach an error of this module other than Hole's own message for the user, and a parse failure is
//! reported without the parser's message, which can quote the content.

use std::fmt;
use std::time::Duration;

use serde_json::Value;

use super::{Hole, command};
use crate::cli::CliRunner;
use crate::model::ResolvedSettings;

/// The failure for output that is not a JSON object.
pub const UNREADABLE: &str = "Hole printed settings the plugin could not read";

/// Why the settings could not be resolved. The message is Hole's (it may quote a settings value), or why
/// Hole could not be asked: show it to the user, never log it. `Debug` prints no content.
#[derive(Clone, PartialEq, Eq)]
pub struct ResolveError(pub String);

impl fmt::Debug for ResolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Hole's message can quote a settings value
        f.write_str("ResolveError")
    }
}

impl<R: CliRunner + ?Sized> Hole<'_, R> {
    /// `resolve` only reads the settings files; the budget guards against a hang.
    pub const RESOLVE_TIMEOUT: Duration = Duration::from_secs(10);

    /// Resolves the settings of an agent spec (`agent` or `agent:profile`) in an absolute project
    /// directory. Run it with the environment of the start that follows, so `HOLE_SETTINGS_FILE`,
    /// `HOLE_PROJECT_SETTINGS_FILE` and `$HOME` are the ones `hole start` sees.
    pub fn resolve_settings(
        &self,
        agent_spec: &str,
        project_directory: &str,
    ) -> Result<ResolvedSettings, ResolveError> {
        let result = self
            .run(
                command::settings_resolve(agent_spec, project_directory),
                Self::RESOLVE_TIMEOUT,
            )
            // a CliError names the command and the exit code, never the output of the process
            .map_err(|e| ResolveError(format!("Hole could not be run: {e}")))?;
        if !result.is_success() {
            let message = result.error_message();
            return Err(ResolveError(if message.trim().is_empty() {
                format!("Hole exited with code {}.", result.exit_code)
            } else {
                message
            }));
        }
        match serde_json::from_str::<Value>(&result.stdout) {
            Ok(Value::Object(root)) => Ok(ResolvedSettings::new(root)),
            // the parser's message can quote the content
            _ => Err(ResolveError(UNREADABLE.to_owned())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeHole;

    struct Fixture {
        hole: FakeHole,
        project: String,
    }

    impl Fixture {
        fn new() -> Self {
            let hole = FakeHole::install();
            hole.set_env("FAKE_HOLE_VERSION", "hole 2.8.0");
            let project = hole.root().dir("demo").display().to_string();
            Self { hole, project }
        }

        fn resolve(&self, spec: &str) -> Result<ResolvedSettings, ResolveError> {
            Hole::new(&self.hole.runner()).resolve_settings(spec, &self.project)
        }

        fn printing(&self, json: &str) -> &Self {
            let path = self.hole.root().file("resolved.json", json);
            self.hole
                .set_env("FAKE_HOLE_RESOLVE_JSON", &path.display().to_string());
            self
        }
    }

    #[test]
    fn the_printed_document_is_parsed_and_stderr_ignored() {
        let f = Fixture::new();
        let settings = f
            .printing(r#"{"files": {"include": {"~/.claude": "~/.claude"}}}"#)
            .resolve("claude:work")
            .unwrap();
        assert_eq!(
            settings.includes(),
            vec![("~/.claude".to_owned(), "~/.claude".to_owned())]
        );
        assert_eq!(
            f.hole.calls()[0],
            format!("settings resolve claude:work {}", f.project)
        );
    }

    #[test]
    fn no_settings_files_give_an_empty_document() {
        let f = Fixture::new();
        assert!(f.resolve("claude").unwrap().network_allow().is_empty());
    }

    #[test]
    fn invalid_json_fails_without_quoting_the_content() {
        let f = Fixture::new();
        let error = f
            .printing(r#"{"environment": {"TOKEN": "secret-value""#)
            .resolve("claude")
            .unwrap_err();
        assert_eq!(error.0, UNREADABLE);
        assert!(!format!("{error:?}").contains("secret-value"));
        assert_eq!(
            f.printing("[1, 2]").resolve("claude").unwrap_err().0,
            UNREADABLE
        );
    }

    #[test]
    fn a_failure_carries_holes_message_and_debug_hides_it() {
        let f = Fixture::new();
        f.hole.set_env("FAKE_HOLE_RESOLVE_EXIT", "1");
        f.hole.set_env(
            "FAKE_HOLE_RESOLVE_MESSAGE",
            "unknown profile 'nope'; available profiles: work",
        );
        let error = f.resolve("claude:nope").unwrap_err();
        assert_eq!(error.0, "unknown profile 'nope'; available profiles: work");
        assert!(!format!("{error:?}").contains("nope"));
    }

    #[test]
    fn an_older_hole_answers_with_its_error() {
        let f = Fixture::new();
        f.hole.remove_env("FAKE_HOLE_VERSION");
        let error = f.resolve("claude").unwrap_err();
        assert!(
            error.0.contains("invalid settings subcommand 'resolve'"),
            "{}",
            error.0
        );
    }

    #[test]
    fn runs_with_the_environment_of_the_start() {
        let f = Fixture::new();
        let global = f.hole.root().file(
            "generated-settings.json",
            r#"{"container": {"docker": true}}"#,
        );
        assert!(!f.resolve("claude").unwrap().docker_by_default());
        f.hole
            .set_env("HOLE_SETTINGS_FILE", &global.display().to_string());
        assert!(f.resolve("claude").unwrap().docker_by_default());
    }

    #[test]
    fn a_hole_that_cannot_run_is_reported() {
        let f = Fixture::new();
        let error = Hole::new(&f.hole.runner_for("/nonexistent/hole"))
            .resolve_settings("claude", &f.project)
            .unwrap_err();
        assert!(
            error.0.starts_with("Hole could not be run: "),
            "{}",
            error.0
        );
    }
}
