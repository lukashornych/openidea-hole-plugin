//! Preparing a `hole start`: probe Hole, resolve the settings when Hole can (2.8.0+), choose an instance
//! ID and build the arguments. The page then runs `hole start` as the program of the tab's terminal.

use serde::Serialize;

use super::command::{self, SessionHook, StartMode};
use super::locator::resolve_project_directory;
use super::version::CapabilityStatus;
use super::{Hole, instance_id};
use crate::cli::CliRunner;
use crate::model::{ResolvedSettings, SandboxConfig};
use crate::paths::component_count;

/// What the page needs to start the terminal.
#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreparedStart {
    /// The instance ID passed with `--instance-id`.
    pub instance_id: String,
    /// The arguments of `hole` (the program is `hole`).
    pub args: Vec<String>,
    /// The absolute project directory, `None` when it could not be resolved (Hole still resolves the
    /// typed path against the working directory).
    pub project_directory: Option<String>,
    /// The host folder mounted for pasted images, `None` without image paste.
    pub paste_folder: Option<String>,
}

impl std::fmt::Debug for PreparedStart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // the arguments hold the agent arguments, which may hold secrets
        f.debug_struct("PreparedStart")
            .field("instance_id", &self.instance_id)
            .field("project_directory", &self.project_directory)
            .finish_non_exhaustive()
    }
}

/// Why nothing was started, as a notification for the user. The body may quote a settings value (Hole's
/// message of a refused `settings resolve`): show it, never log it.
#[derive(Clone, PartialEq, Eq)]
pub struct StartRefusal {
    pub title: String,
    pub body: String,
    /// A short reason without Hole's message, safe to log.
    pub reason: &'static str,
}

impl std::fmt::Debug for StartRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "StartRefusal({})", self.reason)
    }
}

/// The name of a project folder shown in titles and messages: the last path element, or the whole path
/// for a root.
pub fn project_folder(directory: &str) -> String {
    if component_count(directory) == 0 {
        return directory.to_owned();
    }
    directory
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(directory)
        .to_owned()
}

/// What the session tracking of a start is decided from. The settings can hold secrets: never logged.
pub struct SessionContext<'a> {
    pub instance_id: &'a str,
    pub settings: &'a ResolvedSettings,
    pub project_directory: &'a str,
    pub debug: bool,
}

fn refused(
    config: &SandboxConfig,
    directory: &str,
    restart: bool,
    not_started: &str,
    message: String,
) -> StartRefusal {
    let message = if message.trim().is_empty() {
        "Hole gave no reason.".to_owned()
    } else {
        message
    };
    StartRefusal {
        title: not_started.into(),
        body: format!(
            "{} '{}' in '{}': {message}",
            if restart {
                "Cannot restart"
            } else {
                "Cannot start"
            },
            config.agent_spec(),
            project_folder(directory)
        ),
        reason: "Hole refused the settings",
    }
}

