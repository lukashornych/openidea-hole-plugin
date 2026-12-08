//! The OpenIDEA Hole plugin's code: a stateless worker answering the tool window page. The page draws
//! everything and owns the sandboxes; the code runs Hole for it.

pub mod host_runner;
pub mod protocol;
pub mod router;

use openidea_plugin::views::{View, ViewEvent, Viewport, Views};
use openidea_plugin::{Error, Invocation, LogLevel, Plugin, host, register_plugin};

use crate::host_runner::{CALL_BUDGET, HostCliRunner};

/// The id of the bottom tool window (`[[contributes.views]]` in `plugin.toml`).
pub const VIEW: &str = "hole";

/// The plugin instance. It keeps no state: the host may reclaim it after 5 idle minutes.
#[derive(Default)]
pub struct HolePlugin;

impl Plugin for HolePlugin {
    fn run_command(
        &mut self,
        id: &str,
        _ctx: &Invocation,
        _arg: Option<&str>,
    ) -> Result<Option<String>, Error> {
        Err(Error::NotFound(format!("command {id}")))
    }
}

impl Views for HolePlugin {
    fn render(
        &mut self,
        view: &str,
        _viewport: Option<Viewport>,
        _ctx: &Invocation,
    ) -> Result<View, Error> {
        if view != VIEW {
            return Err(Error::NotFound(view.into()));
        }
        // The tool window is the plugin's web page; nothing is rendered here.
        Ok(View::message(
            "The Hole tool window is shown by the plugin's page.",
        ))
    }

    fn handle(&mut self, view: &str, event: ViewEvent, _ctx: &Invocation) -> Result<(), Error> {
        if view != VIEW {
            return Err(Error::NotFound(view.into()));
        }
        if let ViewEvent::Message(text) = event {
            let runner = HostCliRunner::for_call(CALL_BUDGET);
            if let Some(reply) = router::handle_message(&runner, &text)
                && let Err(e) = host::post_view_message(VIEW, &reply)
            {
                host::log(
                    LogLevel::Warn,
                    &format!("Could not answer the Hole tool window: {e}"),
                );
            }
        }
        Ok(())
    }
}

register_plugin!(HolePlugin, views);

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
