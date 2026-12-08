use super::*;

#[test]
fn civil_date_inverts_the_day_count() {
    for (y, m, d) in [
        (1970, 1, 1),
        (2000, 2, 29),
        (2026, 12, 8),
        (2100, 3, 1),
        (1969, 12, 31),
    ] {
        assert_eq!(civil_date(days_since_epoch(y, m, d)), (y, m, d));
    }
}

#[test]
fn a_session_hook_without_a_folder_only_resumes() {
    let id = "0b7a2f2e-8c1d-4d5e-9f3a-1b2c3d4e5f60";
    let hook = session_hook(AgentKind::Claude, None, Some(id));
    assert_eq!(
        hook.agent_arguments,
        vec!["--resume".to_owned(), id.to_owned()]
    );
    let hook = session_hook(
        AgentKind::Codex,
        Some("/p/session/abc123".into()),
        Some("not-an-id"),
    );
    assert_eq!(hook.agent_arguments, AgentKind::Codex.hook_arguments());
    let hook = session_hook(AgentKind::Codex, Some("/p/session/abc123".into()), Some(id));
    assert_eq!(
        &hook.agent_arguments[2..],
        ["resume".to_owned(), id.to_owned()]
    );
}
use crate::testing::sample;
use std::collections::BTreeMap;

/// Files in memory: path → (text, modified); directories are implied by the paths.
#[derive(Default)]
struct Memory {
    files: BTreeMap<String, (String, u64)>,
    directories: Vec<String>,
}

impl Memory {
    fn put(&mut self, path: &str, text: &str, modified: u64) {
        self.files
            .insert(path.to_owned(), (text.to_owned(), modified));
    }
    fn dir(&mut self, path: &str) {
        self.directories.push(path.to_owned());
    }
}

impl AgentFiles for Memory {
    fn read(&self, path: &str) -> Option<String> {
        self.files.get(path).map(|f| f.0.clone())
    }
    fn list(&self, directory: &str) -> Option<Vec<(String, bool)>> {
        let prefix = format!("{}/", directory.trim_end_matches('/'));
        let mut entries: Vec<(String, bool)> = Vec::new();
        for path in self.files.keys().chain(self.directories.iter()) {
            if let Some(rest) = path.strip_prefix(&prefix) {
                let (name, is_dir) = match rest.split_once('/') {
                    Some((first, _)) => (first, true),
                    None => (rest, self.directories.contains(path)),
                };
                if !name.is_empty() && !entries.iter().any(|(n, _)| n == name) {
                    entries.push((name.to_owned(), is_dir));
                }
            }
        }
        (!entries.is_empty()).then_some(entries)
    }
    fn modified(&self, path: &str) -> Option<u64> {
        self.files.get(path).map(|f| f.1)
    }
    fn kind(&self, path: &str) -> Option<bool> {
        if self.files.contains_key(path) {
            return Some(false);
        }
        let prefix = format!("{}/", path.trim_end_matches('/'));
        (self.directories.iter().any(|d| d == path)
            || self
                .files
                .keys()
                .chain(&self.directories)
                .any(|p| p.starts_with(&prefix)))
        .then_some(true)
    }
}

const PROJECT: &str = "/home/user/project";
const NORMAL: &str = "6f1c2d3e-4a5b-4c6d-8e7f-001122334455";
const CLEARED: &str = "7a1c2d3e-4a5b-4c6d-8e7f-001122334455";
const AFTER_CLEAR: &str = "8b1c2d3e-4a5b-4c6d-8e7f-001122334455";
const NO_PROMPT: &str = "9c1c2d3e-4a5b-4c6d-8e7f-001122334455";

fn claude_home() -> AgentHome {
    AgentHome {
        kind: AgentKind::Claude,
        sessions: "/home/user/.claude/projects".into(),
        session_index: None,
    }
}

