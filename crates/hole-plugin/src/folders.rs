//! The plugin's own folders of a sandbox under `fs::plugin_dir()`: `paste/<instance ID>` (pasted images,
//! mounted read-only) and `session/<instance ID>` (the agent's session hook). The `fs` API can neither create a
//! directory nor delete anything, so they are made with `mkdir -p` (`process:mkdir`) and removed with `rm -rf`
//! (`process:rm`). Both only ever get a path computed here from the plugin directory, a fixed folder name and a
//! validated instance ID — never a path from a message.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use hole_core::cli::CliRunner;
use hole_core::hole::instance_id;
use openidea_plugin::host::fs;

/// The kinds of folders, by their directory under the plugin directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Paste,
    Session,
}

impl Kind {
    fn directory(self) -> &'static str {
        match self {
            Self::Paste => "paste",
            Self::Session => "session",
        }
    }
}

/// Folders left behind (page reloaded, IDE killed) are removed once they are this old.
pub const ABANDONED_AFTER: Duration = Duration::from_secs(10 * 60);
const TIMEOUT: Duration = Duration::from_secs(3);

/// The folder of an instance, `None` for an invalid instance ID or when the plugin directory is unknown.
pub fn path(kind: Kind, instance: &str) -> Option<String> {
    if !instance_id::is_valid(instance) {
        return None;
    }
    let root = fs::plugin_dir().ok()?;
    Some(format!(
        "{}/{}/{instance}",
        root.trim_end_matches('/'),
        kind.directory()
    ))
}

/// Why a folder cannot be mounted with `--library <folder>:<mount>`: Hole splits the value at `:` and
/// expands `$`.
pub fn unmountable(path: &str) -> Option<&'static str> {
    if path.contains(':') || path.contains('$') {
        Some("the plugin's folder contains ':' or '$', which Hole cannot mount")
    } else {
        None
    }
}

/// Creates the folder of an instance; the reason when it could not.
pub fn create(runner: &impl CliRunner, kind: Kind, instance: &str) -> Result<String, String> {
    let path = path(kind, instance).ok_or("the plugin's folder is unknown")?;
    if let Some(reason) = unmountable(&path) {
        return Err(reason.to_owned());
    }
    let mut args = vec!["-p".to_owned()];
    // a container user with another UID reads the paste folder and appends to the session folder; the plugin
    // directory above them is the owner's only
    let mode = match kind {
        Kind::Paste => "755",
        Kind::Session => "777",
    };
    args.extend(["-m".to_owned(), mode.to_owned()]);
    args.push(path.clone());
    match runner.run("mkdir", &args, TIMEOUT) {
        Ok(result) if result.is_success() => Ok(path),
        Ok(result) => Err(format!("mkdir failed: {}", result.first_stderr_line())),
        // `process:mkdir` refused, or no mkdir to run
        Err(_) => Err("the plugin may not create folders (permission process:mkdir)".to_owned()),
    }
}

/// Removes the folders of an instance (best effort: without `process:rm` they stay).
pub fn remove(runner: &impl CliRunner, instance: &str) {
    for kind in [Kind::Paste, Kind::Session] {
        remove_kind(runner, kind, instance);
    }
}

/// Removes one folder of an instance (best effort).
pub fn remove_kind(runner: &impl CliRunner, kind: Kind, instance: &str) {
    if let Some(path) = path(kind, instance) {
        let _ = runner.run("rm", &["-rf".to_owned(), path], TIMEOUT);
    }
}

/// Removes folders of instances that are not running and older than [`ABANDONED_AFTER`].
pub fn sweep(runner: &impl CliRunner, running: &[String]) {
    let Ok(root) = fs::plugin_dir() else { return };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    for kind in [Kind::Paste, Kind::Session] {
        let directory = format!("{}/{}", root.trim_end_matches('/'), kind.directory());
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries {
            if !instance_id::is_valid(&entry.name) || running.contains(&entry.name) {
                continue;
            }
            let folder = format!("{directory}/{}", entry.name);
            let old = fs::stat(&folder)
                .ok()
                .and_then(|stat| stat.modified)
                .is_some_and(|modified| now.saturating_sub(modified) >= ABANDONED_AFTER.as_secs());
            if old {
                let _ = runner.run("rm", &["-rf".to_owned(), folder], TIMEOUT);
            }
        }
    }
}

/// Writes a pasted image into the paste folder of an instance; its path in the sandbox.
///
/// `name` is chosen by the page (its local time); only `[0-9a-z-]` is accepted. `png` is the image's bytes.
pub fn write_image(instance: &str, name: &str, png: &[u8]) -> Result<String, String> {
    if name.is_empty()
        || name.len() > 64
        || !name
            .bytes()
            .all(|c| c.is_ascii_digit() || c.is_ascii_lowercase() || c == b'-')
    {
        return Err("invalid image name".into());
    }
    if png.len() > MAX_IMAGE {
        return Err("the image is larger than 10 MB".into());
    }
    let folder = path(Kind::Paste, instance).ok_or("invalid instance")?;
    fs::write_bytes(&format!("{folder}/{name}.png"), png).map_err(|e| e.to_string())?;
    Ok(format!(
        "{}/{name}.png",
        hole_core::hole::command::PASTE_MOUNT
    ))
}

/// The largest image a paste takes, as PNG.
pub const MAX_IMAGE: usize = 10 * 1000 * 1000;

