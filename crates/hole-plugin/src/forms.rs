//! The facts the sandbox form shows and validates (`formChecks`), and its command preview (`preview`).

use hole_core::HOLE_PROGRAM;
use hole_core::cli::CliRunner;
use hole_core::hole::Hole;
use hole_core::hole::command::{self, StartMode};
use hole_core::hole::locator::{BUILTIN_AGENTS, profile_names, resolve_project_directory};
use hole_core::hole::settings::{Scope, SettingsFile};
use hole_core::model::SandboxConfig;
use serde::Serialize;

use crate::hostfs::{self, PathState};

/// The reply to `formChecks`. A fact the plugin may not check is unknown (`null`), not an error.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FormChecks {
    /// The project path the checks were made for, as typed.
    pub project_path: String,
    /// The resolved project directory; `None` when the value is not a valid path or `~` cannot be resolved.
    pub project_directory: Option<String>,
    pub project_directory_exists: Option<bool>,
    pub global_settings: Option<SettingsFile>,
    pub project_settings: Option<SettingsFile>,
    /// Library paths (as typed) known not to exist.
    pub missing_libraries: Vec<String>,
    pub agents: Vec<String>,
    pub profiles: Vec<String>,
    /// The settings turn the Docker-in-Docker sidecar on (`container.docker`, Hole 2.8.0+).
    pub docker_by_settings: bool,
}

/// Checks the form's values. Relative paths are resolved against the IDE project root only here; the
/// command keeps them as typed. Suggestions and the settings links fall back to the project root while the
/// typed path is not a directory.
pub fn checks(
    runner: &impl CliRunner,
    config: &SandboxConfig,
    project_root: Option<&str>,
) -> FormChecks {
    let hole = Hole::new(runner);
    let needs_home = config.project_path.trim().starts_with('~')
        || config
            .libraries
            .iter()
            .any(|l| l.path.trim().starts_with('~'));
    let home = if needs_home { hole.home() } else { None };
    let resolve = |typed: &str| -> Option<String> {
        let root = project_root?;
        if typed.trim().starts_with('~') && home.is_none() {
            return None;
        }
        resolve_project_directory(root, typed, home.as_deref().unwrap_or_default())
    };
    let project_directory = resolve(&config.project_path);
    let exists = project_directory
        .as_deref()
        .and_then(|d| hostfs::stat(d, project_root).is_directory());
    let base = match (exists, &project_directory) {
        (Some(false), _) | (_, None) => project_root.map(str::to_owned),
        (_, Some(directory)) => Some(directory.clone()),
    };
    let global = hole.settings_file(Scope::Global, "").ok();
    let project = base
        .as_deref()
        .and_then(|b| hole.settings_file(Scope::Project, b).ok());
    let documents: Vec<String> = [&global, &project]
        .into_iter()
        .flatten()
        .filter(|f| f.exists)
        .filter_map(|f| hostfs::read_text(&f.path, project_root))
        .collect();
    let missing_libraries = config
        .libraries
        .iter()
        .filter(|l| !l.is_blank())
        .filter(|l| {
            resolve(&l.path)
                .is_some_and(|path| hostfs::stat(&path, project_root) == PathState::Missing)
        })
        .map(|l| l.path.trim().to_owned())
        .collect();
    let docker_by_settings = !config.agent.trim().is_empty()
        && base.is_some()
        && hole.probe().supports_resolve()
        && hole
            .resolve_settings(&config.agent_spec(), base.as_deref().unwrap_or_default())
            .is_ok_and(|settings| settings.docker_by_default());
    FormChecks {
        project_path: config.project_path.clone(),
        project_directory,
        project_directory_exists: exists,
        global_settings: global,
        project_settings: if exists == Some(false) { None } else { project },
        missing_libraries,
        agents: BUILTIN_AGENTS.iter().map(|a| (*a).to_owned()).collect(),
        profiles: profile_names(documents.iter().map(String::as_str)),
        docker_by_settings,
    }
}

/// The reply to `preview`: both commands as a shell would need them typed, or `—` when the form cannot
/// build one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Preview {
    pub start: String,
    pub debug: String,
}

/// The instance ID the preview shows: the real one is chosen at start.
const PREVIEW_ID: &str = "xxxxxx";

