//! Test support, native only: a [`CliRunner`] on `std::process::Command`, the fake `hole` script
//! installed into a temporary directory, temporary directories and the shared samples.
//!
//! Enabled for this crate's tests and, through the `testing` feature, for `hole-plugin`'s tests.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::cli::{CliError, CliErrorKind, CliResult, CliRunner, command_of};

/// The repository root (two levels above this crate).
pub fn repository_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The content of a file under `tests/samples/`.
pub fn sample(name: &str) -> String {
    let path = repository_root().join("tests/samples").join(name);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("sample {}: {e}", path.display()))
}

/// A temporary directory, removed when dropped. Its path is canonical (no symlinks such as macOS'
/// `/var` → `/private/var`), so it compares equal to what programs print.
pub struct TempDir {
    path: PathBuf,
}

impl TempDir {
    pub fn new() -> Self {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or_default();
        let path = std::env::temp_dir().join(format!(
            "hole-plugin-test-{}-{}-{nanos}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).expect("create a temporary directory");
        Self {
            path: path.canonicalize().expect("canonical temporary directory"),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Creates a directory (and its parents) under this one and returns its path.
    pub fn dir(&self, relative: &str) -> PathBuf {
        let path = self.path.join(relative);
        fs::create_dir_all(&path).expect("create a directory");
        path
    }

    /// Writes a file (creating its parents) under this one and returns its path.
    pub fn file(&self, relative: &str, content: &str) -> PathBuf {
        let path = self.path.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create a directory");
        }
        fs::write(&path, content).expect("write a file");
        path
    }
}

impl Default for TempDir {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// Runs programs with `std::process::Command`, with exactly the given environment (nothing of the test
/// process leaks in) and programs mapped to paths (`hole` → the fake script).
#[derive(Clone, Debug, Default)]
pub struct StdCliRunner {
    pub environment: HashMap<String, String>,
    pub programs: HashMap<String, PathBuf>,
}

impl StdCliRunner {
    /// A runner with the test process' `PATH` and `HOME` only; for tools such as `git`.
    pub fn with_path() -> Self {
        let mut environment = HashMap::new();
        environment.insert(
            "PATH".to_owned(),
            std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".to_owned()),
        );
        Self {
            environment,
            programs: HashMap::new(),
        }
    }
}

impl CliRunner for StdCliRunner {
    fn run_with_env(
        &self,
        program: &str,
        args: &[String],
        env: &[(String, String)],
        timeout: Duration,
    ) -> Result<CliResult, CliError> {
        let command = command_of(program, args);
        // like the host: variables are only added, never replaced
        if let Some((name, _)) = env
            .iter()
            .find(|(name, _)| self.environment.contains_key(name))
        {
            return Err(CliError::new(
                CliErrorKind::NotRunnable,
                format!("environment variable {name:?} already exists"),
                command,
            ));
        }
        let executable = self
            .programs
            .get(program)
            .map_or_else(|| PathBuf::from(program), Clone::clone);
        let spawn = || {
            Command::new(&executable)
                .args(args)
                .env_clear()
                .envs(&self.environment)
                .envs(env.iter().map(|(k, v)| (k, v)))
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
        };
        let mut attempt = 0;
        let mut child = loop {
            match spawn() {
                // Linux: a test that copies its fake `hole` while another thread forks leaves the new file
                // open for writing in that fork until its exec, and running the file meanwhile fails
                Err(e) if e.raw_os_error() == Some(26) && attempt < 100 => {
                    attempt += 1;
                    thread::sleep(Duration::from_millis(10));
                }
                other => break other,
            }
        }
        .map_err(|e| {
            CliError::new(
                CliErrorKind::NotRunnable,
                format!("Process could not be started: {e}"),
                command.clone(),
            )
        })?;
        let stdout = read_async(child.stdout.take());
        let stderr = read_async(child.stderr.take());
        let deadline = Instant::now() + timeout;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if Instant::now() >= deadline => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(CliError::new(
                        CliErrorKind::TimedOut,
                        format!("Process did not finish within {} ms", timeout.as_millis()),
                        command,
                    ));
                }
                Ok(None) => thread::sleep(Duration::from_millis(5)),
                Err(e) => {
                    return Err(CliError::new(
                        CliErrorKind::Io,
                        format!("Process could not be awaited: {e}"),
                        command,
                    ));
                }
            }
        };
        // a background child that inherited the pipes could keep them open after the process exited
        let remaining = |deadline: Instant| deadline.saturating_duration_since(Instant::now());
        let (Ok(stdout), Ok(stderr)) = (
            stdout.recv_timeout(remaining(deadline)),
            stderr.recv_timeout(remaining(deadline)),
        ) else {
            return Err(CliError::new(
                CliErrorKind::Io,
                "Process output was not closed in time",
                command,
            ));
        };
        Ok(CliResult {
            command,
            // a signal ends the process without a code; report it like the host does
            exit_code: status.code().unwrap_or(-1),
            stdout,
            stderr,
        })
    }
}

fn read_async(stream: Option<impl Read + Send + 'static>) -> mpsc::Receiver<String> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut stream) = stream {
            let _ = stream.read_to_end(&mut bytes);
        }
        let _ = sender.send(String::from_utf8_lossy(&bytes).into_owned());
    });
    receiver
}

