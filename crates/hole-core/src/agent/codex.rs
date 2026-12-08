//! Codex's sessions, read from its rollout files (`<sessions>/YYYY/MM/DD/rollout-<time>-<id>.jsonl`), newest
//! day first, at most 50 sessions, 30 days back and 2 000 files read. Line 1 (`session_meta`) decides; only a
//! matching file is read further for the first prompt. The title is the newest `thread_name` of
//! `session_index.jsonl`. Compressed rollouts are skipped.

use std::collections::HashMap;

use super::{AgentFiles, AgentHome, AgentKind, SessionSummary, lines};
use crate::paths::join;
use serde_json::{Map, Value};

const MAX_SESSIONS: usize = 50;
const MAX_DAYS: i64 = 30;
const MAX_FILES: usize = 2_000;
const MAX_PROMPT_LINES: usize = 200;
const PROMPT_BUDGET: usize = 2 * 1024 * 1024;
const INJECTED_PREFIXES: [&str; 8] = [
    "<environment_context>",
    "<user_instructions>",
    "<user_shell_command>",
    "<permissions instructions>",
    "<developer_instructions>",
    "<INSTRUCTIONS>",
    "<turn_aborted>",
    "# AGENTS.md instructions",
];

/// Days since 1970-01-01 of a civil date (proleptic Gregorian).
pub fn days(y: i32, m: u32, d: u32) -> i64 {
    let y = i64::from(y) - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (i64::from(m) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn numbered(files: &impl AgentFiles, folder: &str) -> Vec<String> {
    let mut names: Vec<String> = files
        .list(folder)
        .unwrap_or_default()
        .into_iter()
        .filter(|(name, directory)| {
            *directory && !name.is_empty() && name.bytes().all(|c| c.is_ascii_digit())
        })
        .map(|(name, _)| name)
        .collect();
    names.sort_by(|a, b| b.cmp(a));
    names
}

pub fn list(
    home: &AgentHome,
    cwd: &str,
    files: &impl AgentFiles,
    today: (i32, u32, u32),
) -> Vec<SessionSummary> {
    if files.kind(&home.sessions) != Some(true) {
        return Vec::new();
    }
    let oldest = days(today.0, today.1, today.2) - MAX_DAYS;
    let names = names(home, files);
    let mut sessions = Vec::new();
    let mut read_files = 0;
    'scan: for year in numbered(files, &home.sessions) {
        let year_folder = join(&home.sessions, &year);
        for month in numbered(files, &year_folder) {
            let month_folder = join(&year_folder, &month);
            for day in numbered(files, &month_folder) {
                let (Ok(y), Ok(m), Ok(d)) = (year.parse(), month.parse(), day.parse()) else {
                    continue;
                };
                if days(y, m, d) < oldest {
                    continue;
                }
                let day_folder = join(&month_folder, &day);
                let mut rollouts: Vec<String> = files
                    .list(&day_folder)
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|(n, dir)| !dir && n.starts_with("rollout-") && n.ends_with(".jsonl"))
                    .map(|(n, _)| n)
                    .collect();
                rollouts.sort_by(|a, b| b.cmp(a));
                for name in rollouts {
                    read_files += 1;
                    if read_files > MAX_FILES {
                        break 'scan;
                    }
                    let path = join(&day_folder, &name);
                    if let Some(session) = read(&path, cwd, &names, files) {
                        sessions.push(session);
                        if sessions.len() >= MAX_SESSIONS {
                            break 'scan;
                        }
                    }
                }
            }
        }
    }
    sessions
}

pub fn has_conversation(home: &AgentHome, cwd: &str, id: &str, files: &impl AgentFiles) -> bool {
    if !AgentKind::Codex.is_session_id(id) {
        return false;
    }
    let suffix = format!("-{}.jsonl", id.to_ascii_lowercase());
    for year in numbered(files, &home.sessions) {
        let year_folder = join(&home.sessions, &year);
        for month in numbered(files, &year_folder) {
            let month_folder = join(&year_folder, &month);
            for day in numbered(files, &month_folder) {
                let day_folder = join(&month_folder, &day);
                for (name, directory) in files.list(&day_folder).unwrap_or_default() {
                    if !directory
                        && name.to_ascii_lowercase().ends_with(&suffix)
                        && read(&join(&day_folder, &name), cwd, &HashMap::new(), files)
                            .is_some_and(|s| s.id.eq_ignore_ascii_case(id))
                    {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn read(
    path: &str,
    cwd: &str,
    names: &HashMap<String, String>,
    files: &impl AgentFiles,
) -> Option<SessionSummary> {
    let text = files.read(path)?;
    let meta = lines::object(text.lines().next()?)?;
    if lines::string(Some(&meta), "type") != Some("session_meta") {
        return None;
    }
    let payload = lines::child(Some(&meta), "payload");
    let id = lines::string(payload, "id")?;
    if !AgentKind::Codex.is_session_id(id) || lines::string(payload, "cwd") != Some(cwd) {
        return None;
    }
    let prompt = first_prompt(&text)?;
    let branch =
        lines::string(lines::child(payload, "git"), "branch").filter(|b| !b.trim().is_empty());
    Some(SessionSummary {
        id: id.to_owned(),
        title: names.get(id).cloned(),
        first_prompt: prompt.trim().to_owned(),
        git_branch: branch.map(str::to_owned),
        last_activity: files.modified(path).unwrap_or(0),
    })
}

fn first_prompt(text: &str) -> Option<String> {
    for line in lines::head(text, PROMPT_BUDGET, MAX_PROMPT_LINES + 1)
        .into_iter()
        .skip(1)
    {
        let Some(record) = lines::object(line) else {
            continue;
        };
        let Some(payload) = lines::child(Some(&record), "payload") else {
            continue;
        };
        let kind = lines::string(Some(&record), "type");
        let payload_kind = lines::string(Some(payload), "type");
        if kind == Some("event_msg")
            && payload_kind == Some("user_message")
            && let Some(message) =
                lines::string(Some(payload), "message").filter(|m| !m.trim().is_empty())
        {
            return Some(message.to_owned());
        }
        if kind == Some("response_item")
            && payload_kind == Some("message")
            && lines::string(Some(payload), "role") == Some("user")
            && let Some(text) = message_text(payload)
            && !text.trim().is_empty()
            && !INJECTED_PREFIXES
                .iter()
                .any(|p| text.trim_start().starts_with(p))
        {
            return Some(text.to_owned());
        }
    }
    None
}

fn message_text(payload: &Map<String, Value>) -> Option<&str> {
    payload
        .get("content")?
        .as_array()?
        .iter()
        .find_map(|part| part.as_object()?.get("text")?.as_str())
}

/// The names the user gave threads; the newest line of an ID wins.
fn names(home: &AgentHome, files: &impl AgentFiles) -> HashMap<String, String> {
    let mut names = HashMap::new();
    let Some(text) = home
        .session_index
        .as_deref()
        .and_then(|index| files.read(index))
    else {
        return names;
    };
    for line in lines::tail(&text, 1024 * 1024) {
        let entry = lines::object(line);
        if let (Some(id), Some(name)) = (
            lines::string(entry.as_ref(), "id"),
            lines::string(entry.as_ref(), "thread_name"),
        ) && !name.trim().is_empty()
        {
            names.insert(id.to_owned(), name.trim().to_owned());
        }
    }
    names
}
