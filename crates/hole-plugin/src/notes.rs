//! The intention *Hole: Send Selection to Sandbox…*, offered for every non-empty selection. Code actions are asked
//! for on every caret move in every editor, with the whole document, and a call past 500 ms ends the instance and
//! with it every sandbox: the offer makes no host call and never reads the document's text.
//!
//! A picked action resolves without a window the plugin could name or reveal a view in: the tool window of the
//! file's project is asked by an event to open the dialog (it knows its sandboxes), and the action itself is
//! cancelled (silent in the editor).

use hole_core::note;
use openidea_plugin::providers::{CodeAction, Document, Providers};
use openidea_plugin::{Error, LogLevel, Range, host};

use crate::protocol::{NoteReference, NoteRequested, event};
use crate::{HolePlugin, VIEW, store};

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
            first_line,
            last_line,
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
        let origin = store::page_state("active-window")
            .map(|key| store::get(&key))
            .and_then(|value| value.as_str().map(str::to_owned));
        // the window's project is the only trace of the editor's window a provider call has
        let project_root =
            host::project_of(&reference.file).and_then(|project| project.root().ok());
        let requested = NoteRequested {
            project_root,
            origin,
            reference,
        };
        if let Err(e) = host::post_view_message(VIEW, &event("noteRequested", &requested)) {
            host::log(
                LogLevel::Warn,
                &format!("Could not ask the Hole tool window for the Send to Agent dialog: {e}"),
            );
        }
        Err(Error::Cancelled)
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
            message["reference"],
            json!({ "file": "/work/app/a.rs", "firstLine": 5, "lastLine": 5 })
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
}
