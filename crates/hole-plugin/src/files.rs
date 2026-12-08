//! Opening a file the user asked for (a Hole settings file, a path in the terminal's output). The IDE opens
//! only files inside the project in its editors; anything else goes to the system's opener under the
//! optional `process:xdg-open` (Linux) or `process:open` (macOS) grant, and without those its path goes to
//! the clipboard.

use std::time::Duration;

use hole_core::cli::CliRunner;
use hole_core::paths::is_within;
use openidea_plugin::NotificationLevel;
use openidea_plugin::host;

use crate::protocol::Opened;

/// The opener only hands the file to the desktop and returns.
const OPENER_TIMEOUT: Duration = Duration::from_secs(3);

/// Opens `path` (absolute). `xdg-open` is tried before `open`, because on Linux `open` may name another
/// program (`openvt`); on macOS `xdg-open` has no file to run and fails at once.
pub fn open(runner: &impl CliRunner, path: &str, project_root: Option<&str>) -> Opened {
    open_at(runner, path, project_root, 1, 1)
}

/// [`open`] at a 1-based line and column; a file outside the project opens without them.
pub fn open_at(
    runner: &impl CliRunner,
    path: &str,
    project_root: Option<&str>,
    line: u32,
    column: u32,
) -> Opened {
    // never an option, a URL or a scheme for the opener: only absolute paths
    if !path.starts_with('/') {
        return Opened::No;
    }
    if project_root.is_some_and(|root| is_within(path, root)) {
        // a project file never goes to the system opener (which would run it by its type)
        if host::open_location(path, line.saturating_sub(1), column.saturating_sub(1)).is_ok() {
            return Opened::Editor;
        }
        host::notify(
            NotificationLevel::Warning,
            "File not opened",
            &format!("{path} could not be opened in an editor."),
        );
        return Opened::No;
    }
    // `open -t`: the default text editor, not the app the file type belongs to
    let openers: [(&str, Vec<String>); 2] = [
        ("xdg-open", vec![path.to_owned()]),
        ("open", vec!["-t".to_owned(), path.to_owned()]),
    ];
    for (opener, args) in openers {
        if runner
            .run(opener, &args, OPENER_TIMEOUT)
            .is_ok_and(|result| result.is_success())
        {
            return Opened::External;
        }
    }
    if host::copy_to_clipboard(path).is_ok() {
        host::notify(
            NotificationLevel::Info,
            "File not opened",
            &format!("Copied the path of {path}; open it in your editor."),
        );
        return Opened::Copied;
    }
    host::notify(
        NotificationLevel::Warning,
        "File not opened",
        &format!(
            "{path} is outside the project; the plugin may neither open it in the system editor nor copy its path."
        ),
    );
    Opened::No
}

#[cfg(test)]
mod tests {
    use super::*;
    use hole_core::testing::StdCliRunner;
    use openidea_plugin::mock::MockHost;

    #[test]
    fn a_project_file_opens_in_the_editor() {
        let host = MockHost::install();
        host.set_project_root(Some("/work/demo"));
        host.add_file("/work/demo/.hole/settings.json", "{}");
        assert_eq!(
            open(
                &StdCliRunner::default(),
                "/work/demo/.hole/settings.json",
                Some("/work/demo")
            ),
            Opened::Editor
        );
    }

    #[test]
    fn an_outside_file_goes_to_the_system_opener_or_the_clipboard() {
        let host = MockHost::install().with_capabilities(&["clipboard"]);
        // no opener can run here: the path goes to the clipboard
        let runner = StdCliRunner::default();
        assert_eq!(
            open(
                &runner,
                "/home/user/.hole/settings.json",
                Some("/work/demo")
            ),
            Opened::Copied
        );
        assert_eq!(
            host.clipboard().as_deref(),
            Some("/home/user/.hole/settings.json")
        );
        assert_eq!(host.notifications()[0].title, "File not opened");

        let _host = MockHost::install().with_capabilities(&[]);
        assert_eq!(open(&runner, "/x", None), Opened::No);
    }

    #[test]
    fn only_absolute_paths_are_opened() {
        let _host = MockHost::install();
        let mut runner = StdCliRunner::with_path();
        runner.programs.insert("xdg-open".into(), "true".into());
        assert_eq!(open(&runner, "-bcom.example.App", None), Opened::No);
        assert_eq!(open(&runner, "https://example.com", None), Opened::No);
    }

    #[test]
    fn an_opener_that_runs_opens_the_file() {
        let _host = MockHost::install();
        let mut runner = StdCliRunner::with_path();
        runner.programs.insert("xdg-open".into(), "true".into());
        assert_eq!(open(&runner, "/home/user/x", None), Opened::External);
    }
}
