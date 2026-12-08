//! Where Hole's settings files are (`hole settings get global|project <dir>`), creating missing ones from
//! Hole's template (`hole settings create`), and the get → ask → create → get flow of opening one.
//!
//! Hole resolves the paths exactly as `hole start` does (including the `HOLE_SETTINGS_FILE` /
//! `HOLE_PROJECT_SETTINGS_FILE` overrides of its environment), so the plugin does not duplicate those
//! rules. `settings get` prints the absolute path and exits 0 when the file exists; otherwise it fails
//! with `settings file '<path>' does not exist; create it with '…'`, and the path is taken from that
//! message, so the UI can show where the file would be. `settings create` never overwrites: on an
//! existing file it fails with `settings file already exists: '<path>'; …`.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::{Hole, command};
use crate::cli::CliRunner;

/// Which settings file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Scope {
    /// `~/.hole/settings.json` or `HOLE_SETTINGS_FILE`.
    Global,
    /// `<project>/.hole/settings.json` or `HOLE_PROJECT_SETTINGS_FILE`.
    Project,
}

impl Scope {
    /// The scope as Hole names it: `global` or `project`.
    pub fn label(self) -> &'static str {
        match self {
            Self::Global => "global",
            Self::Project => "project",
        }
    }
}

/// A settings file as Hole reports it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SettingsFile {
    /// Absolute path.
    pub path: String,
    pub exists: bool,
}

/// What `settings create` did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Creation {
    /// Hole wrote the template.
    Created,
    /// The file existed already (e.g. created meanwhile); Hole left it alone. Hole's message.
    AlreadyExists(String),
    /// Hole failed, with its message (or why Hole could not be run).
    Failed(String),
}

/// What [`Hole::open_settings_file`] and [`Hole::create_settings_file`] found.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "outcome", rename_all = "camelCase")]
pub enum SettingsFileOutcome {
    /// The file existed: open it.
    Exists { path: String },
    /// The file was created now (or meanwhile): open it.
    Created { path: String },
    /// The file is missing and the user did not want it created.
    Cancelled { path: String },
    /// Hole failed, with its message; `path` when Hole named the file.
    Failed {
        path: Option<String>,
        message: String,
    },
}

impl SettingsFileOutcome {
    /// The file to open, when there is one.
    pub fn openable(&self) -> Option<&str> {
        match self {
            Self::Exists { path } | Self::Created { path } => Some(path),
            _ => None,
        }
    }
}

const MISSING_FILE: (&str, &str) = ("settings file '", "' does not exist");
const ALREADY_EXISTS: &str = "settings file already exists";

