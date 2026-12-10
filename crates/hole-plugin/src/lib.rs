//! The OpenIDEA Hole plugin's code: a stateless worker answering the tool window page. The page draws
//! everything and owns the sandboxes; the code runs Hole for it.

pub mod files;
pub mod folders;
pub mod forms;
pub mod host_runner;
pub mod hostfs;
pub mod notes;
pub mod protocol;
pub mod router;
pub mod sessions;
pub mod settings_files;
pub mod store;

use openidea_plugin::views::{View, ViewEvent, Viewport, Views};
use openidea_plugin::{Error, Invocation, LogLevel, Plugin, host, register_plugin};

use crate::host_runner::HostCliRunner;

/// The id of the bottom tool window (`[[contributes.views]]` in `plugin.toml`).
pub const VIEW: &str = "hole";

/// The plugin's dialogs (`[[contributes.dialogs]]` in `plugin.toml`): web pages talking to the code like
/// the tool window does.
pub const DIALOGS: [&str; 5] = [
    "new-sandbox",
    "edit-favourites",
    "network",
    "libraries",
    "send-note",
];

/// The page state *Hole: Start Favourite…* leaves for a tool window page that loads after its event
/// (`FAVOURITES_REQUEST` in the page's `protocol.ts`).
const FAVOURITES_REQUEST: &str = "favourites-request";

fn is_page(view: &str) -> bool {
    view == VIEW || DIALOGS.contains(&view)
}

/// The plugin instance. It keeps no state: the host may reclaim it after 5 idle minutes.
#[derive(Default)]
pub struct HolePlugin;

impl Plugin for HolePlugin {
    fn run_command(
        &mut self,
        id: &str,
        ctx: &Invocation,
        _arg: Option<&str>,
    ) -> Result<Option<String>, Error> {
        match id {
            "new-sandbox" => {
                // the tool window comes to the front, where the sandbox will start
                let _ = host::reveal_view(VIEW);
                store::set(&store::dialog_state(id), &serde_json::Value::Null)?;
                host::reveal_view(id)?;
            }
            "start-favourite" => show_favourites()?,
            "send-files" => notes::send_files(ctx)?,
            _ => return Err(Error::NotFound(format!("command {id}"))),
        }
        Ok(None)
    }
}

/// *Hole: Start Favourite…*: the favourites popup is the tool window page's own, so the page is asked to show
/// it. The event reaches the page of every IDE window; the one used last (`active-window`) takes it. A page the
/// command itself loads (the tool window was never shown) misses the event and reads the request it leaves.
fn show_favourites() -> Result<(), Error> {
    host::reveal_view(VIEW)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
    let key = store::page_state(FAVOURITES_REQUEST).expect("a valid page state key");
    store::set(&key, &serde_json::json!({ "at": now }))?;
    let origin = store::page_state("active-window")
        .map(|key| store::get(&key))
        .and_then(|value| value.as_str().map(str::to_owned));
    host::post_view_message(
        VIEW,
        &protocol::event("showFavourites", &protocol::ShowFavourites { origin }),
    )
}

impl Views for HolePlugin {
    fn render(
        &mut self,
        view: &str,
        _viewport: Option<Viewport>,
        _ctx: &Invocation,
    ) -> Result<View, Error> {
        if !is_page(view) {
            return Err(Error::NotFound(view.into()));
        }
        // The tool window and the dialogs are the plugin's web pages; nothing is rendered here.
        Ok(View::message(
            "The Hole tool window is shown by the plugin's page.",
        ))
    }

    fn handle(&mut self, view: &str, event: ViewEvent, _ctx: &Invocation) -> Result<(), Error> {
        if !is_page(view) {
            return Err(Error::NotFound(view.into()));
        }
        if event.closed() {
            // the state it opened with (a config may hold agent arguments) is not kept
            let _ = store::set(&store::dialog_state(view), &serde_json::Value::Null);
            // a Network or Libraries dialog that changed the settings offers a restart once it closes
            let key = store::close_offer(view);
            if let serde_json::Value::String(instance_id) = store::get(&key) {
                let _ = store::set(&key, &serde_json::Value::Null);
                let _ = host::post_view_message(
                    VIEW,
                    &protocol::event(
                        "offerRestart",
                        &serde_json::json!({ "instanceId": instance_id }),
                    ),
                );
            }
            return Ok(());
        }
        // the reply goes back to the page that asked
        if let ViewEvent::Message(text) = event
            && let Some(reply) = router::handle_message(HostCliRunner::for_call, &text)
            && let Err(e) = host::post_view_message(view, &reply)
        {
            host::log(
                LogLevel::Warn,
                &format!("Could not answer the Hole tool window: {e}"),
            );
        }
        Ok(())
    }
}