fn transcript(memory: &mut Memory, name: &str, id: &str, modified: u64) {
    let folder = format!(
        "/home/user/.claude/projects/{}",
        claude_folder_name(PROJECT)
    );
    memory.put(
        &format!("{folder}/{id}.jsonl"),
        &sample(&format!("agent-sessions/claude/{name}")),
        modified,
    );
}

#[test]
fn claude_sessions_with_a_prompt_newest_first() {
    let mut memory = Memory::default();
    transcript(&mut memory, "normal.jsonl", NORMAL, 100);
    transcript(&mut memory, "clear-only.jsonl", CLEARED, 160);
    transcript(&mut memory, "after-clear.jsonl", AFTER_CLEAR, 220);
    transcript(&mut memory, "no-prompt.jsonl", NO_PROMPT, 280);
    let list = sessions(&claude_home(), PROJECT, &memory, (2026, 12, 8));
    let ids: Vec<&str> = list.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(
        ids,
        vec![AFTER_CLEAR, NORMAL],
        "a /clear-only session and one without a prompt are left out"
    );
    assert_eq!(list[0].title.as_deref(), Some("Release notes"));
    assert_eq!(list[0].first_prompt, "Write the release notes");
    assert_eq!(list[0].git_branch.as_deref(), Some("main"));
    assert_eq!(
        list[1].title.as_deref(),
        Some("Login form validation"),
        "the last title wins"
    );
    assert_eq!(
        list[1].first_prompt,
        "Fix the login form\nso that it validates the e-mail"
    );
    assert_eq!(list[1].git_branch.as_deref(), Some("feature/login"));
    assert_eq!(list[1].last_activity, 100);
    assert!(!format!("{:?}", list[1]).contains("login"));

    assert!(has_conversation(&claude_home(), PROJECT, NORMAL, &memory));
    assert!(
        !has_conversation(&claude_home(), PROJECT, CLEARED, &memory),
        "only meta records"
    );
    assert!(!has_conversation(
        &claude_home(),
        PROJECT,
        &format!("../{NORMAL}"),
        &memory
    ));
    assert!(sessions(&claude_home(), "/home/user/other", &memory, (2026, 12, 8)).is_empty());
    assert_eq!(
        claude_folder_name("/home/user/my_project.v2"),
        "-home-user-my-project-v2"
    );
}

#[test]
fn codex_sessions_by_day_with_the_index_names() {
    let mut memory = Memory::default();
    let home = AgentHome {
        kind: AgentKind::Codex,
        sessions: "/home/user/.codex/sessions".into(),
        session_index: Some("/home/user/.codex/session_index.jsonl".into()),
    };
    memory.put(
        "/home/user/.codex/sessions/2026/11/29/rollout-2026-11-29T08-00-00-019ad3c1-aaaa-7bbb-8ccc-ddddeeeeffff.jsonl",
        &sample("agent-sessions/codex/tui-rollout.jsonl"),
        500,
    );
    memory.put(
        "/home/user/.codex/sessions/2026/11/30/rollout-2026-11-30T08-00-00-x.jsonl",
        &sample("agent-sessions/codex/exec-rollout.jsonl"),
        600,
    );
    memory.put(
        "/home/user/.codex/sessions/2026/10/01/rollout-old.jsonl",
        &sample("agent-sessions/codex/tui-rollout.jsonl"),
        1,
    );
    memory.put(
        "/home/user/.codex/session_index.jsonl",
        &sample("agent-sessions/codex/session_index.jsonl"),
        0,
    );
    let list = sessions(&home, PROJECT, &memory, (2026, 12, 8));
    assert!(!list.is_empty());
    let tui = list
        .iter()
        .find(|s| s.id == "019ad3c1-aaaa-7bbb-8ccc-ddddeeeeffff")
        .unwrap();
    assert_eq!(
        tui.title.as_deref(),
        Some("API client refactoring"),
        "the newest name wins"
    );
    assert_eq!(tui.first_prompt, "Refactor the API client");
    assert_eq!(tui.git_branch.as_deref(), Some("feature/api"));
    assert!(has_conversation(
        &home,
        PROJECT,
        "019ad3c1-aaaa-7bbb-8ccc-ddddeeeeffff",
        &memory
    ));
    assert!(!has_conversation(
        &home,
        "/elsewhere",
        "019ad3c1-aaaa-7bbb-8ccc-ddddeeeeffff",
        &memory
    ));
}