impl<R: CliRunner + ?Sized> Hole<'_, R> {
    /// `settings get` only resolves a path and checks a file; `create` writes a small template.
    pub const SETTINGS_TIMEOUT: Duration = Duration::from_secs(10);

    /// Asks Hole for a settings file (`hole settings get`): its path and whether it exists, or Hole's
    /// message when it cannot tell (it does not run, rejects its environment such as a relative
    /// `HOLE_SETTINGS_FILE`, or the project directory does not exist).
    ///
    /// `project_directory` is the absolute directory for [`Scope::Project`], ignored for
    /// [`Scope::Global`].
    pub fn settings_file(
        &self,
        scope: Scope,
        project_directory: &str,
    ) -> Result<SettingsFile, String> {
        let args = match scope {
            Scope::Global => command::settings_get_global(),
            Scope::Project => command::settings_get_project(project_directory),
        };
        let result = self
            .run(args, Self::SETTINGS_TIMEOUT)
            .map_err(|e| e.to_string())?;
        if result.is_success() {
            return result
                .stdout
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty())
                .filter(|path| path.starts_with('/'))
                .map(|path| SettingsFile {
                    path: path.to_owned(),
                    exists: true,
                })
                .ok_or_else(|| "Hole printed no settings file path".to_owned());
        }
        if let Some(path) = missing_path(&result.stderr) {
            return Ok(SettingsFile {
                path,
                exists: false,
            });
        }
        // e.g. not a regular file, a rejected override or a missing project directory: no link
        Err(result.error_message())
    }

    /// The home directory Hole runs with, read from where Hole puts the global settings file by default
    /// (`$HOME/.hole/settings.json`): `hole settings get global` with `HOLE_SETTINGS_FILE` added empty, which
    /// Hole treats as unset. `None` when the user's environment sets `HOLE_SETTINGS_FILE` (the host cannot
    /// replace a variable) or Hole cannot tell. The component has no environment of its own to read `HOME`
    /// from.
    pub fn home(&self) -> Option<String> {
        let env = [("HOLE_SETTINGS_FILE".to_owned(), String::new())];
        let result = self
            .runner
            .run_with_env(
                crate::HOLE_PROGRAM,
                &command::settings_get_global(),
                &env,
                Self::SETTINGS_TIMEOUT,
            )
            .ok()?;
        let path = if result.is_success() {
            result
                .stdout
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty())?
                .to_owned()
        } else {
            missing_path(&result.stderr)?
        };
        let home = path.strip_suffix("/.hole/settings.json")?;
        match home {
            "" => Some("/".to_owned()),
            home if home.starts_with('/') => Some(home.to_owned()),
            _ => None,
        }
    }

    /// Creates a settings file from Hole's template (`hole settings create`), with its parent
    /// directories.
    pub fn create_settings(&self, scope: Scope, project_directory: &str) -> Creation {
        let args = match scope {
            Scope::Global => command::settings_create_global(),
            Scope::Project => command::settings_create_project(project_directory),
        };
        match self.run(args, Self::SETTINGS_TIMEOUT) {
            Err(e) => Creation::Failed(e.to_string()),
            Ok(result) if result.is_success() => Creation::Created,
            Ok(result) if result.stderr.contains(ALREADY_EXISTS) => {
                Creation::AlreadyExists(result.error_message())
            }
            Ok(result) => Creation::Failed(result.error_message()),
        }
    }

    /// The settings file to open, asking before a missing one is created: `settings get` → (missing)
    /// `confirm_create(path)` → [`create_settings_file`](Self::create_settings_file).
    pub fn open_settings_file(
        &self,
        scope: Scope,
        project_directory: &str,
        confirm_create: impl FnOnce(&str) -> bool,
    ) -> SettingsFileOutcome {
        match self.settings_file(scope, project_directory) {
            Err(message) => SettingsFileOutcome::Failed {
                path: None,
                message,
            },
            Ok(file) if file.exists => SettingsFileOutcome::Exists { path: file.path },
            Ok(file) if !confirm_create(&file.path) => {
                SettingsFileOutcome::Cancelled { path: file.path }
            }
            Ok(_) => self.create_settings_file(scope, project_directory),
        }
    }

    /// Creates a missing settings file (`settings create`, then `settings get` for its path). A file that
    /// exists already counts as created and is left alone.
    pub fn create_settings_file(
        &self,
        scope: Scope,
        project_directory: &str,
    ) -> SettingsFileOutcome {
        if let Creation::Failed(message) = self.create_settings(scope, project_directory) {
            return SettingsFileOutcome::Failed {
                path: None,
                message,
            };
        }
        match self.settings_file(scope, project_directory) {
            Err(message) => SettingsFileOutcome::Failed {
                path: None,
                message,
            },
            Ok(file) if !file.exists => SettingsFileOutcome::Failed {
                message: format!("Hole did not create {}", file.path),
                path: Some(file.path),
            },
            Ok(file) => SettingsFileOutcome::Created { path: file.path },
        }
    }
}

