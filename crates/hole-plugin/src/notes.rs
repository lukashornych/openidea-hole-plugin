//! The intention *Hole: Send Selection to Sandbox…*, offered for every non-empty selection, and the Project view's
//! editor tabs' and editor's *Send to Hole…* for the selected files and folders or the editor's selection. Code actions are asked
//! for on every caret move in every editor, with the whole document, and a call past 500 ms ends the instance and
//! with it every sandbox: the offer makes no host call and never reads the document's text.
//!
//! A picked action resolves without a window the plugin could name or reveal a view in: the tool window of the
//! file's project is asked by an event to open the dialog (it knows its sandboxes), and the action itself is
//! cancelled (silent in the editor).

use hole_core::note;
use openidea_plugin::providers::{CodeAction, Document, Providers};
use openidea_plugin::{Error, Invocation, LogLevel, NotificationLevel, Range, host};

use crate::protocol::{NoteReference, NoteRequested, event};
use crate::{HolePlugin, VIEW, hostfs, store};

const TITLE: &str = "Hole: Send Selection to Sandbox…";

impl Providers for HolePlugin {
    fn code_actions(&mut self, doc: &Document, selection: Range) -> Vec<CodeAction> {
        let Some((first_line, last_line)) = note::selected_lines(
            (selection.start.line, selection.start.character),
            (selection.end.line, selection.end.character),
        ) else {
            return Vec::new();
        };
        let reference = NoteReference {
            file: doc.path.clone(),
            first_line: Some(first_line),
            last_line: Some(last_line),
        };
        let Ok(data) = serde_json::to_string(&reference) else {
            return Vec::new();
        };
        vec![CodeAction {
            title: TITLE.into(),
            // no kind: the bulb lights and no `only` query (quick fixes, refactorings, actions on save) lists it
            kind: None,
            preferred: false,
            edits: Vec::new(),
            data: Some(data),
        }]
    }

    fn resolve_code_action(
        &mut self,
        _doc: &Document,
        action: CodeAction,
    ) -> Result<CodeAction, Error> {
        let Some(reference) = action
            .data
            .as_deref()
            .and_then(|data| serde_json::from_str::<NoteReference>(data).ok())
        else {
            return Err(Error::Cancelled);
        };
        // the window's project is the only trace of the editor's window a provider call has
        let project_root =
            host::project_of(&reference.file).and_then(|project| project.root().ok());
        request_dialog(project_root, vec![reference]);
        Err(Error::Cancelled)
    }
}

/// *Send to Hole…* of the Project view and the editor tabs (the selected files and folders) and of the editor (its
/// selection, or its file without one), routed by the window's project. The tool window comes to the front first, so
/// one never opened since the IDE started shows that it has no sandbox.
pub fn send_files(ctx: &Invocation) -> Result<(), Error> {
    let paths = ctx.selected_paths();
    if paths.is_empty() {
        return match editor_reference(ctx) {
            Some(reference) => {
                let project_root = ctx.project().and_then(|project| project.root().ok());
                let _ = host::reveal_view(VIEW);
                request_dialog(project_root, vec![reference]);
                Ok(())
            }
            None => {
                host::notify(
                    NotificationLevel::Info,
                    "Hole",
                    "Select files or folders in the Project view, or text in an editor, to send them to a sandbox.",
                );
                Ok(())
            }
        };
    }
    let project_root = ctx
        .project()
        .and_then(|project| project.root().ok())
        .or_else(|| {
            paths
                .first()
                .and_then(|p| host::project_of(p))
                .and_then(|p| p.root().ok())
        });
    let references = paths
        .into_iter()
        .map(|file| {
            let directory = !file.ends_with('/')
                && hostfs::stat(&file, project_root.as_deref()) == hostfs::PathState::Directory;
            NoteReference {
                file: if directory { format!("{file}/") } else { file },
                first_line: None,
                last_line: None,
            }
        })
        .collect::<Vec<_>>();
    // checked with the folders' slashes, as the dialog's *Send* is
    if !note::references_fit(references.iter().map(|r| r.file.as_str())) {
        host::notify(
            NotificationLevel::Warning,
            "Hole",
            &format!(
                "Too many files to send at once: select at most {} files and folders, with paths of at most {} KiB together.",
                note::REFERENCES_MAX,
                note::REFERENCES_MAX_BYTES / 1024
            ),
        );
        return Ok(());
    }
    let _ = host::reveal_view(VIEW);
    request_dialog(project_root, references);
    Ok(())
}