/// Decodes standard base64 (with or without padding); `None` when it is not base64.
pub fn decode_base64(text: &str) -> Option<Vec<u8>> {
    fn value(c: u8) -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some(u32::from(c - b'A')),
            b'a'..=b'z' => Some(u32::from(c - b'a') + 26),
            b'0'..=b'9' => Some(u32::from(c - b'0') + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let bytes: Vec<u8> = text.bytes().filter(|c| !c.is_ascii_whitespace()).collect();
    let trimmed = match bytes.iter().rposition(|&c| c != b'=') {
        Some(last) => &bytes[..=last],
        None => &bytes[..0],
    };
    if bytes.len() - trimmed.len() > 2 || trimmed.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(trimmed.len() * 3 / 4);
    for chunk in trimmed.chunks(4) {
        let mut acc = 0u32;
        for (i, &c) in chunk.iter().enumerate() {
            acc |= value(c)? << (18 - 6 * i);
        }
        out.push((acc >> 16) as u8);
        if chunk.len() > 2 {
            out.push((acc >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(acc as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hole_core::testing::StdCliRunner;
    use openidea_plugin::mock::MockHost;

    #[test]
    fn folders_are_only_ever_under_the_plugin_directory_for_a_valid_instance() {
        let _host = MockHost::install();
        let paste = path(Kind::Paste, "k3x9a2").unwrap();
        assert!(paste.ends_with("/paste/k3x9a2"), "{paste}");
        assert_eq!(path(Kind::Session, "../../x"), None);
        assert_eq!(path(Kind::Paste, "/etc"), None);
        assert_eq!(unmountable("/a b/c"), None);
        assert!(unmountable("/a:b").is_some());
        assert!(unmountable("/$HOME").is_some());
    }

    #[test]
    fn creation_needs_mkdir() {
        let _host = MockHost::install();
        let mut runner = StdCliRunner::with_path();
        runner.programs.insert("mkdir".into(), "true".into());
        assert!(
            create(&runner, Kind::Paste, "k3x9a2")
                .unwrap()
                .ends_with("/paste/k3x9a2")
        );
        let mut none = StdCliRunner::default();
        none.programs
            .insert("mkdir".into(), "/nonexistent/mkdir".into());
        assert_eq!(
            create(&none, Kind::Paste, "k3x9a2").unwrap_err(),
            "the plugin may not create folders (permission process:mkdir)"
        );
        assert!(create(&runner, Kind::Paste, "BAD").is_err());
    }

    #[test]
    fn image_names_and_sizes_are_checked_before_writing() {
        let _host = MockHost::install();
        assert_eq!(
            write_image("k3x9a2", "../x", b"png").unwrap_err(),
            "invalid image name"
        );
        assert_eq!(
            write_image("BAD", "a", b"png").unwrap_err(),
            "invalid instance"
        );
        assert_eq!(
            write_image("k3x9a2", "a", &vec![0; MAX_IMAGE + 1]).unwrap_err(),
            "the image is larger than 10 MB"
        );
    }

    /// Records the commands instead of running them.
    #[derive(Default)]
    struct Recorder(std::cell::RefCell<Vec<String>>);

    impl CliRunner for Recorder {
        fn run_with_env(
            &self,
            program: &str,
            args: &[String],
            _env: &[(String, String)],
            _timeout: Duration,
        ) -> Result<hole_core::cli::CliResult, hole_core::cli::CliError> {
            self.0
                .borrow_mut()
                .push(format!("{program} {}", args.join(" ")));
            Ok(hole_core::cli::CliResult {
                command: Vec::new(),
                exit_code: 0,
                stdout: String::new(),
                stderr: String::new(),
            })
        }
    }

    #[test]
    fn folders_are_made_with_their_modes_and_removed_by_computed_paths_only() {
        let _host = MockHost::install();
        let root = fs::plugin_dir().unwrap();
        let runner = Recorder::default();
        create(&runner, Kind::Paste, "k3x9a2").unwrap();
        create(&runner, Kind::Session, "k3x9a2").unwrap();
        remove(&runner, "k3x9a2");
        remove(&runner, "../etc");
        assert_eq!(
            *runner.0.borrow(),
            vec![
                format!("mkdir -p -m 755 {root}/paste/k3x9a2"),
                format!("mkdir -p -m 777 {root}/session/k3x9a2"),
                format!("rm -rf {root}/paste/k3x9a2"),
                format!("rm -rf {root}/session/k3x9a2"),
            ]
        );
    }

    #[test]
    fn an_image_is_written_into_the_paste_folder() {
        let host = MockHost::install();
        let root = fs::plugin_dir().unwrap();
        host.add_external_file(&format!("{root}/paste/k3x9a2/.keep"), "");
        assert_eq!(
            write_image("k3x9a2", "20261208-101503-1", b"\x89PNG").unwrap(),
            "/tmp/hole-idea-paste/20261208-101503-1.png"
        );
    }

    #[test]
    fn decodes_base64() {
        assert_eq!(decode_base64("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(decode_base64("aGVsbG8").unwrap(), b"hello");
        assert_eq!(decode_base64("aGVs\nbG8h").unwrap(), b"hello!");
        assert_eq!(decode_base64("").unwrap(), b"");
        assert_eq!(decode_base64("a"), None);
        assert_eq!(decode_base64("aGVsbG8*"), None);
    }
}
