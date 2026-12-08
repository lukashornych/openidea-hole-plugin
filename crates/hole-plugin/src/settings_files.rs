//! The Network and Libraries dialogs' view of Hole's settings files: which entries and libraries each file
//! holds, and the edits of its top-level `network.*` / `libraries`. Hole names the files (`hole settings
//! get`); the plugin reads and writes them through the host (`project.read` / `project.write` inside the IDE
//! project, `fs.read:~/.hole` / `fs.write:~/.hole` for the global file). Contents are never logged.

use hole_core::cli::CliRunner;
use hole_core::hole::Hole;
use hole_core::hole::entries::{self, SettingsEditError};
use hole_core::hole::libraries::{self, HostResolver, Origin, SettingsLibrary};
use hole_core::hole::settings::{Scope, SettingsFileOutcome};
use hole_core::model::{LibraryEntry, NetworkSetting};
use hole_core::paths::is_within;
use openidea_plugin::host;
use openidea_plugin::host::fs;
use serde::Serialize;

use crate::hostfs;

/// One settings file as the dialogs see it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileState {
    /// Where Hole puts it; `None` when Hole cannot tell.
    pub path: Option<String>,
    pub exists: bool,
    /// Why the file counts as empty (not readable, not valid JSON, …); `None` when it was read.
    pub problem: Option<String>,
    /// Why the plugin may not write it; `None` when it may.
    pub not_writable: Option<String>,
}

/// The entries of the top-level setting of both files, canonical.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkFiles {
    pub global: FileState,
    pub project: FileState,
    pub global_entries: Vec<String>,
    pub project_entries: Vec<String>,
    /// The merged setting of the sandbox's profile (Hole 2.8.0+, started with a profile), canonical.
    pub profile_entries: Vec<String>,
}

/// The libraries of both files and of the profile.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryFiles {
    pub global: FileState,
    pub project: FileState,
    /// What Hole sees after merging the files, with their origin.
    pub merged: Vec<SettingsLibrary>,
    /// The merged `libraries` of the profile (Hole 2.8.0+) whose key is in neither file.
    pub profile: Vec<ProfileLibrary>,
    /// The home directory (Hole tells it), to resolve `~` host paths; `None` when unknown.
    pub home: Option<String>,
}

/// A library of the resolved profile.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileLibrary {
    pub host_path: String,
    pub mount_path: String,
    pub read_write: bool,
}

impl From<LibraryEntry> for ProfileLibrary {
    fn from(entry: LibraryEntry) -> Self {
        Self {
            host_path: entry.host_path,
            mount_path: entry.mount_path,
            read_write: entry.read_write,
        }
    }
}

/// A file's state and text (blank when it counts as empty).
fn read(
    runner: &impl CliRunner,
    scope: Scope,
    project_directory: &str,
    root: Option<&str>,
) -> (FileState, String) {
    let Ok(file) = Hole::new(runner).settings_file(scope, project_directory) else {
        return (
            FileState {
                problem: Some("Hole could not tell where the file is".into()),
                not_writable: Some("Hole could not tell where the file is".into()),
                ..FileState::default()
            },
            String::new(),
        );
    };
    let not_writable = writable_problem(scope, &file.path, root);
    if !file.exists {
        return (
            FileState {
                path: Some(file.path),
                exists: false,
                problem: None,
                not_writable,
            },
            String::new(),
        );
    }
    match hostfs::read_text(&file.path, root) {
        Some(text) => (
            FileState {
                path: Some(file.path),
                exists: true,
                problem: None,
                not_writable,
            },
            text,
        ),
        None => (
            FileState {
                problem: Some(format!("the plugin may not read {}", file.path)),
                path: Some(file.path),
                exists: true,
                not_writable,
            },
            String::new(),
        ),
    }
}