/// `paste_root` is the plugin's directory, for the paste folder the start mounts with image paste on.
pub fn preview(config: &SandboxConfig, paste_root: Option<&str>) -> Preview {
    let paste = paste_root
        .filter(|_| config.image_paste)
        .map(|root| format!("{}/paste/{PREVIEW_ID}", root.trim_end_matches('/')))
        .filter(|folder| crate::folders::unmountable(folder).is_none());
    let show = |mode| {
        command::start(config, PREVIEW_ID, mode, paste.as_deref(), None)
            .map(|args| command::display(HOLE_PROGRAM, &args))
            .unwrap_or_else(|_| "—".to_owned())
    };
    Preview {
        start: show(StartMode::Agent),
        debug: show(StartMode::Debug),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hole_core::model::Library;
    use hole_core::testing::FakeHole;
    use openidea_plugin::mock::MockHost;

    #[test]
    fn checks_the_settings_profiles_paths_and_libraries() {
        let hole = FakeHole::install();
        let project = hole.root().dir("project").display().to_string();
        hole.root().dir("project/sub");
        hole.root().file(
            "project/.hole/settings.json",
            r#"{"profiles": {"review": {}}, "container": {"docker": true}}"#,
        );
        hole.set_env("FAKE_HOLE_VERSION", "hole 2.8.0");
        hole.set_env(
            "FAKE_HOLE_RESOLVE_JSON",
            &hole
                .root()
                .file("resolved.json", r#"{"container": {"docker": true}}"#)
                .display()
                .to_string(),
        );
        let host = MockHost::install().with_capabilities(&["project.read"]);
        host.set_project_root(Some(&project));
        host.add_file(
            &format!("{project}/.hole/settings.json"),
            r#"{"profiles": {"review": {}}}"#,
        );
        host.add_dir(&format!("{project}/sub"));
        let config = SandboxConfig {
            project_path: "sub".into(),
            libraries: vec![
                Library::new("gone", false),
                Library::new("/elsewhere", true),
            ],
            ..SandboxConfig::default()
        };
        let checks = checks(&hole.runner(), &config, Some(&project));
        assert_eq!(checks.project_directory, Some(format!("{project}/sub")));
        assert_eq!(checks.project_directory_exists, Some(true));
        assert!(!checks.global_settings.unwrap().exists);
        assert_eq!(
            checks.missing_libraries,
            vec!["gone"],
            "/elsewhere is unknown, not missing"
        );
        assert_eq!(checks.agents, vec!["claude", "gemini", "codex"]);
        assert!(checks.docker_by_settings);

        let root = SandboxConfig::default();
        let checks = checks_of(&hole, &root, &project);
        assert_eq!(
            checks.project_settings.unwrap().path,
            format!("{project}/.hole/settings.json")
        );
        assert_eq!(checks.profiles, vec!["review"]);

        let missing = SandboxConfig {
            project_path: "nope".into(),
            ..SandboxConfig::default()
        };
        let checks = checks_of(&hole, &missing, &project);
        assert_eq!(checks.project_directory_exists, Some(false));
        assert_eq!(checks.project_settings, None);
    }

    fn checks_of(hole: &FakeHole, config: &SandboxConfig, project: &str) -> FormChecks {
        checks(&hole.runner(), config, Some(project))
    }

    #[test]
    fn previews_both_commands_with_a_placeholder_id() {
        let config = SandboxConfig {
            project_path: "/a b".into(),
            agent_args: "--model opus".into(),
            ..SandboxConfig::default()
        };
        let config = SandboxConfig {
            image_paste: false,
            ..config
        };
        assert_eq!(
            preview(&config, Some("/data")),
            Preview {
                start: "hole start claude '/a b' --instance-id xxxxxx -- --model opus".into(),
                debug: "hole start claude '/a b' -d --instance-id xxxxxx".into(),
            }
        );
        let blank = SandboxConfig {
            agent: " ".into(),
            ..SandboxConfig::default()
        };
        assert_eq!(preview(&blank, None).start, "—");
        let paste = SandboxConfig::default();
        assert_eq!(
            preview(&paste, Some("/plugin data")).start,
            "hole start claude . --library '/plugin data/paste/xxxxxx:/tmp/hole-idea-paste' --instance-id xxxxxx"
        );
    }
}