impl<R: CliRunner + ?Sized> Hole<'_, R> {
    /// Prepares a start (or a restart, which only changes the texts).
    ///
    /// `ide_project_root` resolves the typed project path (`None` when the plugin may not read it: the
    /// settings are then not resolved, and Hole reports problems in the tab); `home` resolves `~` (`None`
    /// leaves such a path unresolved as well); `random_below(n)` returns a random number in `0..n`.
    pub fn prepare_start(
        &self,
        config: &SandboxConfig,
        mode: StartMode,
        restart: bool,
        ide_project_root: Option<&str>,
        home: Option<&str>,
        mut random_below: impl FnMut(usize) -> usize,
    ) -> Result<PreparedStart, StartRefusal> {
        self.prepare_start_with(
            config,
            mode,
            restart,
            ide_project_root,
            home,
            |_| None,
            |_| None,
            &mut random_below,
        )
    }

    /// [`prepare_start`](Self::prepare_start) with the folders of the start: `paste_folder(instance_id)`
    /// creates the instance's image paste folder and returns its host path (`None`: no image paste);
    /// `session_hook` decides the session tracking of the start, called only when the settings were resolved
    /// (`None`: the start is not tracked).
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_start_with(
        &self,
        config: &SandboxConfig,
        mode: StartMode,
        restart: bool,
        ide_project_root: Option<&str>,
        home: Option<&str>,
        mut paste_folder: impl FnMut(&str) -> Option<String>,
        mut session_hook: impl FnMut(&SessionContext<'_>) -> Option<SessionHook>,
        random_below: &mut impl FnMut(usize) -> usize,
    ) -> Result<PreparedStart, StartRefusal> {
        let not_started = if restart {
            "Hole sandbox not restarted"
        } else {
            "Hole sandbox not started"
        };
        let capability = self.probe();
        if !capability.can_start() {
            return Err(StartRefusal {
                title: match capability.status {
                    CapabilityStatus::NotFound => "Hole not found".into(),
                    CapabilityStatus::Unsupported => "Hole update needed".into(),
                    _ => not_started.into(),
                },
                body: capability.message,
                reason: "Hole cannot start sandboxes",
            });
        }
        // Hole gets the path without a shell, so `~` is expanded here
        let typed = config.project_path.trim();
        let mut config = config.clone();
        if typed == "~" || typed.starts_with("~/") {
            let Some(home) = home else {
                return Err(StartRefusal {
                    title: not_started.into(),
                    body: format!(
                        "The project path '{typed}' starts with ~, but the plugin cannot tell your home directory \
                         (Hole did not say; for example HOLE_SETTINGS_FILE is set). Use an absolute path."
                    ),
                    reason: "the home directory is unknown",
                });
            };
            config.project_path = format!("{home}{}", &typed[1..]);
        }
        let config = &config;
        let typed = config.project_path.trim();
        let project_directory = ide_project_root
            .and_then(|root| resolve_project_directory(root, typed, home.unwrap_or_default()));
        let mut resolved = None;
        if capability.supports_resolve()
            && let Some(directory) = &project_directory
        {
            match self.resolve_settings(&config.agent_spec(), directory) {
                Ok(settings) => resolved = Some(settings),
                Err(e) => return Err(refused(config, directory, restart, not_started, e.0)),
            }
        }
        let instance_id = instance_id::generate(&mut *random_below);
        // before the spawn: Hole skips a missing library with only a warning
        let paste = if config.image_paste {
            paste_folder(&instance_id)
        } else {
            None
        };
        let hook = match (&resolved, &project_directory) {
            (Some(settings), Some(directory)) => session_hook(&SessionContext {
                instance_id: &instance_id,
                settings,
                project_directory: directory,
                debug: mode == StartMode::Debug,
            }),
            _ => None,
        };
        let args = command::start(config, &instance_id, mode, paste.as_deref(), hook.as_ref())
            .map_err(|e| StartRefusal {
                title: not_started.into(),
                body: e.0,
                reason: "the start command could not be built",
            })?;
        // the IDE's terminal takes at most 256 arguments of 4096 UTF-16 units, without NUL
        if args.len() > 256
            || args
                .iter()
                .any(|arg| arg.encode_utf16().count() > 4096 || arg.contains('\0'))
        {
            return Err(StartRefusal {
                title: not_started.into(),
                body: "The agent arguments do not fit a terminal: at most 256 arguments of 4096 characters each."
                    .into(),
                reason: "the arguments do not fit a terminal",
            });
        }
        Ok(PreparedStart {
            instance_id,
            args,
            project_directory,
            paste_folder: paste,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeHole;

    fn zero(_: usize) -> usize {
        0
    }

    struct Fixture {
        hole: FakeHole,
        root: String,
    }

    impl Fixture {
        fn new() -> Self {
            let hole = FakeHole::install();
            let root = hole.root().dir("acme-cms").display().to_string();
            Self { hole, root }
        }

        fn prepare(
            &self,
            config: &SandboxConfig,
            mode: StartMode,
            restart: bool,
        ) -> Result<PreparedStart, StartRefusal> {
            Hole::new(&self.hole.runner()).prepare_start(
                config,
                mode,
                restart,
                Some(&self.root),
                Some("/home/user"),
                zero,
            )
        }
    }

    #[test]
    fn a_supported_hole_gives_the_arguments_and_a_new_instance_id() {
        let f = Fixture::new();
        let prepared = f
            .prepare(&SandboxConfig::default(), StartMode::Agent, false)
            .unwrap();
        assert_eq!(prepared.instance_id, "aaaaaa");
        assert_eq!(
            prepared.args,
            vec!["start", "claude", ".", "--instance-id", "aaaaaa"]
        );
        assert_eq!(prepared.project_directory.as_deref(), Some(f.root.as_str()));
        assert_eq!(f.hole.calls(), vec!["version"], "no resolve below 2.8.0");

        let debug = f
            .prepare(&SandboxConfig::default(), StartMode::Debug, false)
            .unwrap();
        assert!(debug.args.contains(&"-d".to_owned()));
    }

    #[test]
    fn settings_are_resolved_from_two_eight_and_a_refusal_names_the_agent_and_the_project() {
        let f = Fixture::new();
        f.hole.set_env("FAKE_HOLE_VERSION", "hole 2.8.0");
        let config = SandboxConfig {
            profile: "nope".into(),
            ..SandboxConfig::default()
        };
        f.prepare(&config, StartMode::Agent, false).unwrap();
        assert_eq!(
            f.hole.calls()[1],
            format!("settings resolve claude:nope {}", f.root)
        );

        f.hole.set_env("FAKE_HOLE_RESOLVE_EXIT", "1");
        f.hole
            .set_env("FAKE_HOLE_RESOLVE_MESSAGE", "unknown profile 'nope'");
        let refusal = f.prepare(&config, StartMode::Agent, false).unwrap_err();
        assert_eq!(refusal.title, "Hole sandbox not started");
        assert_eq!(
            refusal.body,
            "Cannot start 'claude:nope' in 'acme-cms': unknown profile 'nope'"
        );
        assert!(
            !format!("{refusal:?}").contains("unknown profile"),
            "Debug holds no Hole message"
        );
        let restart = f.prepare(&config, StartMode::Agent, true).unwrap_err();
        assert_eq!(restart.title, "Hole sandbox not restarted");
        assert!(
            restart.body.starts_with("Cannot restart 'claude:nope'"),
            "{}",
            restart.body
        );
    }

    #[test]
    fn an_unresolvable_project_directory_skips_the_resolve() {
        let f = Fixture::new();
        f.hole.set_env("FAKE_HOLE_VERSION", "hole 2.8.0");
        let prepared = Hole::new(&f.hole.runner())
            .prepare_start(
                &SandboxConfig::default(),
                StartMode::Agent,
                false,
                None,
                None,
                zero,
            )
            .unwrap();
        assert_eq!(prepared.project_directory, None);
    }

    #[test]
    fn a_home_path_is_expanded_or_refused_when_the_home_is_unknown() {
        let f = Fixture::new();
        let home_path = SandboxConfig {
            project_path: "~/src".into(),
            ..SandboxConfig::default()
        };
        let prepared = f.prepare(&home_path, StartMode::Agent, false).unwrap();
        assert_eq!(
            prepared.args[2], "/home/user/src",
            "Hole gets the path without a shell"
        );
        assert_eq!(
            prepared.project_directory.as_deref(),
            Some("/home/user/src")
        );
        let refusal = Hole::new(&f.hole.runner())
            .prepare_start(
                &home_path,
                StartMode::Agent,
                false,
                Some(&f.root),
                None,
                zero,
            )
            .unwrap_err();
        assert_eq!(refusal.reason, "the home directory is unknown");
    }

    #[test]
    fn a_hole_that_cannot_start_refuses_with_the_probes_message() {
        let f = Fixture::new();
        f.hole.set_env("FAKE_HOLE_MODE", "old");
        let old = f
            .prepare(&SandboxConfig::default(), StartMode::Agent, false)
            .unwrap_err();
        assert_eq!(old.title, "Hole update needed");
        assert_eq!(
            old.body,
            "This plugin needs Hole 2.6.0 or newer. Run `hole update`."
        );

        let missing = Hole::new(&f.hole.runner_for("/nonexistent/hole"))
            .prepare_start(
                &SandboxConfig::default(),
                StartMode::Agent,
                false,
                Some(&f.root),
                None,
                zero,
            )
            .unwrap_err();
        assert_eq!(missing.title, "Hole not found");

        f.hole.remove_env("FAKE_HOLE_MODE");
        f.hole.set_env("FAKE_HOLE_VERSION", "hole two");
        assert!(
            f.prepare(&SandboxConfig::default(), StartMode::Agent, false)
                .is_ok(),
            "an unknown version still starts: Hole shows its own error in the tab"
        );
    }

    #[test]
    fn a_blank_agent_is_refused() {
        let f = Fixture::new();
        let blank = SandboxConfig {
            agent: " ".into(),
            ..SandboxConfig::default()
        };
        assert_eq!(
            f.prepare(&blank, StartMode::Agent, false).unwrap_err().body,
            "Agent must not be blank."
        );
    }

    #[test]
    fn arguments_the_terminal_would_refuse_are_refused_before_a_tab_opens() {
        let f = Fixture::new();
        let long = SandboxConfig {
            agent_args: "x".repeat(4097),
            ..SandboxConfig::default()
        };
        assert_eq!(
            f.prepare(&long, StartMode::Agent, false)
                .unwrap_err()
                .reason,
            "the arguments do not fit a terminal"
        );
        let many = SandboxConfig {
            agent_args: "a ".repeat(260),
            ..SandboxConfig::default()
        };
        assert!(f.prepare(&many, StartMode::Agent, false).is_err());
        let fits = SandboxConfig {
            agent_args: "ž".repeat(4096),
            ..SandboxConfig::default()
        };
        assert!(f.prepare(&fits, StartMode::Agent, false).is_ok());
    }

    #[test]
    fn project_folder_is_the_last_path_element() {
        assert_eq!(project_folder("/work/acme-cms"), "acme-cms");
        assert_eq!(project_folder("/work/acme-cms/"), "acme-cms");
        assert_eq!(project_folder("/"), "/");
    }
}
