//! Claude Code's sessions, read from its transcripts the way Claude's own picker reads them: the head (64 KiB)
//! gives the first prompt (`user` record that is not meta) with its `cwd` and `gitBranch`, the tail (64 KiB)
//! the title (the last `ai-title` / `agent-name`). Only sessions of this project with a prompt are kept.

use super::{AgentFiles, AgentHome, AgentKind, SessionSummary, lines};
use crate::paths::join;
use serde_json::{Map, Value};

const CHUNK: usize = 64 * 1024;
const MAX_SESSIONS: usize = 50;
/// Folder names are cut at this length by Claude (it appends a hash the plugin does not replicate).
const MAX_FOLDER_NAME: usize = 200;
const META_PREFIXES: [&str; 3] = ["<command-name>", "<local-command-", "<command-message>"];

/// Claude's folder name of a working directory: every character outside `[a-zA-Z0-9]` becomes `-`.
pub fn encode(cwd: &str) -> String {
    cwd.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

fn project_folders(sessions: &str, cwd: &str, files: &impl AgentFiles) -> Vec<String> {
    let name = encode(cwd);
    if name.chars().count() <= MAX_FOLDER_NAME {
        let folder = join(sessions, &name);
        return if files.kind(&folder) == Some(true) {
            vec![folder]
        } else {
            Vec::new()
        };
    }
    let prefix: String = name.chars().take(MAX_FOLDER_NAME).collect();
    files
        .list(sessions)
        .unwrap_or_default()
        .into_iter()
        .filter(|(n, directory)| *directory && n.starts_with(&prefix))
        .map(|(n, _)| join(sessions, &n))
        .collect()
}

pub fn list(home: &AgentHome, cwd: &str, files: &impl AgentFiles) -> Vec<SessionSummary> {
    let mut transcripts: Vec<(String, u64)> = Vec::new();
    for folder in project_folders(&home.sessions, cwd, files) {
        for (name, directory) in files.list(&folder).unwrap_or_default() {
            if !directory && name.ends_with(".jsonl") {
                let path = join(&folder, &name);
                let modified = files.modified(&path).unwrap_or(0);
                transcripts.push((path, modified));
            }
        }
    }
    transcripts.sort_by_key(|t| std::cmp::Reverse(t.1));
    transcripts
        .into_iter()
        .take(MAX_SESSIONS)
        .filter_map(|(path, modified)| read(&path, cwd, true, modified, files))
        .collect()
}

pub fn has_conversation(home: &AgentHome, cwd: &str, id: &str, files: &impl AgentFiles) -> bool {
    AgentKind::Claude.is_session_id(id)
        && project_folders(&home.sessions, cwd, files)
            .iter()
            .any(|folder| {
                read(&join(folder, &format!("{id}.jsonl")), cwd, false, 0, files).is_some()
            })
}

fn read(
    path: &str,
    cwd: &str,
    with_title: bool,
    modified: u64,
    files: &impl AgentFiles,
) -> Option<SessionSummary> {
    let text = files.read(path)?;
    let mut found = None;
    for line in lines::head(&text, CHUNK, usize::MAX) {
        let Some(record) = lines::object(line) else {
            continue;
        };
        if lines::string(Some(&record), "type") != Some("user")
            || record.get("isMeta") == Some(&Value::Bool(true))
        {
            continue;
        }
        let Some(prompt) = prompt_text(&record) else {
            continue;
        };
        let trimmed = prompt.trim_start();
        if trimmed.is_empty() || META_PREFIXES.iter().any(|p| trimmed.starts_with(p)) {
            continue;
        }
        found = Some((
            prompt.to_owned(),
            lines::string(Some(&record), "cwd").map(str::to_owned),
            lines::string(Some(&record), "gitBranch").map(str::to_owned),
        ));
        break;
    }
    let (prompt, record_cwd, branch) = found?;
    if record_cwd.as_deref() != Some(cwd) {
        return None;
    }
    let name = path.rsplit('/').next()?;
    let id = name.strip_suffix(".jsonl")?;
    if !AgentKind::Claude.is_session_id(id) {
        return None;
    }
    let title = if with_title { title(&text) } else { None };
    Some(SessionSummary {
        id: id.to_owned(),
        title,
        first_prompt: prompt.trim().to_owned(),
        git_branch: branch.filter(|b| !b.trim().is_empty()),
        last_activity: modified,
    })
}

fn title(text: &str) -> Option<String> {
    let mut title = None;
    for line in lines::tail(text, CHUNK) {
        let Some(record) = lines::object(line) else {
            continue;
        };
        let value = match lines::string(Some(&record), "type") {
            Some("ai-title") => lines::string(Some(&record), "aiTitle"),
            Some("agent-name") => lines::string(Some(&record), "agentName"),
            _ => None,
        };
        if let Some(value) = value.filter(|v| !v.trim().is_empty()) {
            title = Some(value.trim().to_owned());
        }
    }
    title
}

/// The text of a user record: its `message.content` string, or the first `text` part of the content array.
fn prompt_text(record: &Map<String, Value>) -> Option<&str> {
    match lines::child(Some(record), "message")?.get("content")? {
        Value::String(text) => Some(text),
        Value::Array(parts) => parts.iter().find_map(|part| {
            let part = part.as_object()?;
            (lines::string(Some(part), "type") == Some("text"))
                .then(|| lines::string(Some(part), "text"))?
        }),
        _ => None,
    }
}
