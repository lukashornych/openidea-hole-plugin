//! Hole's CLI: the commands the plugin runs, their clients and the parsers of their machine-readable
//! output, plus the rules for editing Hole's settings files.
//!
//! [`Hole`] runs the commands through a [`CliRunner`]; everything else is pure.

pub mod command;
pub mod entries;
pub mod instance_id;
pub mod libraries;
pub mod list;
pub mod locator;
pub mod modify;
pub mod resolve;
pub mod settings;
pub mod start;
pub mod version;

use std::time::Duration;

use crate::HOLE_PROGRAM;
use crate::cli::{CliError, CliResult, CliRunner};

/// The Hole CLI, run through a [`CliRunner`]. Each method blocks until Hole answers or its time budget
/// ends; the budgets are upper bounds, and a runner may cut them further (the component's call budget).
pub struct Hole<'r, R: CliRunner + ?Sized> {
    runner: &'r R,
}

impl<'r, R: CliRunner + ?Sized> Hole<'r, R> {
    pub fn new(runner: &'r R) -> Self {
        Self { runner }
    }

    fn run(&self, args: Vec<String>, timeout: Duration) -> Result<CliResult, CliError> {
        self.runner.run(HOLE_PROGRAM, &args, timeout)
    }
}

/// The contract with a real Hole, opt-in: `HOLE_REAL_BINARY=$(command -v hole) cargo test -- --ignored
/// real_hole`. Needs a container engine for `hole list`; changes nothing.
#[cfg(test)]
mod real_hole {
    use super::settings::Scope;
    use super::*;
    use crate::testing::StdCliRunner;

    #[test]
    #[ignore = "needs a real Hole: HOLE_REAL_BINARY=$(command -v hole)"]
    fn real_hole() {
        let binary = std::env::var("HOLE_REAL_BINARY").expect("HOLE_REAL_BINARY is not set");
        let runner = StdCliRunner {
            environment: std::env::vars().collect(),
            programs: [(HOLE_PROGRAM.to_owned(), binary.into())].into(),
        };
        let hole = Hole::new(&runner);

        let capability = hole.probe();
        assert!(capability.is_supported(), "{capability:?}");
        hole.list(None).expect("hole list --json --no-gc");
        let global = hole
            .settings_file(Scope::Global, "")
            .expect("hole settings get global");
        assert!(global.path.starts_with('/'), "{global:?}");
        let directory = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .display()
            .to_string();
        hole.settings_file(Scope::Project, &directory)
            .expect("hole settings get project");
        if capability.supports_resolve() {
            hole.resolve_settings("claude", &directory)
                .expect("hole settings resolve");
        }
    }
}