register_plugin!(HolePlugin, views, providers);

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::mock::MockHost;

    #[test]
    fn answers_requests_of_the_page_and_ignores_other_messages() {
        let host = MockHost::install().with_capabilities(&["process:hole"]);
        let mut plugin = HolePlugin;
        let request = r#"{"hole": 1, "kind": "request", "id": "1", "type": "probe"}"#;
        plugin
            .handle(VIEW, ViewEvent::Message(request.into()), &host.invocation())
            .unwrap();
        let (view, reply) = host.view_messages().pop().expect("a reply");
        assert_eq!(view, VIEW);
        let reply: serde_json::Value = serde_json::from_str(&reply).unwrap();
        assert_eq!(
            (reply["id"].as_str(), reply["ok"].as_bool()),
            (Some("1"), Some(true))
        );
        // the mock host's `hole` prints no version: Hole runs, its version is unknown
        assert_eq!(reply["capability"]["status"], "unavailable");
        assert_eq!(
            host.process_runs().len(),
            0,
            "programs run through `start`, never `run`"
        );

        plugin
            .handle(VIEW, ViewEvent::Message("{}".into()), &host.invocation())
            .unwrap();
        assert_eq!(
            host.view_messages().len(),
            1,
            "no reply to a message that is not a request"
        );
    }

    #[test]
    fn a_closed_dialog_forgets_its_state_and_offers_the_restart_once() {
        let host = MockHost::install().with_capabilities(&["storage"]);
        let mut plugin = HolePlugin;
        let send = |plugin: &mut HolePlugin, view: &str, request: &str| {
            plugin
                .handle(view, ViewEvent::Message(request.into()), &host.invocation())
                .unwrap();
        };
        send(
            &mut plugin,
            VIEW,
            r#"{"hole": 1, "kind": "request", "id": "1", "type": "openDialog", "dialog": "network", "state": {"instanceId": "r8tq2c"}}"#,
        );
        send(
            &mut plugin,
            "network",
            r#"{"hole": 1, "kind": "request", "id": "2", "type": "offerRestartOnClose", "dialog": "network", "instanceId": "r8tq2c"}"#,
        );
        let closed = || ViewEvent::Other {
            kind: "closed".into(),
            data: "{}".into(),
        };
        plugin
            .handle("network", closed(), &host.invocation())
            .unwrap();
        let (view, event) = host.view_messages().pop().unwrap();
        assert_eq!(view, VIEW);
        assert!(
            event.contains("\"offerRestart\"") && event.contains("r8tq2c"),
            "{event}"
        );
        assert!(host.storage().is_empty(), "{:?}", host.storage());
        let before = host.view_messages().len();
        plugin
            .handle("network", closed(), &host.invocation())
            .unwrap();
        assert_eq!(host.view_messages().len(), before, "offered once");

        // an offer an earlier opening left behind is dropped by the next opening
        send(
            &mut plugin,
            "network",
            r#"{"hole": 1, "kind": "request", "id": "3", "type": "offerRestartOnClose", "dialog": "network", "instanceId": "r8tq2c"}"#,
        );
        send(
            &mut plugin,
            VIEW,
            r#"{"hole": 1, "kind": "request", "id": "4", "type": "openDialog", "dialog": "network", "state": {"instanceId": "k3m9xz"}}"#,
        );
        let before = host.view_messages().len();
        plugin
            .handle("network", closed(), &host.invocation())
            .unwrap();
        assert_eq!(host.view_messages().len(), before);
    }

    #[test]
    fn a_closed_send_note_dialog_forgets_the_selection() {
        let host = MockHost::install().with_capabilities(&["storage"]);
        let mut plugin = HolePlugin;
        let open = r#"{"hole": 1, "kind": "request", "id": "1", "type": "openDialog", "dialog": "send-note", "state": {"origin": "tw1"}}"#;
        plugin
            .handle(VIEW, ViewEvent::Message(open.into()), &host.invocation())
            .unwrap();
        assert_eq!(host.revealed_views(), vec!["send-note".to_owned()]);
        assert!(!store::get(&store::dialog_state("send-note")).is_null());
        let closed = ViewEvent::Other {
            kind: "closed".into(),
            data: "{}".into(),
        };
        plugin
            .handle("send-note", closed, &host.invocation())
            .unwrap();
        assert!(host.storage().is_empty(), "{:?}", host.storage());
    }

    #[test]
    fn start_favourite_asks_the_tool_window_used_last_for_its_popup() {
        let host = MockHost::install().with_capabilities(&["storage"]);
        let mut plugin = HolePlugin;
        store::set("page/active-window", &serde_json::json!("tw2")).unwrap();
        plugin
            .run_command("start-favourite", &host.invocation(), None)
            .unwrap();
        let (view, event) = host.view_messages().pop().expect("an event");
        assert_eq!(view, VIEW);
        let event: serde_json::Value = serde_json::from_str(&event).unwrap();
        assert_eq!(
            (event["type"].as_str(), event["origin"].as_str()),
            (Some("showFavourites"), Some("tw2"))
        );
        // for a page that loads after the event
        assert!(
            store::get("page/favourites-request")["at"]
                .as_u64()
                .unwrap()
                > 0
        );
    }

    #[test]
    fn refuses_unknown_views_and_commands() {
        let host = MockHost::install();
        let mut plugin = HolePlugin;
        assert!(plugin.render(VIEW, None, &host.invocation()).is_ok());
        assert!(matches!(
            plugin.render("other", None, &host.invocation()),
            Err(Error::NotFound(_))
        ));
        assert!(matches!(
            plugin.run_command("x", &host.invocation(), None),
            Err(Error::NotFound(_))
        ));
    }
}