/// The path from Hole's "does not exist" error line; `None` for any other error.
fn missing_path(stderr: &str) -> Option<String> {
    let (start, end) = MISSING_FILE;
    stderr.lines().find_map(|line| {
        let from = line.find(start)? + start.len();
        let length = line[from..].find(end)?;
        let path = &line[from..from + length];
        path.starts_with('/').then(|| path.to_owned())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeHole;
    use std::cell::RefCell;
    use std::fs;

    struct Fixture {
        hole: FakeHole,
        home: String,
        project: String,
    }

    impl Fixture {
        fn new() -> Self {
            let hole = FakeHole::install();
            let home = hole.root().dir("home").display().to_string();
            let project = hole.root().dir("project").display().to_string();
            hole.set_env("HOME", &home);
            Self {
                hole,
                home,
                project,
            }
        }

        fn get(&self, scope: Scope, project: &str) -> Result<SettingsFile, String> {
            Hole::new(&self.hole.runner()).settings_file(scope, project)
        }

        fn create(&self, scope: Scope) -> Creation {
            Hole::new(&self.hole.runner()).create_settings(scope, &self.project)
        }

        fn write(&self, path: &str) -> String {
            let relative = path
                .strip_prefix(&format!("{}/", self.hole.root().path().display()))
                .unwrap();
            self.hole.root().file(relative, "{}").display().to_string()
        }
    }

    fn file(path: &str, exists: bool) -> Result<SettingsFile, String> {
        Ok(SettingsFile {
            path: path.to_owned(),
            exists,
        })
    }

    #[test]
    fn global_file_existing_or_missing_with_its_path_from_holes_error() {
        let f = Fixture::new();
        let path = format!("{}/.hole/settings.json", f.home);
        assert_eq!(f.get(Scope::Global, ""), file(&path, false));
        assert!(
            !fs::exists(format!("{}/.hole", f.home)).unwrap(),
            "nothing is created"
        );
        f.write(&path);
        assert_eq!(f.get(Scope::Global, ""), file(&path, true));
        assert_eq!(
            f.hole.calls(),
            vec!["settings get global", "settings get global"]
        );
    }

    #[test]
    fn global_override_from_the_environment_is_resolved_by_hole() {
        let f = Fixture::new();
        let elsewhere = f.write(&format!(
            "{}/elsewhere/global.json",
            f.hole.root().path().display()
        ));
        f.hole.set_env("HOLE_SETTINGS_FILE", &elsewhere);
        assert_eq!(f.get(Scope::Global, ""), file(&elsewhere, true));

        f.hole.set_env("HOLE_SETTINGS_FILE", "relative.json");
        assert_eq!(
            f.get(Scope::Global, ""),
            Err("settings file path 'relative.json' must be an absolute path".to_owned()),
            "Hole rejects the override: no link"
        );
    }

    #[test]
    fn project_file_existing_missing_or_unknown() {
        let f = Fixture::new();
        let path = format!("{}/.hole/settings.json", f.project);
        assert_eq!(f.get(Scope::Project, &f.project), file(&path, false));
        f.write(&path);
        assert_eq!(f.get(Scope::Project, &f.project), file(&path, true));
        let missing = format!("{}/missing", f.hole.root().path().display());
        assert!(f.get(Scope::Project, &missing).is_err(), "Hole cannot tell");
        assert_eq!(
            f.hole.calls()[0],
            format!("settings get project {}", f.project)
        );

        let elsewhere = f.write(&format!(
            "{}/elsewhere/project.json",
            f.hole.root().path().display()
        ));
        f.hole.set_env("HOLE_PROJECT_SETTINGS_FILE", &elsewhere);
        assert_eq!(f.get(Scope::Project, &f.project), file(&elsewhere, true));
    }

    #[test]
    fn create_writes_the_template_for_both_scopes_and_never_overwrites() {
        let f = Fixture::new();
        assert_eq!(f.create(Scope::Global), Creation::Created);
        let global = format!("{}/.hole/settings.json", f.home);
        assert!(
            fs::read_to_string(&global).unwrap().contains("$schema"),
            "Hole's template"
        );
        assert_eq!(f.create(Scope::Project), Creation::Created);
        assert!(
            fs::metadata(format!("{}/.hole/settings.json", f.project))
                .unwrap()
                .is_file()
        );
        assert!(
            f.hole
                .calls()
                .contains(&format!("settings create project {}", f.project))
        );

        fs::write(&global, r#"{"profiles": {}}"#).unwrap();
        let Creation::AlreadyExists(message) = f.create(Scope::Global) else {
            panic!("expected AlreadyExists");
        };
        assert!(
            message.starts_with("settings file already exists"),
            "{message}"
        );
        assert_eq!(
            fs::read_to_string(&global).unwrap(),
            r#"{"profiles": {}}"#,
            "left alone"
        );
    }

    #[test]
    fn create_honours_the_overrides_and_reports_holes_error() {
        let f = Fixture::new();
        let root = f.hole.root().path().display().to_string();
        let nested = format!("{root}/elsewhere/nested/global.json");
        f.hole.set_env("HOLE_SETTINGS_FILE", &nested);
        assert_eq!(f.create(Scope::Global), Creation::Created);
        assert!(
            fs::metadata(&nested).unwrap().is_file(),
            "parent directories are created"
        );

        f.hole.set_env("HOLE_SETTINGS_FILE", "relative.json");
        assert_eq!(
            f.create(Scope::Global),
            Creation::Failed("settings file path 'relative.json' must be an absolute path".into())
        );
    }

    #[test]
    fn a_hole_that_cannot_run_gives_nothing() {
        let f = Fixture::new();
        let missing = f.hole.runner_for("/nonexistent/hole");
        assert!(
            Hole::new(&missing)
                .settings_file(Scope::Global, "")
                .is_err()
        );
        assert!(matches!(
            Hole::new(&missing).create_settings(Scope::Global, ""),
            Creation::Failed(_)
        ));
    }

    fn open(
        f: &Fixture,
        scope: Scope,
        answer: bool,
        asked: &RefCell<Vec<String>>,
    ) -> SettingsFileOutcome {
        Hole::new(&f.hole.runner()).open_settings_file(scope, &f.project, |path| {
            asked.borrow_mut().push(path.to_owned());
            answer
        })
    }

    #[test]
    fn an_existing_file_is_opened_without_asking() {
        let f = Fixture::new();
        let path = f.write(&format!("{}/.hole/settings.json", f.home));
        let asked = RefCell::new(Vec::new());
        let outcome = open(&f, Scope::Global, true, &asked);
        assert_eq!(outcome, SettingsFileOutcome::Exists { path: path.clone() });
        assert_eq!(outcome.openable(), Some(path.as_str()));
        assert!(asked.borrow().is_empty());
    }

    #[test]
    fn a_missing_file_is_created_after_confirmation_and_not_when_cancelled() {
        let f = Fixture::new();
        let asked = RefCell::new(Vec::new());
        let path = format!("{}/.hole/settings.json", f.project);
        assert_eq!(
            open(&f, Scope::Project, true, &asked),
            SettingsFileOutcome::Created { path: path.clone() }
        );
        assert_eq!(
            *asked.borrow(),
            vec![path.clone()],
            "asked with the path Hole reported"
        );
        assert!(fs::metadata(&path).unwrap().is_file());

        let cancelled = open(&f, Scope::Global, false, &asked);
        assert_eq!(cancelled.openable(), None);
        assert!(matches!(cancelled, SettingsFileOutcome::Cancelled { .. }));
        assert!(!fs::exists(format!("{}/.hole", f.home)).unwrap());
        assert!(!f.hole.calls().iter().any(|c| c == "settings create global"));
    }

    #[test]
    fn a_file_created_meanwhile_is_opened_as_it_is() {
        let f = Fixture::new();
        let global = format!("{}/.hole/settings.json", f.home);
        let outcome = Hole::new(&f.hole.runner()).open_settings_file(Scope::Global, "", |path| {
            fs::create_dir_all(std::path::Path::new(path).parent().unwrap()).unwrap();
            fs::write(path, r#"{"mine": true}"#).unwrap();
            true
        });
        assert_eq!(
            outcome,
            SettingsFileOutcome::Created {
                path: global.clone()
            }
        );
        assert_eq!(fs::read_to_string(&global).unwrap(), r#"{"mine": true}"#);
    }

    #[test]
    fn other_failures_carry_holes_message_without_asking() {
        let f = Fixture::new();
        f.hole.set_env("HOLE_SETTINGS_FILE", "relative.json");
        let asked = RefCell::new(Vec::new());
        assert_eq!(
            open(&f, Scope::Global, true, &asked),
            SettingsFileOutcome::Failed {
                path: None,
                message: "settings file path 'relative.json' must be an absolute path".into()
            }
        );
        assert!(asked.borrow().is_empty());
    }

    #[test]
    fn home_is_where_hole_puts_the_global_file_by_default() {
        let f = Fixture::new();
        assert_eq!(Hole::new(&f.hole.runner()).home(), Some(f.home.clone()));
        f.write(&format!("{}/.hole/settings.json", f.home));
        assert_eq!(Hole::new(&f.hole.runner()).home(), Some(f.home.clone()));
        f.hole
            .set_env("HOLE_SETTINGS_FILE", "/elsewhere/settings.json");
        assert_eq!(
            Hole::new(&f.hole.runner()).home(),
            None,
            "an override cannot be replaced"
        );
        assert_eq!(
            Hole::new(&f.hole.runner_for("/nonexistent/hole")).home(),
            None
        );
        f.hole.remove_env("HOLE_SETTINGS_FILE");
        f.hole.set_env("HOME", "/");
        assert_eq!(Hole::new(&f.hole.runner()).home(), Some("/".to_owned()));
    }

    #[test]
    fn missing_path_is_taken_only_from_the_does_not_exist_error() {
        assert_eq!(
            missing_path(
                "[ERROR] settings file '/a b/s.json' does not exist; create it with 'x'\n"
            ),
            Some("/a b/s.json".into())
        );
        assert_eq!(
            missing_path("[ERROR] settings file 'rel.json' does not exist"),
            None
        );
        assert_eq!(missing_path("[ERROR] something else"), None);
        assert_eq!(
            missing_path(
                "[INFO] settings file '/a/x.json' is read\n[ERROR] settings file '/b/y.json' does not exist"
            ),
            Some("/b/y.json".into()),
            "never across lines"
        );
    }
}
