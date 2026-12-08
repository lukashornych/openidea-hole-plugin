//! Files through the host: inside the IDE project with `project.read`, elsewhere with the `fs.read:<dir>`
//! grants. Anything the plugin may not read is *unknown*, never an error the user sees.

use hole_core::paths::is_within;
use openidea_plugin::host::{self, fs};
use openidea_plugin::{Error, FileKind};

/// What a path is, as far as the plugin may tell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathState {
    Directory,
    File,
    Missing,
    /// The plugin may not look there.
    Unknown,
}

impl PathState {
    /// `Some(true)` for a directory, `Some(false)` for anything else that is known, `None` when unknown.
    pub fn is_directory(self) -> Option<bool> {
        match self {
            Self::Directory => Some(true),
            Self::File | Self::Missing => Some(false),
            Self::Unknown => None,
        }
    }

    /// `Some(true)` for a directory, `Some(false)` for a file, `None` when missing or unknown.
    pub fn is_directory_known(self) -> Option<bool> {
        match self {
            Self::Directory => Some(true),
            Self::File => Some(false),
            Self::Missing | Self::Unknown => None,
        }
    }
}

fn state_of(result: Result<openidea_plugin::FileStat, Error>) -> PathState {
    match result {
        Ok(stat) if stat.kind == FileKind::Directory => PathState::Directory,
        Ok(_) => PathState::File,
        Err(Error::NotFound(_)) => PathState::Missing,
        Err(_) => PathState::Unknown,
    }
}

/// What `path` (absolute) is: through the project when it lies inside `project_root`, otherwise through the
/// `fs` grants.
pub fn stat(path: &str, project_root: Option<&str>) -> PathState {
    if project_root.is_some_and(|root| is_within(path, root))
        && let Some(project) = host::invoking_project()
    {
        let state = state_of(project.stat(path));
        if state != PathState::Unknown {
            return state;
        }
    }
    state_of(fs::stat(path))
}

/// The text of a file, `None` when it cannot be read (missing, not permitted).
pub fn read_text(path: &str, project_root: Option<&str>) -> Option<String> {
    if project_root.is_some_and(|root| is_within(path, root))
        && let Some(text) = host::invoking_project().and_then(|p| p.read_file(path).ok())
    {
        return Some(text);
    }
    fs::read_file(path).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::mock::MockHost;

    #[test]
    fn project_paths_are_read_through_the_project_and_others_need_a_grant() {
        let host =
            MockHost::install().with_capabilities(&["project.read", "fs.read:/home/user/.hole"]);
        host.set_project_root(Some("/work/demo"));
        host.add_dir("/work/demo/sub");
        host.add_file("/work/demo/.hole/settings.json", "{\"profiles\": {}}");
        host.add_external_file("/home/user/.hole/settings.json", "{}");
        assert_eq!(
            stat("/work/demo/sub", Some("/work/demo")),
            PathState::Directory
        );
        assert_eq!(
            stat("/work/demo/none", Some("/work/demo")),
            PathState::Missing
        );
        assert_eq!(
            read_text("/work/demo/.hole/settings.json", Some("/work/demo")).as_deref(),
            Some("{\"profiles\": {}}")
        );
        assert_eq!(
            read_text("/home/user/.hole/settings.json", Some("/work/demo")).as_deref(),
            Some("{}")
        );
        assert_eq!(stat("/elsewhere/x", Some("/work/demo")), PathState::Unknown);
        assert_eq!(read_text("/elsewhere/x", Some("/work/demo")), None);
        assert_eq!(PathState::Unknown.is_directory(), None);
    }
}
