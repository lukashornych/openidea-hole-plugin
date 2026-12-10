//! Hole logic of the OpenIDEA Hole plugin: the model, the Hole CLI clients and parsers, the command
//! builder and the rest of what does not need the OpenIDEA host. Pure Rust, tested natively.
//!
//! The crate is compiled into the WebAssembly component, which has no file system, no environment and
//! no processes of its own: everything here takes what it needs as parameters (document contents, the
//! home directory, a [`cli::CliRunner`]) and never touches the machine itself.

pub mod agent;
pub mod cli;
pub mod environment;
pub mod git;
pub mod hole;
mod json;
pub mod model;
pub mod note;
pub mod paths;

#[cfg(all(any(test, feature = "testing"), not(target_arch = "wasm32")))]
pub mod testing;

/// The name of the Hole executable the plugin runs; the host resolves it on the login-shell `PATH`.
pub const HOLE_PROGRAM: &str = "hole";

/// The name of the git executable the plugin runs.
pub const GIT_PROGRAM: &str = "git";