/// Why the plugin may not write a settings file, `None` when it may (as far as it can tell before trying).
fn writable_problem(scope: Scope, path: &str, root: Option<&str>) -> Option<String> {
    let inside = root.is_some_and(|r| is_within(path, r));
    match scope {
        Scope::Project if !inside => {
            Some("the project settings file is outside the IDE project".into())
        }
        _ => None,
    }
}

fn write(path: &str, text: &str, root: Option<&str>) -> Result<(), String> {
    let inside = root.is_some_and(|r| is_within(path, r));
    let written = if inside {
        host::invoking_project()
            .ok_or_else(|| openidea_plugin::Error::NotFound("project".into()))
            .and_then(|p| p.write_file(path, text))
    } else {
        fs::write_file(path, text)
    };
    written.map_err(|e| match e {
        openidea_plugin::Error::Denied(capability) => {
            format!("the plugin may not write {path} ({capability})")
        }
        openidea_plugin::Error::Invalid(reason) => reason,
        other => other.to_string(),
    })
}

/// A file to change: created from Hole's template when missing, then its current text.
fn editable(
    runner: &impl CliRunner,
    scope: Scope,
    project_directory: &str,
    root: Option<&str>,
) -> Result<(String, String), String> {
    let hole = Hole::new(runner);
    let path = match hole.settings_file(scope, project_directory) {
        Ok(file) if file.exists => file.path,
        Ok(file) => {
            if let Some(problem) = writable_problem(scope, &file.path, root) {
                return Err(problem);
            }
            match hole.create_settings_file(scope, project_directory) {
                SettingsFileOutcome::Created { path } | SettingsFileOutcome::Exists { path } => {
                    path
                }
                SettingsFileOutcome::Failed { message, .. } => return Err(message),
                SettingsFileOutcome::Cancelled { .. } => return Err("cancelled".into()),
            }
        }
        Err(message) => return Err(message),
    };
    if let Some(problem) = writable_problem(scope, &path, root) {
        return Err(problem);
    }
    let text =
        hostfs::read_text(&path, root).ok_or_else(|| format!("the plugin may not read {path}"))?;
    Ok((path, text))
}

fn edit_error(e: SettingsEditError) -> String {
    e.0
}

/// The canonical entries of `setting` in both files, and of the profile the sandbox started with.
pub fn network_files(
    runner: &impl CliRunner,
    project_directory: &str,
    setting: NetworkSetting,
    agent_spec: Option<&str>,
    root: Option<&str>,
) -> NetworkFiles {
    let (mut global, global_text) = read(runner, Scope::Global, project_directory, root);
    let (mut project, project_text) = read(runner, Scope::Project, project_directory, root);
    let of = |state: &mut FileState, text: &str| match entries::entries(text, setting) {
        Ok(found) => found,
        Err(e) => {
            state.problem = Some(e.0);
            Vec::new()
        }
    };
    let global_entries = of(&mut global, &global_text);
    let project_entries = of(&mut project, &project_text);
    // `resolve` reads a file the plugin may not: its entries would pass for the profile's
    let readable = global.problem.is_none() && project.problem.is_none();
    let profile_entries = agent_spec
        .filter(|spec| readable && spec.contains(':'))
        .filter(|_| Hole::new(runner).probe().supports_resolve())
        .and_then(|spec| {
            Hole::new(runner)
                .resolve_settings(spec, project_directory)
                .ok()
        })
        .map(|settings| {
            let values = match setting {
                NetworkSetting::Allow => settings.network_allow(),
                NetworkSetting::HostGatewayDomains => settings.network_host_gateway_domains(),
            };
            values
                .iter()
                .map(|v| entries::canonical(setting, v))
                .collect()
        })
        .unwrap_or_default();
    NetworkFiles {
        global,
        project,
        global_entries,
        project_entries,
        profile_entries,
    }
}

