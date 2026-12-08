//! Hole logic of the OpenIDEA Hole plugin: the model, the Hole CLI clients and parsers, the command
//! builder and the rest of what does not need the OpenIDEA host. Pure Rust, tested natively.

/// The name of the Hole executable the plugin runs; the host resolves it on the login-shell `PATH`.
pub const HOLE_PROGRAM: &str = "hole";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_the_hole_executable_by_name() {
        assert_eq!(HOLE_PROGRAM, "hole");
    }
}
