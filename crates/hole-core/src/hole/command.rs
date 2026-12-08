//! The argument lists of the Hole commands the plugin runs (the program, `hole`, is not part of them).
//! Commands are always lists of arguments passed to the process as they are, never shell strings.
//!
//! `hole start` has the shape:
//!
//! ```text
//! hole start agent[:profile] path [-d] [-n] [-r] [--update-agents] [-u] [--with-docker] [--trust-project]
//!      [--library PATH[:rw]]... [--library PASTE_DIR:/tmp/hole-idea-paste]
//!      [--library SESSION_DIR:/tmp/hole-idea-session:rw] --instance-id ID [-- agent args... [session args...]]
//! ```
//!
//! The project path is passed verbatim, so `.` stays `.` and is resolved by Hole against the working
//! directory (the IDE project root). The debug variant adds `-d` and leaves out the agent arguments,
//! because Hole refuses `-d` together with arguments after `--`. The paste folder is mounted read-only
//! after the user's libraries, the session hook folder read-write after it; creating them is up to the
//! caller. A builtin agent may get [arguments of the plugin](builtin_agent_args) before the user's.

use std::fmt;

use super::instance_id;
use crate::model::{NetworkSetting, SandboxConfig};

/// Separator after which Hole passes all arguments to the agent.
pub const AGENT_ARGS_SEPARATOR: &str = "--";
/// Container path of the paste folder: short, no spaces, and it does not reveal the host home path.
pub const PASTE_MOUNT: &str = "/tmp/hole-idea-paste";
/// Container path of the session hook folder of a start (read-write).
pub const SESSION_MOUNT: &str = "/tmp/hole-idea-session";
/// The command of the agent's `SessionStart` hook: it appends the hook's JSON input as one line to the
/// events file of the mounted session folder. Byte for byte the same on every start and in every
/// release, because Codex trusts a hook by the hash of its definition and asks again after any change.
pub const SESSION_HOOK_COMMAND: &str =
    "cat >> /tmp/hole-idea-session/events.jsonl; echo >> /tmp/hole-idea-session/events.jsonl";

/// Arguments put before the user's agent arguments for a builtin agent; one the user already passes is
/// not repeated. Before, not after: the user's arguments may start with a subcommand (`codex exec …`) that
/// rejects the top-level options. Codex: its default full-screen mode captures the mouse, so a clicked file
/// link opens in its own side pane instead of reaching the terminal's link handling.
pub fn builtin_agent_args(agent: &str) -> &'static [&'static str] {
    match agent {
        "codex" => &["--no-alt-screen"],
        _ => &[],
    }
}

/// What `hole start` runs in the sandbox.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StartMode {
    /// The agent, with the agent arguments.
    Agent,
    /// A debug shell (`-d`) instead of the agent; no agent arguments.
    Debug,
}

/// The session hook of one `hole start`: the host folder mounted read-write at [`SESSION_MOUNT`] and the
/// agent arguments that install the hook (and resume a session), appended after the user's.
#[derive(Clone, PartialEq, Eq)]
pub struct SessionHook {
    /// Host path of the start's hook folder, `None` when it could not be created (then the arguments
    /// only resume a session).
    pub host_folder: Option<String>,
    /// The arguments for the agent, e.g. `--settings …` and `--resume <id>`.
    pub agent_arguments: Vec<String>,
}

impl fmt::Debug for SessionHook {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // agent arguments may hold secrets
        f.debug_struct("SessionHook")
            .field("host_folder", &self.host_folder)
            .field(
                "agent_arguments",
                &format_args!("[{} arguments]", self.agent_arguments.len()),
            )
            .finish()
    }
}

/// A command that cannot be built from the given values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandError(pub String);

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CommandError {}