/// Appends entries to the top-level setting of a file (created from Hole's template when missing).
pub fn save_entries(
    runner: &impl CliRunner,
    scope: Scope,
    project_directory: &str,
    setting: NetworkSetting,
    values: &[String],
    root: Option<&str>,
) -> Result<(), String> {
    let (path, text) = editable(runner, scope, project_directory, root)?;
    match entries::with_entries(&text, setting, values).map_err(edit_error)? {
        Some(changed) => write(&path, &changed, root),
        None => Ok(()),
    }
}

/// Removes every value matching each entry from the top-level setting of a file.
pub fn remove_entries(
    runner: &impl CliRunner,
    scope: Scope,
    project_directory: &str,
    setting: NetworkSetting,
    values: &[String],
    root: Option<&str>,
) -> Result<(), String> {
    let hole = Hole::new(runner);
    let file = hole.settings_file(scope, project_directory)?;
    if !file.exists {
        return Ok(());
    }
    let mut text = hostfs::read_text(&file.path, root)
        .ok_or_else(|| format!("the plugin may not read {}", file.path))?;
    let mut changed = false;
    for value in values {
        if let Some(next) = entries::without_entry(&text, setting, value).map_err(edit_error)? {
            text = next;
            changed = true;
        }
    }
    if changed {
        write(&file.path, &text, root)
    } else {
        Ok(())
    }
}

/// The libraries of both files, merged as Hole merges them, and those of the profile.
pub fn library_files(
    runner: &impl CliRunner,
    project_directory: &str,
    agent_spec: Option<&str>,
    root: Option<&str>,
) -> LibraryFiles {
    let (mut global, global_text) = read(runner, Scope::Global, project_directory, root);
    let (mut project, project_text) = read(runner, Scope::Project, project_directory, root);
    let checked =
        |state: &mut FileState, text: String| match libraries::libraries(&text, Origin::Global) {
            Ok(_) => text,
            Err(e) => {
                state.problem = Some(e.0);
                String::new()
            }
        };
    let global_text = checked(&mut global, global_text);
    let project_text = checked(&mut project, project_text);
    let merged = libraries::merged(&global_text, &project_text).unwrap_or_default();
    // `resolve` reads a file the plugin may not: its libraries would pass for the profile's
    let readable = global.problem.is_none() && project.problem.is_none();
    let profile = agent_spec
        .filter(|spec| readable && spec.contains(':'))
        .filter(|_| Hole::new(runner).probe().supports_resolve())
        .and_then(|spec| {
            Hole::new(runner)
                .resolve_settings(spec, project_directory)
                .ok()
        })
        .map(|settings| {
            settings
                .library_entries()
                .into_iter()
                .filter(|entry| !merged.iter().any(|l| l.host_path == entry.host_path))
                .map(ProfileLibrary::from)
                .collect()
        })
        .unwrap_or_default();
    LibraryFiles {
        global,
        project,
        merged,
        profile,
        home: Hole::new(runner).home(),
    }
}

/// How a library change edits a file.
pub enum LibraryEdit<'a> {
    Add {
        host_path: &'a str,
        mount_path: &'a str,
        read_write: bool,
    },
    Change {
        host_path: &'a str,
        mount_path: &'a str,
        read_write: bool,
    },
    Remove {
        host_path: &'a str,
    },
}