/// The fake `hole` script (`tests/fake-hole/hole`) installed into a temporary directory together with its
/// state directory. Tests run it through [`runner`](Self::runner), which passes the fake's environment
/// (`PATH`, `HOME`, `FAKE_HOLE_STATE_DIR` and the switches set with [`set_env`](Self::set_env)).
pub struct FakeHole {
    root: TempDir,
    executable: PathBuf,
    state: PathBuf,
    environment: RefCell<HashMap<String, String>>,
}

impl FakeHole {
    pub fn install() -> Self {
        let root = TempDir::new();
        let bin = root.dir("bin");
        let state = root.dir("state");
        let executable = bin.join("hole");
        fs::copy(repository_root().join("tests/fake-hole/hole"), &executable)
            .expect("copy the fake hole");
        // the script is not executable in git
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o755))
            .expect("make the fake hole executable");
        let mut environment = StdCliRunner::with_path().environment;
        environment.insert("HOME".to_owned(), root.path().display().to_string());
        environment.insert(
            "FAKE_HOLE_STATE_DIR".to_owned(),
            state.display().to_string(),
        );
        Self {
            root,
            executable,
            state,
            environment: RefCell::new(environment),
        }
    }

    /// The temporary directory the fake lives in (also its `HOME`).
    pub fn root(&self) -> &TempDir {
        &self.root
    }

    pub fn executable(&self) -> &Path {
        &self.executable
    }

    pub fn set_env(&self, name: &str, value: &str) {
        self.environment
            .borrow_mut()
            .insert(name.to_owned(), value.to_owned());
    }

    pub fn remove_env(&self, name: &str) {
        self.environment.borrow_mut().remove(name);
    }

    /// A runner of the current environment, `hole` mapped to the fake.
    pub fn runner(&self) -> StdCliRunner {
        self.runner_for(&self.executable.display().to_string())
    }

    /// A runner of the current environment, `hole` mapped to `executable`.
    pub fn runner_for(&self, executable: &str) -> StdCliRunner {
        StdCliRunner {
            environment: self.environment.borrow().clone(),
            programs: HashMap::from([(crate::HOLE_PROGRAM.to_owned(), PathBuf::from(executable))]),
        }
    }

    /// Registers an instance as if a sandbox were running.
    pub fn put_instance(&self, id: &str, status: &str) {
        let json = format!(
            r#"{{"instanceId": "{id}", "instanceName": "demo-{id}", "status": "{status}", "agent": "claude",
 "profile": "", "projectPath": "/work/demo", "projectName": "demo", "startedAt": "2026-10-21T10:14:03+02:00",
 "uptimeSeconds": 5, "docker": false, "networks": [], "settings": ["global(~/.hole/settings.json)"],
 "settingsFiles": [], "runtimeEntryCount": 0, "flags": {{"debug": false, "rebuild": false, "unrestricted": false,
 "dumpNetworkAccess": false, "withDocker": false}}, "pid": 4242, "version": "2.6.0"}}"#
        );
        let instances = self.state.join("instances");
        fs::create_dir_all(&instances).expect("create the instances directory");
        let tmp = instances.join(format!("{id}.json.tmp"));
        fs::write(&tmp, json).expect("write an instance");
        fs::rename(&tmp, instances.join(format!("{id}.json"))).expect("register an instance");
    }

    /// Unregisters an instance.
    pub fn remove_instance(&self, id: &str) {
        let _ = fs::remove_file(self.state.join("instances").join(format!("{id}.json")));
    }

    /// The argument lines of all invocations so far.
    pub fn calls(&self) -> Vec<String> {
        fs::read_to_string(self.state.join("calls.log"))
            .map(|log| log.lines().map(str::to_owned).collect())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(
        runner: &StdCliRunner,
        program: &str,
        args: &[&str],
        timeout: Duration,
    ) -> Result<CliResult, CliError> {
        let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
        runner.run(program, &args, timeout)
    }

    #[test]
    fn the_process_gets_exactly_the_given_environment() {
        let mut runner = StdCliRunner::with_path();
        runner
            .environment
            .insert("HOLE_TEST_VALUE".into(), "from the runner".into());
        let result = run(
            &runner,
            "sh",
            &[
                "-c",
                "printf '%s|%s' \"$HOLE_TEST_VALUE\" \"${CARGO_MANIFEST_DIR:-none}\"",
            ],
            Duration::from_secs(10),
        )
        .unwrap();
        assert_eq!(
            result.stdout, "from the runner|none",
            "the test process' environment does not leak in"
        );
    }

    #[test]
    fn arguments_are_not_interpreted_by_a_shell() {
        let result = run(
            &StdCliRunner::with_path(),
            "printf",
            &["%s\\n", "$HOME", "a;b", "`id`"],
            Duration::from_secs(10),
        )
        .unwrap();
        assert_eq!(result.stdout, "$HOME\na;b\n`id`\n");
    }

    #[test]
    fn missing_program_timeout_and_exit_code() {
        let runner = StdCliRunner::with_path();
        let missing = run(&runner, "no-such-tool-xyz", &[], Duration::from_secs(10)).unwrap_err();
        assert_eq!(missing.kind, CliErrorKind::NotRunnable);
        assert_eq!(missing.exit_code, None);
        assert!(
            missing.to_string().contains("no-such-tool-xyz"),
            "{missing}"
        );

        let started = Instant::now();
        let slow = run(&runner, "sleep", &["30"], Duration::from_millis(300)).unwrap_err();
        assert_eq!(slow.kind, CliErrorKind::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(10));

        let failed = run(
            &runner,
            "sh",
            &["-c", "echo '  ' >&2; echo oops >&2; exit 3"],
            Duration::from_secs(10),
        )
        .unwrap();
        assert_eq!(failed.exit_code, 3);
        assert_eq!(failed.first_stderr_line(), "oops");
    }

    #[test]
    fn a_background_child_holding_the_output_open_does_not_block_forever() {
        let started = Instant::now();
        match run(
            &StdCliRunner::with_path(),
            "sh",
            &["-c", "sleep 3 & echo started"],
            Duration::from_millis(700),
        ) {
            Ok(result) => assert!(result.stdout.contains("started")),
            Err(e) => assert_eq!(e.kind, CliErrorKind::Io),
        }
        assert!(started.elapsed() < Duration::from_millis(2_500));
    }

    #[test]
    fn fake_hole_version_is_configurable() {
        let hole = FakeHole::install();
        let version = |hole: &FakeHole| {
            run(
                &hole.runner(),
                "hole",
                &["version"],
                Duration::from_secs(10),
            )
            .unwrap()
            .stdout
        };
        assert_eq!(version(&hole), "hole 2.6.0\n");
        hole.set_env("FAKE_HOLE_MODE", "old");
        assert_eq!(version(&hole), "hole 2.5.0\n");
        hole.set_env("FAKE_HOLE_VERSION", "hole development (abc1234)");
        assert_eq!(version(&hole), "hole development (abc1234)\n");
    }

    #[test]
    fn an_older_fake_hole_rejects_the_new_options() {
        let hole = FakeHole::install();
        hole.set_env("FAKE_HOLE_MODE", "old");
        let list = run(
            &hole.runner(),
            "hole",
            &["list", "--json", "--no-gc"],
            Duration::from_secs(10),
        )
        .unwrap();
        assert_eq!(list.exit_code, 1);
        assert_eq!(
            list.first_stderr_line(),
            "[ERROR] unknown option '--json'; run 'hole help' for usage"
        );
    }

    #[test]
    fn fake_settings_resolve_answers_from_two_eight_and_logs_on_stderr() {
        let hole = FakeHole::install();
        let project = hole.root().dir("project").display().to_string();
        let resolve = |hole: &FakeHole, extra: &[&str]| {
            let mut args = vec!["settings", "resolve", "claude", &project];
            args.extend(extra);
            run(&hole.runner(), "hole", &args, Duration::from_secs(10)).unwrap()
        };
        let old = resolve(&hole, &[]);
        assert_eq!(old.exit_code, 1);
        assert_eq!(
            old.error_message(),
            "invalid settings subcommand 'resolve'; expected create, open or get"
        );

        hole.set_env("FAKE_HOLE_VERSION", "hole 2.8.0");
        let empty = resolve(&hole, &[]);
        assert_eq!((empty.exit_code, empty.stdout.as_str()), (0, "{}\n"));
        assert!(empty.stderr.starts_with("[INFO] "), "{}", empty.stderr);

        let json = hole
            .root()
            .file("resolved.json", "{\"container\": {\"docker\": true}}\n");
        hole.set_env("FAKE_HOLE_RESOLVE_JSON", &json.display().to_string());
        assert_eq!(
            resolve(&hole, &[]).stdout,
            "{\"container\": {\"docker\": true}}\n"
        );

        hole.set_env("FAKE_HOLE_RESOLVE_EXIT", "1");
        let failed = resolve(&hole, &[]);
        assert_eq!((failed.exit_code, failed.stdout.as_str()), (1, ""));
        assert_eq!(failed.error_message(), "fake resolve failure");

        hole.remove_env("FAKE_HOLE_RESOLVE_EXIT");
        assert_eq!(resolve(&hole, &["--"]).exit_code, 1, "no agent arguments");
    }
}