fn check_instance_id(instance_id: &str) -> Result<(), CommandError> {
    if instance_id::is_valid(instance_id) {
        Ok(())
    } else {
        Err(CommandError(format!(
            "Invalid instance ID '{instance_id}': expected 6 characters a-z, 0-9."
        )))
    }
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

/// `hole start …`: runs the agent ([`StartMode::Agent`]) or a debug shell ([`StartMode::Debug`]).
///
/// `paste_folder` is mounted read-only at [`PASTE_MOUNT`]; the hook's folder is mounted read-write at
/// [`SESSION_MOUNT`] and its arguments follow the user's (both left out of a debug shell).
pub fn start(
    config: &SandboxConfig,
    instance_id: &str,
    mode: StartMode,
    paste_folder: Option<&str>,
    hook: Option<&SessionHook>,
) -> Result<Vec<String>, CommandError> {
    if config.agent.trim().is_empty() {
        return Err(CommandError("Agent must not be blank.".into()));
    }
    check_instance_id(instance_id)?;
    let debug = mode == StartMode::Debug;
    let mut args = vec!["start".to_owned(), config.agent_spec()];
    args.push(if config.project_path.trim().is_empty() {
        SandboxConfig::DEFAULT_PROJECT_PATH.to_owned()
    } else {
        config.project_path.clone()
    });
    let flags = [
        (debug, "-d"),
        (config.dump_network_access, "-n"),
        (config.rebuild, "-r"),
        (config.update_agents, "--update-agents"),
        (config.unrestricted_network, "-u"),
        (config.with_docker, "--with-docker"),
        (config.trust_project, "--trust-project"),
    ];
    args.extend(
        flags
            .iter()
            .filter(|(on, _)| *on)
            .map(|(_, flag)| (*flag).to_owned()),
    );
    for library in config.libraries.iter().filter(|l| !l.is_blank()) {
        args.push("--library".into());
        args.push(library.to_argument());
    }
    if let Some(folder) = paste_folder {
        // no `:rw`: the sandbox only reads the pasted images
        args.push("--library".into());
        args.push(format!("{folder}:{PASTE_MOUNT}"));
    }
    if !debug && let Some(folder) = hook.and_then(|h| h.host_folder.as_deref()) {
        args.push("--library".into());
        args.push(format!("{folder}:{SESSION_MOUNT}:rw"));
    }
    args.push("--instance-id".into());
    args.push(instance_id.to_owned());
    if !debug {
        let user_args = parse_agent_args(&config.agent_args);
        let mut agent_args: Vec<String> = builtin_agent_args(config.agent.trim())
            .iter()
            .filter(|builtin| !user_args.iter().any(|arg| arg == *builtin))
            .map(|builtin| (*builtin).to_owned())
            .collect();
        agent_args.extend(user_args);
        if let Some(hook) = hook {
            agent_args.extend(hook.agent_arguments.iter().cloned());
        }
        if !agent_args.is_empty() {
            args.push(AGENT_ARGS_SEPARATOR.into());
            args.extend(agent_args);
        }
    }
    Ok(args)
}

/// `hole list --json --no-gc [id]`. `--no-gc` skips Hole's cleanup of dead sandboxes, which costs several
/// container engine calls; the list stays correct (a dead sandbox is never listed), and Hole still cleans
/// up on every `hole start` and every plain `hole list`. The plugin polls, so it always passes it.
pub fn list_json(instance_id: Option<&str>) -> Vec<String> {
    let mut args = strings(&["list", "--json", "--no-gc"]);
    args.extend(instance_id.map(str::to_owned));
    args
}

/// `hole version`, which prints `hole <version>`.
pub fn version() -> Vec<String> {
    strings(&["version"])
}

/// `hole settings get global`: prints the path of the global settings file and exits 0 when it exists,
/// fails otherwise.
pub fn settings_get_global() -> Vec<String> {
    strings(&["settings", "get", "global"])
}

/// `hole settings get project <dir>`: the same for the project settings file of an absolute directory.
pub fn settings_get_project(project_directory: &str) -> Vec<String> {
    strings(&["settings", "get", "project", project_directory])
}

/// `hole settings create global`: writes Hole's template to the global settings file (creating its
/// directories); fails when the file exists. No `--overwrite` / `--append`: the plugin only creates.
pub fn settings_create_global() -> Vec<String> {
    strings(&["settings", "create", "global"])
}

/// `hole settings create project <dir>`: the same for the project settings file.
pub fn settings_create_project(project_directory: &str) -> Vec<String> {
    strings(&["settings", "create", "project", project_directory])
}

/// `hole settings resolve <agent[:profile]> <dir>`: prints the merged settings `hole start` would run
/// with as JSON. Takes no start options and no `--`, which Hole rejects.
pub fn settings_resolve(agent_spec: &str, project_directory: &str) -> Vec<String> {
    strings(&["settings", "resolve", agent_spec, project_directory])
}

/// `hole modify <dir> <setting> list --instance-id ID --json`: the effective entries with their sources.
/// The sandbox is always named by its directory and ID: without a terminal Hole cannot ask which one.
pub fn modify_list(
    project_directory: &str,
    instance_id: &str,
    setting: NetworkSetting,
) -> Result<Vec<String>, CommandError> {
    modify(project_directory, instance_id, setting, "list", &[], true)
}

/// `hole modify <dir> network.allow list-blocked --instance-id ID --json`: the names the gateway refused,
/// newest first. It reads the gateway log, so it is the slowest call.
pub fn modify_list_blocked(
    project_directory: &str,
    instance_id: &str,
) -> Result<Vec<String>, CommandError> {
    modify(
        project_directory,
        instance_id,
        NetworkSetting::Allow,
        "list-blocked",
        &[],
        true,
    )
}

/// `hole modify <dir> <setting> add <values…> --instance-id ID`: all values in one gateway apply. Values
/// are separate arguments (no shell), so `*.example.com` needs no quoting.
pub fn modify_add(
    project_directory: &str,
    instance_id: &str,
    setting: NetworkSetting,
    values: &[String],
) -> Result<Vec<String>, CommandError> {
    modify(
        project_directory,
        instance_id,
        setting,
        "add",
        values,
        false,
    )
}

/// `hole modify <dir> <setting> remove <values…> --instance-id ID`; Hole removes only runtime entries.
pub fn modify_remove(
    project_directory: &str,
    instance_id: &str,
    setting: NetworkSetting,
    values: &[String],
) -> Result<Vec<String>, CommandError> {
    modify(
        project_directory,
        instance_id,
        setting,
        "remove",
        values,
        false,
    )
}

fn modify(
    project_directory: &str,
    instance_id: &str,
    setting: NetworkSetting,
    operation: &str,
    values: &[String],
    json: bool,
) -> Result<Vec<String>, CommandError> {
    check_instance_id(instance_id)?;
    if matches!(operation, "add" | "remove") && values.is_empty() {
        return Err(CommandError(format!(
            "{operation} needs at least one value."
        )));
    }
    let mut args = strings(&["modify", project_directory, setting.key(), operation]);
    args.extend(values.iter().cloned());
    args.push("--instance-id".into());
    args.push(instance_id.to_owned());
    if json {
        args.push("--json".into());
    }
    Ok(args)
}

/// A command line as a shell would need it typed, for the command preview (the process gets the argument
/// list itself): an argument with a space, a quote or another shell character is put in single quotes.
pub fn display(program: &str, args: &[String]) -> String {
    std::iter::once(program)
        .chain(args.iter().map(String::as_str))
        .map(|arg| {
            let plain = !arg.is_empty()
                && arg
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "-_./:=@%+,~".contains(c));
            if plain {
                arg.to_owned()
            } else {
                format!("'{}'", arg.replace('\'', "'\\''"))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Splits the free-text agent arguments the way a shell splits words, without expanding anything:
///
/// - unquoted whitespace separates arguments (a run of it counts once, so a doubled space never makes an
///   empty argument);
/// - `"…"` and `'…'` group words and are removed; inside one kind of quote the other is literal;
/// - `""` and `''` give an empty argument, which is kept;
/// - `\"` and `\'` are a literal quote; any other backslash is kept as it is.
pub fn parse_agent_args(agent_args: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut started = false;
    let mut quote: Option<char> = None;
    let mut chars = agent_args.trim().chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if matches!(chars.peek(), Some('"' | '\'')) => {
                current.push(chars.next().unwrap_or(c));
                started = true;
            }
            '"' | '\'' if quote.is_none() => {
                quote = Some(c);
                started = true;
            }
            c if quote == Some(c) => quote = None,
            c if quote.is_none() && c.is_whitespace() => {
                if started {
                    args.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            c => {
                current.push(c);
                started = true;
            }
        }
    }
    if started {
        args.push(current);
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Library;

    const ID: &str = "r8tq2c";

    fn args(items: &[&str]) -> Vec<String> {
        strings(items)
    }

    fn agent(config: &SandboxConfig) -> Vec<String> {
        start(config, ID, StartMode::Agent, None, None).unwrap()
    }

    fn debug(config: &SandboxConfig) -> Vec<String> {
        start(config, ID, StartMode::Debug, None, None).unwrap()
    }

    fn defaults() -> SandboxConfig {
        SandboxConfig::default()
    }

    #[test]
    fn defaults_start_the_agent_in_the_current_directory_with_the_instance_id() {
        assert_eq!(
            agent(&defaults()),
            args(&["start", "claude", ".", "--instance-id", ID])
        );
        assert_eq!(
            debug(&defaults()),
            args(&["start", "claude", ".", "-d", "--instance-id", ID])
        );
    }

    #[test]
    fn profile_is_joined_to_the_agent_and_a_blank_one_left_out() {
        let config = SandboxConfig {
            profile: "research".into(),
            ..defaults()
        };
        assert_eq!(agent(&config)[1], "claude:research");
        let blank = SandboxConfig {
            profile: "  ".into(),
            ..defaults()
        };
        assert_eq!(agent(&blank)[1], "claude");
    }

    #[test]
    fn all_flags_follow_the_documented_order_and_debug_comes_first() {
        let config = SandboxConfig {
            with_docker: true,
            unrestricted_network: true,
            trust_project: true,
            dump_network_access: true,
            rebuild: true,
            update_agents: true,
            ..defaults()
        };
        assert_eq!(
            agent(&config),
            args(&[
                "start",
                "claude",
                ".",
                "-n",
                "-r",
                "--update-agents",
                "-u",
                "--with-docker",
                "--trust-project",
                "--instance-id",
                ID
            ])
        );
        let some = SandboxConfig {
            with_docker: true,
            rebuild: true,
            ..defaults()
        };
        assert_eq!(
            debug(&some),
            args(&[
                "start",
                "claude",
                ".",
                "-d",
                "-r",
                "--with-docker",
                "--instance-id",
                ID
            ])
        );
    }

    #[test]
    fn libraries_are_repeated_in_order_trimmed_and_blank_rows_skipped() {
        let config = SandboxConfig {
            libraries: vec![
                Library::new("~/.m2/repository", false),
                Library::new("  ", true),
                Library::new(" /opt/shared libs ", true),
            ],
            ..defaults()
        };
        assert_eq!(
            agent(&config),
            args(&[
                "start",
                "claude",
                ".",
                "--library",
                "~/.m2/repository",
                "--library",
                "/opt/shared libs:rw",
                "--instance-id",
                ID
            ])
        );
    }

    #[test]
    fn agent_args_follow_the_separator_and_are_split_like_shell_words() {
        let config = SandboxConfig {
            agent_args: "--model opus -p \"explain this function\" 'a b'".into(),
            ..defaults()
        };
        assert_eq!(
            agent(&config),
            args(&[
                "start",
                "claude",
                ".",
                "--instance-id",
                ID,
                "--",
                "--model",
                "opus",
                "-p",
                "explain this function",
                "a b"
            ])
        );
        assert_eq!(
            debug(&config),
            args(&["start", "claude", ".", "-d", "--instance-id", ID]),
            "a debug shell leaves out the agent arguments"
        );
        let blank = SandboxConfig {
            agent_args: "   ".into(),
            ..defaults()
        };
        assert_eq!(
            agent(&blank),
            args(&["start", "claude", ".", "--instance-id", ID])
        );
    }

    #[test]
    fn codex_gets_no_alt_screen_so_clicked_file_links_reach_the_terminal() {
        let codex = SandboxConfig {
            agent: "codex".into(),
            ..defaults()
        };
        assert_eq!(
            agent(&codex),
            args(&[
                "start",
                "codex",
                ".",
                "--instance-id",
                ID,
                "--",
                "--no-alt-screen"
            ])
        );
        assert_eq!(
            debug(&codex),
            args(&["start", "codex", ".", "-d", "--instance-id", ID])
        );
    }

    #[test]
    fn builtin_agent_args_precede_user_args_and_are_not_repeated() {
        let config = SandboxConfig {
            agent: " codex ".into(),
            profile: "review".into(),
            agent_args: "exec x".into(),
            ..defaults()
        };
        // `codex exec x --no-alt-screen` is rejected, `codex --no-alt-screen exec x` is not
        assert_eq!(
            agent(&config),
            args(&[
                "start",
                "codex:review",
                ".",
                "--instance-id",
                ID,
                "--",
                "--no-alt-screen",
                "exec",
                "x"
            ])
        );
        let repeated = SandboxConfig {
            agent_args: "-m o3 --no-alt-screen".into(),
            ..config
        };
        assert_eq!(
            agent(&repeated),
            args(&[
                "start",
                "codex:review",
                ".",
                "--instance-id",
                ID,
                "--",
                "-m",
                "o3",
                "--no-alt-screen"
            ])
        );
        assert!(builtin_agent_args("claude").is_empty());
    }

    #[test]
    fn debug_of_a_session_hook_hides_the_agent_arguments() {
        let hook = SessionHook {
            host_folder: Some("/s".into()),
            agent_arguments: args(&["--api-key", "secret-value"]),
        };
        let text = format!("{hook:?}");
        assert!(
            !text.contains("secret-value") && text.contains("2 arguments"),
            "{text}"
        );
    }

    #[test]
    fn display_quotes_what_a_shell_would_split() {
        assert_eq!(
            display(
                "hole",
                &args(&["start", "claude", "/a b", "--", "-p", "it's", ""])
            ),
            "hole start claude '/a b' -- -p 'it'\\''s' ''"
        );
        assert_eq!(
            display("hole", &args(&["start", "~/x:rw", "$HOME"])),
            "hole start ~/x:rw '$HOME'"
        );
    }

    #[test]
    fn agent_args_splitting_rules() {
        assert_eq!(parse_agent_args("-p \"\" --x"), args(&["-p", "", "--x"]));
        assert_eq!(parse_agent_args("  a   b\t c  "), args(&["a", "b", "c"]));
        assert_eq!(parse_agent_args("''"), args(&[""]));
        assert_eq!(
            parse_agent_args("\"it's\" 'say \"hi\"'"),
            args(&["it's", "say \"hi\""])
        );
        assert_eq!(parse_agent_args("a\\\"b c\\d"), args(&["a\"b", "c\\d"]));
        assert_eq!(
            parse_agent_args("pre\"fix suf\"fix"),
            args(&["prefix suffix"])
        );
        assert_eq!(
            parse_agent_args("$HOME `id` a;b"),
            args(&["$HOME", "`id`", "a;b"])
        );
        assert_eq!(
            parse_agent_args("\"unclosed quote"),
            args(&["unclosed quote"])
        );
        assert_eq!(parse_agent_args(""), Vec::<String>::new());
    }

    #[test]
    fn project_path_is_passed_verbatim_and_blank_means_the_root() {
        let config = SandboxConfig {
            project_path: "/home/user/my project".into(),
            ..defaults()
        };
        assert_eq!(agent(&config)[2], "/home/user/my project");
        let relative = SandboxConfig {
            project_path: "../other".into(),
            ..defaults()
        };
        assert_eq!(agent(&relative)[2], "../other");
        let blank = SandboxConfig {
            project_path: " ".into(),
            ..defaults()
        };
        assert_eq!(agent(&blank)[2], ".");
    }

    #[test]
    fn full_configuration() {
        let config = SandboxConfig {
            agent: "codex".into(),
            profile: "review".into(),
            project_path: "/work/demo-shop".into(),
            with_docker: true,
            unrestricted_network: true,
            trust_project: true,
            dump_network_access: true,
            rebuild: true,
            update_agents: true,
            image_paste: true,
            libraries: vec![Library::new("~/lib", true)],
            agent_args: "--full-auto".into(),
        };
        let options = [
            "-n",
            "-r",
            "--update-agents",
            "-u",
            "--with-docker",
            "--trust-project",
            "--library",
            "~/lib:rw",
            "--instance-id",
            ID,
        ];
        let mut expected = args(&["start", "codex:review", "/work/demo-shop"]);
        expected.extend(args(&options));
        expected.extend(args(&["--", "--no-alt-screen", "--full-auto"]));
        assert_eq!(agent(&config), expected);
        let mut expected_debug = args(&["start", "codex:review", "/work/demo-shop", "-d"]);
        expected_debug.extend(args(&options));
        assert_eq!(debug(&config), expected_debug);
    }

    #[test]
    fn paste_folder_is_mounted_read_only_after_the_libraries() {
        let config = SandboxConfig {
            libraries: vec![Library::new("~/lib", true)],
            agent_args: "--model opus".into(),
            ..defaults()
        };
        let paste = format!("/home/user/plugin data/paste/{ID}");
        let mount = format!("{paste}:/tmp/hole-idea-paste");
        assert_eq!(
            start(&config, ID, StartMode::Agent, Some(&paste), None).unwrap(),
            args(&[
                "start",
                "claude",
                ".",
                "--library",
                "~/lib:rw",
                "--library",
                &mount,
                "--instance-id",
                ID,
                "--",
                "--model",
                "opus"
            ])
        );
        assert_eq!(
            start(&config, ID, StartMode::Debug, Some(&paste), None).unwrap(),
            args(&[
                "start",
                "claude",
                ".",
                "-d",
                "--library",
                "~/lib:rw",
                "--library",
                &mount,
                "--instance-id",
                ID
            ])
        );
    }

    #[test]
    fn session_hook_is_mounted_read_write_after_the_paste_folder_and_its_arguments_follow_the_users()
     {
        let config = SandboxConfig {
            agent_args: "--model opus".into(),
            ..defaults()
        };
        let hook = SessionHook {
            host_folder: Some(format!("/home/user/session/{ID}")),
            agent_arguments: args(&[
                "--settings",
                "/tmp/hole-idea-session/claude-settings.json",
                "--resume",
                "3f2a",
            ]),
        };
        let paste = format!("/home/user/paste/{ID}");
        assert_eq!(
            start(&config, ID, StartMode::Agent, Some(&paste), Some(&hook)).unwrap(),
            args(&[
                "start",
                "claude",
                ".",
                "--library",
                &format!("{paste}:/tmp/hole-idea-paste"),
                "--library",
                &format!("/home/user/session/{ID}:/tmp/hole-idea-session:rw"),
                "--instance-id",
                ID,
                "--",
                "--model",
                "opus",
                "--settings",
                "/tmp/hole-idea-session/claude-settings.json",
                "--resume",
                "3f2a"
            ])
        );
        let codex = SandboxConfig {
            agent: "codex".into(),
            image_paste: false,
            ..defaults()
        };
        let bare = SessionHook {
            host_folder: Some("/s".into()),
            agent_arguments: args(&["-c", "hooks.SessionStart=[]"]),
        };
        assert_eq!(
            start(&codex, ID, StartMode::Agent, None, Some(&bare)).unwrap(),
            args(&[
                "start",
                "codex",
                ".",
                "--library",
                "/s:/tmp/hole-idea-session:rw",
                "--instance-id",
                ID,
                "--",
                "--no-alt-screen",
                "-c",
                "hooks.SessionStart=[]"
            ])
        );
        assert_eq!(
            start(&codex, ID, StartMode::Debug, None, Some(&bare)).unwrap(),
            args(&["start", "codex", ".", "-d", "--instance-id", ID]),
            "a debug shell gets neither the hook folder nor its arguments"
        );
    }

    #[test]
    fn session_hook_command_stays_byte_identical() {
        // Codex trusts the hook by its hash: any change makes every user review it again
        assert_eq!(
            SESSION_HOOK_COMMAND,
            format!("cat >> {SESSION_MOUNT}/events.jsonl; echo >> {SESSION_MOUNT}/events.jsonl")
        );
    }

    #[test]
    fn rejects_a_malformed_instance_id_and_a_blank_agent() {
        for id in ["ABC123", "abc12", "abc-12"] {
            assert!(
                start(&defaults(), id, StartMode::Agent, None, None).is_err(),
                "{id}"
            );
        }
        let blank = SandboxConfig {
            agent: " ".into(),
            ..defaults()
        };
        assert_eq!(
            start(&blank, ID, StartMode::Agent, None, None),
            Err(CommandError("Agent must not be blank.".into()))
        );
    }

    #[test]
    fn list_version_and_settings() {
        assert_eq!(list_json(None), args(&["list", "--json", "--no-gc"]));
        assert_eq!(
            list_json(Some(ID)),
            args(&["list", "--json", "--no-gc", ID])
        );
        assert_eq!(version(), args(&["version"]));
        assert_eq!(settings_get_global(), args(&["settings", "get", "global"]));
        assert_eq!(
            settings_get_project("/work/my project"),
            args(&["settings", "get", "project", "/work/my project"])
        );
        assert_eq!(
            settings_create_global(),
            args(&["settings", "create", "global"])
        );
        assert_eq!(
            settings_create_project("/work/demo"),
            args(&["settings", "create", "project", "/work/demo"])
        );
        assert_eq!(
            settings_resolve("claude:research", "/work/demo"),
            args(&["settings", "resolve", "claude:research", "/work/demo"])
        );
    }

    #[test]
    fn modify_commands_name_the_sandbox_by_path_and_instance_id() {
        assert_eq!(
            modify_list("/work/my project", "k3x9a2", NetworkSetting::Allow).unwrap(),
            args(&[
                "modify",
                "/work/my project",
                "network.allow",
                "list",
                "--instance-id",
                "k3x9a2",
                "--json"
            ])
        );
        assert_eq!(
            modify_list_blocked("/work/demo", "k3x9a2").unwrap(),
            args(&[
                "modify",
                "/work/demo",
                "network.allow",
                "list-blocked",
                "--instance-id",
                "k3x9a2",
                "--json"
            ])
        );
        assert_eq!(
            modify_add(
                "/work/demo",
                "k3x9a2",
                NetworkSetting::HostGatewayDomains,
                &args(&["*.example.com:443,80", "db.example.com"])
            )
            .unwrap(),
            args(&[
                "modify",
                "/work/demo",
                "network.hostGatewayDomains",
                "add",
                "*.example.com:443,80",
                "db.example.com",
                "--instance-id",
                "k3x9a2"
            ])
        );
        assert_eq!(
            modify_remove(
                "/work/demo",
                "k3x9a2",
                NetworkSetting::Allow,
                &args(&["a.example.com"])
            )
            .unwrap(),
            args(&[
                "modify",
                "/work/demo",
                "network.allow",
                "remove",
                "a.example.com",
                "--instance-id",
                "k3x9a2"
            ])
        );
        assert!(modify_add("/work/demo", "k3x9a2", NetworkSetting::Allow, &[]).is_err());
        assert!(modify_list("/work/demo", "BAD", NetworkSetting::Allow).is_err());
    }
}