/// Changes the top-level `libraries` of a file (created from Hole's template for an add).
pub fn edit_library(
    runner: &impl CliRunner,
    scope: Scope,
    project_directory: &str,
    edit: LibraryEdit<'_>,
    root: Option<&str>,
) -> Result<(), String> {
    // before a missing file is created for an add
    if let LibraryEdit::Add { mount_path, .. } | LibraryEdit::Change { mount_path, .. } = edit
        && let Some(problem) = libraries::mount_path_problem(mount_path)
    {
        return Err(problem.to_owned());
    }
    let (path, text) = match edit {
        LibraryEdit::Add { .. } => editable(runner, scope, project_directory, root)?,
        _ => {
            let file = Hole::new(runner).settings_file(scope, project_directory)?;
            if let Some(problem) = writable_problem(scope, &file.path, root) {
                return Err(problem);
            }
            let text = hostfs::read_text(&file.path, root)
                .ok_or_else(|| format!("the plugin may not read {}", file.path))?;
            (file.path, text)
        }
    };
    let changed = match edit {
        LibraryEdit::Add {
            host_path,
            mount_path,
            read_write,
        } => {
            let home = Hole::new(runner).home().unwrap_or_default();
            let resolver = HostResolver {
                home,
                project_directory: project_directory.to_owned(),
            };
            Some(
                libraries::with_library(&text, host_path, mount_path, read_write, &resolver)
                    .map_err(edit_error)?,
            )
        }
        LibraryEdit::Change {
            host_path,
            mount_path,
            read_write,
        } => libraries::with_changed_library(&text, host_path, mount_path, read_write)
            .map_err(edit_error)?,
        LibraryEdit::Remove { host_path } => {
            libraries::without_library(&text, host_path).map_err(edit_error)?
        }
    };
    match changed {
        Some(changed) => write(&path, &changed, root),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hole_core::testing::FakeHole;
    use openidea_plugin::mock::MockHost;

    struct Fixture {
        hole: FakeHole,
        project: String,
        host: MockHost,
    }

    impl Fixture {
        fn new() -> Self {
            let hole = FakeHole::install();
            let project = hole.root().dir("project").display().to_string();
            let host = MockHost::install().with_capabilities(&["project.read", "project.write"]);
            host.set_project_root(Some(&project));
            host.add_dir(&project);
            Self {
                hole,
                project,
                host,
            }
        }
    }

    #[test]
    fn entries_of_both_files_are_read_canonically_and_a_missing_file_is_empty() {
        let f = Fixture::new();
        let settings = format!("{}/.hole/settings.json", f.project);
        f.host
            .add_file(&settings, r#"{"network": {"allow": ["Example.com"]}}"#);
        f.hole.root().file("project/.hole/settings.json", "{}");
        let files = network_files(
            &f.hole.runner(),
            &f.project,
            NetworkSetting::Allow,
            None,
            Some(&f.project),
        );
        assert_eq!(files.project_entries, vec!["example.com:80,443"]);
        assert!(files.global_entries.is_empty());
        assert!(!files.global.exists);
        assert_eq!(files.global.not_writable, None);
        assert_eq!(files.project.problem, None);
    }

    #[test]
    fn entries_are_saved_to_a_created_project_file_and_removed_again() {
        let f = Fixture::new();
        let values = vec!["api.example.com:443".to_owned()];
        // the fake writes Hole's template on disk; the mock host reads what it was given
        let settings = format!("{}/.hole/settings.json", f.project);
        f.host.add_file(&settings, "{\n  \"$schema\": \"x\"\n}\n");
        save_entries(
            &f.hole.runner(),
            Scope::Project,
            &f.project,
            NetworkSetting::Allow,
            &values,
            Some(&f.project),
        )
        .unwrap();
        assert!(
            f.hole
                .calls()
                .iter()
                .any(|c| c.starts_with("settings create project"))
        );
        let files = network_files(
            &f.hole.runner(),
            &f.project,
            NetworkSetting::Allow,
            None,
            Some(&f.project),
        );
        assert_eq!(files.project_entries, vec!["api.example.com:443"]);
        remove_entries(
            &f.hole.runner(),
            Scope::Project,
            &f.project,
            NetworkSetting::Allow,
            &values,
            Some(&f.project),
        )
        .unwrap();
        let files = network_files(
            &f.hole.runner(),
            &f.project,
            NetworkSetting::Allow,
            None,
            Some(&f.project),
        );
        assert!(files.project_entries.is_empty());
    }

    #[test]
    fn a_project_file_outside_the_ide_project_is_not_written() {
        let f = Fixture::new();
        let elsewhere = f.hole.root().dir("elsewhere").display().to_string();
        let error = save_entries(
            &f.hole.runner(),
            Scope::Project,
            &elsewhere,
            NetworkSetting::Allow,
            &["a.example.com".to_owned()],
            Some(&f.project),
        )
        .unwrap_err();
        assert_eq!(
            error,
            "the project settings file is outside the IDE project"
        );
    }

    #[test]
    fn an_invalid_mount_path_creates_no_missing_file() {
        let f = Fixture::new();
        let error = edit_library(
            &f.hole.runner(),
            Scope::Project,
            &f.project,
            LibraryEdit::Add {
                host_path: "~/c",
                mount_path: "relative",
                read_write: false,
            },
            Some(&f.project),
        )
        .unwrap_err();
        assert!(
            error.starts_with("The mount path must be absolute"),
            "{error}"
        );
        assert!(
            !f.hole
                .calls()
                .iter()
                .any(|c| c.starts_with("settings create")),
            "{:?}",
            f.hole.calls()
        );
    }

    #[test]
    fn an_unreadable_file_gives_no_profile_entries() {
        let f = Fixture::new();
        f.hole.set_env("FAKE_HOLE_VERSION", "hole 2.8.0");
        // the global file exists, but the plugin has no fs.read:~/.hole; resolve still merges it from disk
        f.hole.root().file(
            ".hole/settings.json",
            r#"{"network": {"allow": ["global.example.com"]}}"#,
        );
        let resolved = f.hole.root().file(
            "resolved.json",
            r#"{"network": {"allow": ["global.example.com"]}}"#,
        );
        f.hole
            .set_env("FAKE_HOLE_RESOLVE_JSON", &resolved.display().to_string());
        let files = network_files(
            &f.hole.runner(),
            &f.project,
            NetworkSetting::Allow,
            Some("claude:work"),
            Some(&f.project),
        );
        assert!(files.global.problem.is_some(), "{files:?}");
        assert!(files.profile_entries.is_empty(), "{files:?}");
    }

    #[test]
    fn libraries_are_added_changed_and_removed() {
        let f = Fixture::new();
        let settings = format!("{}/.hole/settings.json", f.project);
        f.hole.root().file("project/.hole/settings.json", "{}");
        f.host.add_file(&settings, "{}");
        let runner = f.hole.runner();
        let root = Some(f.project.as_str());
        let add = |host: &str| {
            edit_library(
                &runner,
                Scope::Project,
                &f.project,
                LibraryEdit::Add {
                    host_path: host,
                    mount_path: "/libs/a",
                    read_write: false,
                },
                root,
            )
        };
        add("~/a").unwrap();
        assert_eq!(add("~/a").unwrap_err(), "~/a is already in this file");
        edit_library(
            &runner,
            Scope::Project,
            &f.project,
            LibraryEdit::Change {
                host_path: "~/a",
                mount_path: "/libs/b",
                read_write: true,
            },
            root,
        )
        .unwrap();
        let files = library_files(&runner, &f.project, None, root);
        assert_eq!(files.merged.len(), 1);
        assert_eq!(files.merged[0].mount_path, "/libs/b");
        assert!(files.merged[0].read_write);
        edit_library(
            &runner,
            Scope::Project,
            &f.project,
            LibraryEdit::Remove { host_path: "~/a" },
            root,
        )
        .unwrap();
        assert!(
            library_files(&runner, &f.project, None, root)
                .merged
                .is_empty()
        );
        let error = edit_library(
            &runner,
            Scope::Project,
            &f.project,
            LibraryEdit::Add {
                host_path: "~/c",
                mount_path: "relative",
                read_write: false,
            },
            root,
        )
        .unwrap_err();
        assert!(
            error.starts_with("The mount path must be absolute"),
            "{error}"
        );
    }
}
