//! The OpenIDEA Hole plugin's code: a stateless worker answering the tool window page. For now it
//! only registers the plugin; the page draws everything.

use openidea_plugin::views::{View, ViewEvent, Viewport, Views};
use openidea_plugin::{Error, Invocation, Plugin, register_plugin};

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

    fn handle(&mut self, view: &str, _event: ViewEvent, _ctx: &Invocation) -> Result<(), Error> {
        if view != VIEW {
            return Err(Error::NotFound(view.into()));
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
    fn ignores_messages_and_refuses_unknown_views_and_commands() {
        let host = MockHost::install();
        let mut plugin = HolePlugin;
        assert!(plugin.render(VIEW, None, &host.invocation()).is_ok());
        assert!(
            plugin
                .handle(VIEW, ViewEvent::Message("{}".into()), &host.invocation())
                .is_ok()
        );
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