#[test]
fn a_start_is_tracked_only_without_a_debug_shell_a_conflict_or_a_missing_mount() {
    let mut memory = Memory::default();
    memory.dir("/home/user/.claude");
    let env: HashMap<String, String> = [("HOME".to_owned(), "/home/user".to_owned())].into();
    let settings = |json: &str| ResolvedSettings::new(serde_json::from_str(json).unwrap());
    let mounted = settings(r#"{"files": {"include": {"~/.claude": "~/.claude"}}}"#);
    let tracked = |s: &ResolvedSettings, user: &[&str], debug: bool| {
        let user: Vec<String> = user.iter().map(|a| (*a).to_owned()).collect();
        tracked_home(
            s,
            AgentKind::Claude,
            &user,
            debug,
            PROJECT,
            "/home/user",
            &env,
            &memory,
        )
    };
    assert_eq!(
        tracked(&mounted, &[], false).unwrap().sessions,
        "/home/user/.claude/projects"
    );
    assert_eq!(
        tracked(&mounted, &[], true).unwrap_err(),
        "a debug shell runs no agent"
    );
    assert_eq!(
        tracked(&mounted, &["--model", "x", "--continue"], false).unwrap_err(),
        "the agent arguments contain --continue"
    );
    let by_settings = settings(
        r#"{"files": {"include": {"~/.claude": "~/.claude"}}, "agents": {"claude": {"args": ["-r"]}}}"#,
    );
    assert_eq!(
        tracked(&by_settings, &[], false).unwrap_err(),
        "the agent arguments contain -r"
    );
    assert!(
        tracked(&settings("{}"), &[], false)
            .unwrap_err()
            .contains("~/.claude")
    );
}

#[test]
fn a_mount_the_plugin_cannot_see_turns_tracking_off_when_it_would_be_in_effect() {
    struct Partial(Memory);
    impl AgentFiles for Partial {
        fn read(&self, path: &str) -> Option<String> {
            self.0.read(path)
        }
        fn list(&self, directory: &str) -> Option<Vec<(String, bool)>> {
            self.0.list(directory)
        }
        fn modified(&self, path: &str) -> Option<u64> {
            self.0.modified(path)
        }
        fn kind(&self, path: &str) -> Option<bool> {
            self.0.kind(path)
        }
        fn is_unknown(&self, path: &str) -> bool {
            path.starts_with("/srv/")
        }
    }
    let mut memory = Memory::default();
    memory.dir("/home/user/.claude");
    let files = Partial(memory);
    let env: HashMap<String, String> = [("HOME".to_owned(), "/home/user".to_owned())].into();
    let settings = |json: &str| ResolvedSettings::new(serde_json::from_str(json).unwrap());
    let find = |s: &ResolvedSettings| {
        AgentHome::find(s, AgentKind::Claude, PROJECT, "/home/user", &env, &files)
    };
    let shadowed = settings(
        r#"{"files": {"include": {"~/.claude": "~/.claude", "/srv/shared/claude-projects": "~/.claude/projects"}}}"#,
    );
    assert_eq!(find(&shadowed), None);
    let elsewhere = settings(
        r#"{"files": {"include": {"~/.claude": "~/.claude", "/srv/tools": "/opt/tools"}}}"#,
    );
    assert_eq!(
        find(&elsewhere).unwrap().sessions,
        "/home/user/.claude/projects"
    );
}

#[test]
fn the_home_follows_holes_mounts() {
    let mut memory = Memory::default();
    memory.dir("/home/user/.claude");
    memory.dir("/home/user/.claude-work");
    memory.dir("/home/user/.codex/sessions");
    let env: HashMap<String, String> = [("HOME".to_owned(), "/home/user".to_owned())].into();
    let settings = |json: &str| ResolvedSettings::new(serde_json::from_str(json).unwrap());

    let mounted = settings(r#"{"files": {"include": {"~/.claude": "~/.claude"}}}"#);
    assert_eq!(
        AgentHome::find(
            &mounted,
            AgentKind::Claude,
            PROJECT,
            "/home/user",
            &env,
            &memory
        )
        .unwrap()
        .sessions,
        "/home/user/.claude/projects"
    );
    assert_eq!(
        AgentHome::find(
            &settings("{}"),
            AgentKind::Claude,
            PROJECT,
            "/home/user",
            &env,
            &memory
        ),
        None
    );

    let moved = settings(
        r#"{"environment": {"CLAUDE_CONFIG_DIR": "$HOME/.claude-work"}, "files": {"include": {"~/.claude-work": "~/.claude-work"}}}"#,
    );
    assert_eq!(
        AgentHome::find(
            &moved,
            AgentKind::Claude,
            PROJECT,
            "/home/user",
            &env,
            &memory
        )
        .unwrap()
        .sessions,
        "/home/user/.claude-work/projects"
    );
    let undefined = settings(
        r#"{"environment": {"CLAUDE_CONFIG_DIR": "$OTHER/x"}, "files": {"include": {"~/.claude": "~/.claude"}}}"#,
    );
    assert_eq!(
        AgentHome::find(
            &undefined,
            AgentKind::Claude,
            PROJECT,
            "/home/user",
            &env,
            &memory
        ),
        None
    );

    let codex = settings(
        r#"{"libraries": {"~/.codex/sessions": {"path": "~/.codex/sessions", "readwrite": true}}}"#,
    );
    let home = AgentHome::find(
        &codex,
        AgentKind::Codex,
        PROJECT,
        "/home/user",
        &env,
        &memory,
    )
    .unwrap();
    assert_eq!(home.sessions, "/home/user/.codex/sessions");
    assert_eq!(home.session_index, None, "no mount covers the index");

    let missing = settings(r#"{"files": {"include": {"~/.nothing": "~/.claude"}}}"#);
    assert_eq!(
        AgentHome::find(
            &missing,
            AgentKind::Claude,
            PROJECT,
            "/home/user",
            &env,
            &memory
        ),
        None
    );
}

#[test]
fn kinds_ids_hook_and_resume_arguments() {
    assert_eq!(AgentKind::of("claude:work"), Some(AgentKind::Claude));
    assert_eq!(AgentKind::of(" Codex "), Some(AgentKind::Codex));
    assert_eq!(AgentKind::of("gemini"), None);
    assert!(AgentKind::Claude.is_session_id(NORMAL));
    assert!(!AgentKind::Claude.is_session_id("../x"));
    assert_eq!(
        AgentKind::Claude.hook_arguments(),
        vec!["--settings", "/tmp/hole-idea-session/claude-settings.json"]
    );
    assert_eq!(
        AgentKind::Codex.hook_arguments()[1],
        "hooks.SessionStart=[{hooks=[{type=\"command\",command=\"cat >> /tmp/hole-idea-session/events.jsonl; echo >> /tmp/hole-idea-session/events.jsonl\"}]}]"
    );
    assert_eq!(
        AgentKind::Codex.resume_arguments(NORMAL).unwrap(),
        vec!["resume", NORMAL]
    );
    assert_eq!(AgentKind::Claude.resume_arguments("x"), None);
    assert_eq!(
        claude_settings(),
        "{\"hooks\":{\"SessionStart\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"cat >> /tmp/hole-idea-session/events.jsonl; echo >> /tmp/hole-idea-session/events.jsonl\"}]}]}}\n"
    );
}

#[test]
fn the_current_session_is_the_last_event_with_an_id_shape() {
    let events = format!(
        "{{\"session_id\":\"{NORMAL}\",\"source\":\"startup\"}}\n\n{{\"session_id\":\"{AFTER_CLEAR}\"}}\n\n"
    );
    assert_eq!(
        current_session(&events, AgentKind::Claude).as_deref(),
        Some(AFTER_CLEAR)
    );
    assert_eq!(
        current_session("{\"session_id\":\"../x\"}", AgentKind::Claude),
        None
    );
    assert_eq!(current_session("", AgentKind::Claude), None);
    assert_eq!(current_session("not json", AgentKind::Claude), None);
}

fn args(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn conflicting_agent_arguments() {
    assert_eq!(
        args_conflict(AgentKind::Claude, &args(&["--model", "opus"]), &[]),
        None
    );
    assert_eq!(
        args_conflict(AgentKind::Claude, &args(&["--resume=x"]), &[]).as_deref(),
        Some("--resume")
    );
    assert_eq!(
        args_conflict(AgentKind::Claude, &[], &args(&["-c"])).as_deref(),
        Some("-c")
    );
    assert_eq!(
        args_conflict(AgentKind::Claude, &args(&["--", "x"]), &[]).as_deref(),
        Some("--")
    );
    assert_eq!(
        args_conflict(AgentKind::Codex, &args(&["-m", "o3", "--full-auto"]), &[]),
        None
    );
    assert_eq!(
        args_conflict(AgentKind::Codex, &args(&["exec", "x"]), &[]).as_deref(),
        Some("exec")
    );
    assert_eq!(
        args_conflict(AgentKind::Codex, &args(&["-c", "hooks.x=1"]), &[]).as_deref(),
        Some("-c hooks.…")
    );
    assert_eq!(
        args_conflict(AgentKind::Codex, &args(&["--config=hooks={}"]), &[]).as_deref(),
        Some("--config hooks.…")
    );
    assert_eq!(
        args_conflict(AgentKind::Codex, &args(&["-c", "model=o3"]), &[]),
        None
    );
    assert_eq!(
        args_conflict(AgentKind::Codex, &args(&["fix the bug"]), &[]).as_deref(),
        Some("a positional argument")
    );
    assert_eq!(
        args_conflict(AgentKind::Codex, &args(&["--model=o3", "fix"]), &[]).as_deref(),
        Some("a positional argument")
    );
}

#[test]
fn a_restart_continues_the_session_when_it_can() {
    let yes = |_: &str| true;
    let no = |_: &str| false;
    assert_eq!(resume_id(&ResumePolicy::New, yes), None);
    assert_eq!(
        resume_id(&ResumePolicy::Resume(NORMAL.into()), no).as_deref(),
        Some(NORMAL)
    );
    let continue_with = |session: Option<&str>, failed| ResumePolicy::Continue {
        exited_session: session.map(str::to_owned),
        exited_resume_failed: failed,
    };
    assert_eq!(
        resume_id(&continue_with(Some(NORMAL), false), yes).as_deref(),
        Some(NORMAL)
    );
    assert_eq!(
        resume_id(&continue_with(Some(NORMAL), false), no),
        None,
        "no conversation"
    );
    assert_eq!(
        resume_id(&continue_with(Some(NORMAL), true), yes),
        None,
        "the resume failed"
    );
    assert_eq!(resume_id(&continue_with(None, false), yes), None);
}

#[test]
fn civil_days() {
    assert_eq!(days_since_epoch(1970, 1, 1), 0);
    assert_eq!(days_since_epoch(2000, 3, 1), 11_017);
    assert_eq!(
        days_since_epoch(2026, 12, 8) - days_since_epoch(2026, 11, 8),
        30
    );
}