/// The focused editor's file with its selected lines (the first selection), or without lines when nothing is
/// selected or the selections cannot be read (no `editor.read`); `None` without an editor of a file on disk.
fn editor_reference(ctx: &Invocation) -> Option<NoteReference> {
    let editor = ctx.editor()?;
    let file = editor.path();
    if !file.starts_with('/') || !note::references_fit([file.as_str()]) {
        return None;
    }
    let lines = editor
        .selections()
        .ok()
        .and_then(|selections| selections.into_iter().next())
        .and_then(|s| {
            note::selected_lines(
                (s.start.line, s.start.character),
                (s.end.line, s.end.character),
            )
        });
    Some(NoteReference {
        file,
        first_line: lines.map(|l| l.0),
        last_line: lines.map(|l| l.1),
    })
}

/// Asks the tool window of `project_root` (without one, the tool window used last) for the Send to Agent dialog.
fn request_dialog(project_root: Option<String>, references: Vec<NoteReference>) {
    let origin = store::page_state("active-window")
        .map(|key| store::get(&key))
        .and_then(|value| value.as_str().map(str::to_owned));
    let requested = NoteRequested {
        project_root,
        origin,
        references,
    };
    if let Err(e) = host::post_view_message(VIEW, &event("noteRequested", &requested)) {
        host::log(
            LogLevel::Warn,
            &format!("Could not ask the Hole tool window for the Send to Agent dialog: {e}"),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::Position;
    use openidea_plugin::mock::MockHost;
    use serde_json::{Value, json};

    fn doc(path: &str) -> Document {
        Document {
            path: path.into(),
            language: "rust".into(),
            version: 1,
            text: String::new(),
        }
    }

    fn range(start: (u32, u32), end: (u32, u32)) -> Range {
        Range::new(Position::new(start.0, start.1), Position::new(end.0, end.1))
    }

    #[test]
    fn offers_the_intention_for_every_selection() {
        // no capability at all: the offer needs no host call
        let _host = MockHost::install();
        let mut plugin = HolePlugin;
        let file = doc("/work/app/src/main.rs");
        assert!(
            plugin.code_actions(&file, range((3, 4), (3, 4))).is_empty(),
            "a caret"
        );

        let actions = plugin.code_actions(&file, range((11, 0), (18, 0)));
        let [action] = actions.as_slice() else {
            panic!("one action: {actions:?}");
        };
        assert_eq!(action.title, TITLE);
        assert_eq!(action.kind, None);
        assert!(!action.preferred && action.edits.is_empty());
        let data: Value = serde_json::from_str(action.data.as_deref().unwrap()).unwrap();
        assert_eq!(
            data,
            json!({ "file": "/work/app/src/main.rs", "firstLine": 12, "lastLine": 18 })
        );
    }

    #[test]
    fn a_picked_intention_asks_the_tool_window_of_the_files_project_for_the_dialog() {
        let host = MockHost::install().with_capabilities(&["storage", "project.read"]);
        host.set_project_root(Some("/work/app"));
        host.add_project("/work/other");
        store::set("page/active-window", &json!("tw1")).unwrap();
        let mut plugin = HolePlugin;
        let file = doc("/work/app/a.rs");
        let action = plugin.code_actions(&file, range((4, 2), (4, 9))).remove(0);
        assert!(matches!(
            plugin.resolve_code_action(&file, action.clone()),
            Err(Error::Cancelled)
        ));
        let (view, message) = host.view_messages().pop().expect("an event");
        assert_eq!(view, VIEW);
        let message: Value = serde_json::from_str(&message).unwrap();
        assert_eq!(
            (
                message["type"].as_str(),
                message["projectRoot"].as_str(),
                message["origin"].as_str()
            ),
            (Some("noteRequested"), Some("/work/app"), Some("tw1"))
        );
        assert_eq!(
            message["references"],
            json!([{ "file": "/work/app/a.rs", "firstLine": 5, "lastLine": 5 }])
        );
        assert!(host.revealed_views().is_empty(), "no window to reveal in");

        let other = doc("/work/other/b.rs");
        let action = plugin.code_actions(&other, range((0, 0), (0, 1))).remove(0);
        plugin.resolve_code_action(&other, action).unwrap_err();
        let (_, message) = host.view_messages().pop().unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&message).unwrap()["projectRoot"],
            "/work/other"
        );

        // outside every project, no tool window used yet: every tool window is asked
        store::set("page/active-window", &Value::Null).unwrap();
        let outside = doc("/lib/c.rs");
        let action = plugin
            .code_actions(&outside, range((0, 0), (0, 1)))
            .remove(0);
        plugin.resolve_code_action(&outside, action).unwrap_err();
        let (_, message) = host.view_messages().pop().unwrap();
        let message: Value = serde_json::from_str(&message).unwrap();
        assert!(message["projectRoot"].is_null() && message["origin"].is_null());

        let foreign = CodeAction {
            title: "x".into(),
            kind: None,
            preferred: false,
            edits: Vec::new(),
            data: Some("{".into()),
        };
        assert!(matches!(
            plugin.resolve_code_action(&file, foreign),
            Err(Error::Cancelled)
        ));
        assert_eq!(host.view_messages().len(), 3);
    }

    #[test]
    fn send_to_hole_asks_the_tool_window_of_the_windows_project_for_the_files() {
        let host = MockHost::install().with_capabilities(&["storage", "project.read"]);
        host.set_project_root(Some("/work/app"));
        host.add_dir("/work/app/docs");
        host.add_file("/work/app/src/main.rs", "fn main() {}");
        host.select_paths(&["/work/app/src/main.rs", "/work/app/docs"]);
        send_files(&host.invocation()).unwrap();
        let (view, message) = host.view_messages().pop().expect("an event");
        assert_eq!(view, VIEW);
        let message: Value = serde_json::from_str(&message).unwrap();
        assert_eq!(
            (message["type"].as_str(), message["projectRoot"].as_str()),
            (Some("noteRequested"), Some("/work/app"))
        );
        assert_eq!(
            message["references"],
            json!([{ "file": "/work/app/src/main.rs" }, { "file": "/work/app/docs/" }])
        );
        assert_eq!(host.revealed_views(), vec![VIEW.to_owned()]);
        assert!(host.notifications().is_empty());
    }

    #[test]
    fn send_to_hole_in_the_editor_sends_its_selection_or_its_file() {
        let host =
            MockHost::install().with_capabilities(&["storage", "project.read", "editor.read"]);
        host.set_project_root(Some("/work/app"));
        host.open_editor("/work/app/a.rs", "rust", "a\nb\nc\n", &[(1, 0, 3, 0)]);
        send_files(&host.invocation()).unwrap();
        host.open_editor("/work/app/a.rs", "rust", "a\nb\nc\n", &[(1, 1, 1, 1)]);
        send_files(&host.invocation()).unwrap();
        let references: Vec<Value> = host
            .view_messages()
            .iter()
            .map(|(_, m)| serde_json::from_str::<Value>(m).unwrap()["references"].clone())
            .collect();
        assert_eq!(
            references,
            vec![
                json!([{ "file": "/work/app/a.rs", "firstLine": 2, "lastLine": 3 }]),
                json!([{ "file": "/work/app/a.rs" }])
            ]
        );
        assert_eq!(host.revealed_views(), vec![VIEW.to_owned(); 2]);

        // without `editor.read` the file goes without lines
        let host = MockHost::install().with_capabilities(&["storage", "project.read"]);
        host.set_project_root(Some("/work/app"));
        host.open_editor("/work/app/a.rs", "rust", "a\nb\n", &[(0, 0, 1, 0)]);
        send_files(&host.invocation()).unwrap();
        let (_, message) = host.view_messages().pop().expect("an event");
        assert_eq!(
            serde_json::from_str::<Value>(&message).unwrap()["references"],
            json!([{ "file": "/work/app/a.rs" }])
        );
    }

    #[test]
    fn send_to_hole_without_a_selection_or_with_too_many_files_only_tells_the_user() {
        let host = MockHost::install().with_capabilities(&["storage", "project.read"]);
        host.set_project_root(Some("/work/app"));
        send_files(&host.invocation()).unwrap();

        let many: Vec<String> = (0..=note::REFERENCES_MAX)
            .map(|i| format!("/work/app/{i}.rs"))
            .collect();
        host.select_paths(&many.iter().map(String::as_str).collect::<Vec<_>>());
        send_files(&host.invocation()).unwrap();

        assert!(host.view_messages().is_empty());
        assert!(host.revealed_views().is_empty());
        assert_eq!(host.notifications().len(), 2);
    }
}
