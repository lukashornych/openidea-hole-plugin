//! `hole version`: the version gate of the plugin.

use std::fmt;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::{Hole, command};
use crate::cli::{CliErrorKind, CliRunner};

/// The version `hole version` reports.
///
/// Hole prints `hole ` followed by its build identity (`version.Display()` in Hole):
/// - a release: `hole 2.6.0`,
/// - a `go install` build: `hole 2.6.0 (go install)`, or a pseudo-version such as
///   `hole 2.6.1-0.20261020101010-abcdef123456 (go install)` for an install from a branch,
/// - a development build from a checkout: `hole development`, optionally with the revision, e.g.
///   `hole development (abc1234)` or `hole development (abc1234, dirty)`.
///
/// Any parenthesised annotation after the version is accepted, so a future build annotation does not
/// make a release unrecognisable. Only `major.minor.patch` is compared; a pre-release or pseudo-version
/// suffix is ignored, the way Hole's own `version.GreaterThan` ignores it. A development build has no
/// comparable number; it counts as new enough, because it is built from current sources by someone
/// working on Hole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HoleVersion {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
    /// A development build without a version number (the numbers are 0).
    pub development: bool,
}

/// Hole's `version.DevelopmentVersion` constant.
const DEVELOPMENT: &str = "development";

impl HoleVersion {
    /// The first Hole release with `--instance-id`, `list --json`, `list --no-gc`, `settings get` and
    /// `modify`.
    pub const MINIMUM: Self = Self::release(2, 6, 0);
    /// The first Hole release with `hole settings resolve`.
    pub const RESOLVE: Self = Self::release(2, 8, 0);

    pub const fn release(major: u32, minor: u32, patch: u32) -> Self {
        Self {
            major,
            minor,
            patch,
            development: false,
        }
    }

    /// Parses the stdout of `hole version`; the first non-blank line counts. `None` when the output has
    /// none of the known shapes.
    pub fn parse(output: &str) -> Option<Self> {
        let line = output.lines().map(str::trim).find(|l| !l.is_empty())?;
        let rest = line.strip_prefix("hole")?;
        let rest = rest
            .strip_prefix(|c: char| c.is_ascii_whitespace())?
            .trim_start_matches(|c: char| c.is_ascii_whitespace());
        if let Some(after) = rest.strip_prefix(DEVELOPMENT) {
            return annotation_only(after).then_some(Self {
                major: 0,
                minor: 0,
                patch: 0,
                development: true,
            });
        }
        let rest = rest.strip_prefix('v').unwrap_or(rest);
        let (major, rest) = number(rest)?;
        let (minor, rest) = number(rest.strip_prefix('.')?)?;
        let (patch, rest) = number(rest.strip_prefix('.')?)?;
        let rest = match rest.strip_prefix(['-', '+']) {
            Some(suffix) => suffix.trim_start_matches(|c: char| {
                c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '-')
            }),
            None => rest,
        };
        annotation_only(rest).then_some(Self::release(major, minor, patch))
    }

    /// Whether this Hole has everything the plugin needs: a development build or at least
    /// [`MINIMUM`](Self::MINIMUM).
    pub fn is_at_least_minimum(&self) -> bool {
        self.is_at_least(Self::MINIMUM)
    }

    /// Whether this Hole has `hole settings resolve`: a development build or at least
    /// [`RESOLVE`](Self::RESOLVE). A development build older than the command then fails the call with
    /// Hole's own message.
    pub fn supports_resolve(&self) -> bool {
        self.is_at_least(Self::RESOLVE)
    }

    fn is_at_least(&self, required: Self) -> bool {
        self.development
            || (self.major, self.minor, self.patch)
                >= (required.major, required.minor, required.patch)
    }
}

/// A run of digits at the start, and the rest. `None` without digits or for a number too large for a
/// version component.
fn number(text: &str) -> Option<(u32, &str)> {
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    let value = text[..end].parse::<i32>().ok()?;
    Some((u32::try_from(value).ok()?, &text[end..]))
}

/// Whether the rest of the line is empty or one ` (…)` annotation, as in `hole 2.6.0 (go install)`.
fn annotation_only(rest: &str) -> bool {
    if rest.trim().is_empty() {
        return true;
    }
    let Some(inner) = rest
        .strip_prefix(|c: char| c.is_ascii_whitespace())
        .map(|r| r.trim_start_matches(|c: char| c.is_ascii_whitespace()))
        .and_then(|r| r.strip_prefix('('))
    else {
        return false;
    };
    match inner.find(')') {
        Some(end) => inner[end + 1..].trim().is_empty(),
        None => false,
    }
}

impl fmt::Display for HoleVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.development {
            f.write_str(DEVELOPMENT)
        } else {
            write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
        }
    }
}

impl Serialize for HoleVersion {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

/// Whether the plugin can work with the Hole it found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CapabilityStatus {
    /// Hole is 2.6.0 or newer (or a development build): it has everything the plugin needs.
    Supported,
    /// Hole was found but is older than 2.6.0; the user must run `hole update`.
    Unsupported,
    /// Hole ran, but `hole version` failed or printed something unrecognisable. Starting stays
    /// possible: Hole then shows its own error in the tab.
    Unavailable,
    /// Hole could not be run at all: it is not installed, or the plugin may not run it.
    NotFound,
}

/// The result of probing Hole with `hole version`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HoleCapability {
    pub status: CapabilityStatus,
    /// The reason for the user, empty for [`CapabilityStatus::Supported`].
    pub message: String,
    /// The version Hole reported, `None` when the probe could not tell.
    pub version: Option<HoleVersion>,
}

/// The notice for a Hole that is too old.
pub const UPDATE_NOTICE: &str = "This plugin needs Hole 2.6.0 or newer. Run `hole update`.";

impl HoleCapability {
    pub fn new(status: CapabilityStatus, message: &str, version: Option<HoleVersion>) -> Self {
        Self {
            status,
            message: message.to_owned(),
            version,
        }
    }

    /// Whether the probe confirmed that Hole is new enough. To gate starts use
    /// [`can_start`](Self::can_start).
    pub fn is_supported(&self) -> bool {
        self.status == CapabilityStatus::Supported
    }

    /// Whether the plugin may call `hole settings resolve`: Hole is supported with a version that has
    /// the command. Every consumer of `resolve` falls back to the behaviour without it otherwise.
    pub fn supports_resolve(&self) -> bool {
        self.is_supported() && self.version.is_some_and(|v| v.supports_resolve())
    }

    /// Whether sandboxes may be started: Hole is supported, or it runs but its version could not be
    /// determined — Hole then prints its own error in the tab, which tells the user more than the plugin
    /// could. A Hole that is too old or cannot be run blocks starts.
    pub fn can_start(&self) -> bool {
        matches!(
            self.status,
            CapabilityStatus::Supported | CapabilityStatus::Unavailable
        )
    }
}

impl<R: CliRunner + ?Sized> Hole<'_, R> {
    /// `hole version` answers at once; the budget only guards against a hang.
    pub const VERSION_TIMEOUT: Duration = Duration::from_secs(10);

    /// Probes Hole with `hole version`. Never fails: every problem is a status with a message. The
    /// component is stateless, so there is no cache: callers probe before each start.
    pub fn probe(&self) -> HoleCapability {
        let result = match self.run(command::version(), Self::VERSION_TIMEOUT) {
            Ok(result) => result,
            Err(e) if e.kind == CliErrorKind::NotRunnable => {
                return HoleCapability::new(
                    CapabilityStatus::NotFound,
                    &format!(
                        "Hole could not be run: {}. Install Hole 2.6.0 or newer and allow the plugin \
                         to run it (Settings › Plugins › Hole).",
                        e.message
                    ),
                    None,
                );
            }
            Err(e) => {
                return HoleCapability::new(
                    CapabilityStatus::Unavailable,
                    &format!("`hole version` failed: {e}"),
                    None,
                );
            }
        };
        if !result.is_success() {
            let line = result.first_stderr_line();
            return HoleCapability::new(
                CapabilityStatus::Unavailable,
                &format!(
                    "`hole version` failed with exit code {}{}",
                    result.exit_code,
                    if line.is_empty() {
                        ".".to_owned()
                    } else {
                        format!(": {line}")
                    }
                ),
                None,
            );
        }
        match HoleVersion::parse(&result.stdout) {
            None => HoleCapability::new(
                CapabilityStatus::Unavailable,
                "The version of Hole could not be recognized.",
                None,
            ),
            Some(version) if !version.is_at_least_minimum() => {
                HoleCapability::new(CapabilityStatus::Unsupported, UPDATE_NOTICE, Some(version))
            }
            Some(version) => HoleCapability::new(CapabilityStatus::Supported, "", Some(version)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeHole;

    fn assert_version(output: &str, version: &str, supported: bool) {
        let parsed = HoleVersion::parse(output).unwrap_or_else(|| panic!("{output}"));
        assert_eq!(parsed.to_string(), version, "{output}");
        assert!(!parsed.development, "{output}");
        assert_eq!(parsed.is_at_least_minimum(), supported, "{output}");
    }

    #[test]
    fn release_and_go_install_builds() {
        assert_version("hole 2.6.0", "2.6.0", true);
        assert_version("hole 2.6.0\n", "2.6.0", true);
        assert_version("\n  hole 2.6.0  \n", "2.6.0", true);
        assert_version("hole 2.6.0 (go install)", "2.6.0", true);
        assert_version(
            "hole 2.6.1-0.20261020101010-abcdef123456 (go install)",
            "2.6.1",
            true,
        );
        assert_version("hole 2.7.0", "2.7.0", true);
        assert_version("hole 3.0.0", "3.0.0", true);
        assert_version("hole 10.0.0", "10.0.0", true);
        assert_version("hole v2.6.0", "2.6.0", true);
        assert_version("hole 2.6.0-rc1", "2.6.0", true);
        assert_version("hole 2.5.9", "2.5.9", false);
        assert_version("hole 2.3.0", "2.3.0", false);
        assert_version("hole 1.9.9", "1.9.9", false);
        assert_version("hole 2.5.10 (go install)", "2.5.10", false);
        assert_version("hole 2.8.0 (homebrew)", "2.8.0", true);
    }

    #[test]
    fn development_builds_are_supported() {
        for output in [
            "hole development",
            "hole development (abc1234)",
            "hole development (abc1234, dirty)",
        ] {
            let version = HoleVersion::parse(output).unwrap();
            assert!(version.development, "{output}");
            assert!(version.is_at_least_minimum());
            assert_eq!(version.to_string(), "development");
        }
    }

    #[test]
    fn unparsable_output_gives_nothing() {
        for output in [
            "",
            "  \n",
            "garbage",
            "hole",
            "hole 2.6",
            "hole two",
            "Usage: hole {command}",
            "hole 2.6.0 extra",
            "hole 99999999999.0.0",
            "hole 2.6.0 (go install) x",
            "hole 2.6.0 (unclosed",
            "hole2.6.0",
            "hole developmentx",
            "hole\u{a0}2.6.0",
        ] {
            assert_eq!(HoleVersion::parse(output), None, "{output:?}");
        }
    }

    #[test]
    fn resolve_needs_two_eight_or_a_development_build() {
        let supports = |output: &str| HoleVersion::parse(output).unwrap().supports_resolve();
        assert!(!supports("hole 2.6.0"));
        assert!(!supports("hole 2.7.9"));
        assert!(!supports("hole 2.7.10 (go install)"));
        assert!(supports("hole 2.8.0"));
        assert!(supports("hole 2.8.1-rc1"));
        assert!(supports("hole 2.10.0"));
        assert!(supports("hole 3.0.0"));
        assert!(supports("hole development (abc1234)"));
        assert_eq!(HoleVersion::MINIMUM.to_string(), "2.6.0");
    }

    #[test]
    fn capability_supports_resolve_only_when_supported_with_a_known_version() {
        use CapabilityStatus::*;
        let recent = Some(HoleVersion::RESOLVE);
        let old = Some(HoleVersion::MINIMUM);
        assert!(HoleCapability::new(Supported, "", recent).supports_resolve());
        assert!(!HoleCapability::new(Supported, "", old).supports_resolve());
        assert!(!HoleCapability::new(Supported, "", None).supports_resolve());
        assert!(!HoleCapability::new(Unavailable, "", None).supports_resolve());
        assert!(!HoleCapability::new(NotFound, "", None).supports_resolve());
        assert!(!HoleCapability::new(Unsupported, "", recent).supports_resolve());
        assert!(HoleCapability::new(Unavailable, "", None).can_start());
        assert!(!HoleCapability::new(Unsupported, "", old).can_start());
        assert!(!HoleCapability::new(NotFound, "", None).can_start());
    }

    #[test]
    fn probe_against_the_fake_hole() {
        let hole = FakeHole::install();
        let probe = |hole: &FakeHole| Hole::new(&hole.runner()).probe();

        let supported = probe(&hole);
        assert_eq!(supported.status, CapabilityStatus::Supported);
        assert_eq!(supported.version, Some(HoleVersion::MINIMUM));
        assert!(!supported.supports_resolve());
        assert_eq!(hole.calls(), vec!["version"]);

        hole.set_env("FAKE_HOLE_VERSION", "hole 2.8.0 (go install)");
        assert!(probe(&hole).supports_resolve());

        hole.set_env("FAKE_HOLE_VERSION", "hole development (abc1234)");
        assert!(probe(&hole).version.unwrap().development);

        hole.remove_env("FAKE_HOLE_VERSION");
        hole.set_env("FAKE_HOLE_MODE", "old");
        let old = probe(&hole);
        assert_eq!(old.status, CapabilityStatus::Unsupported);
        assert_eq!(old.message, UPDATE_NOTICE);
        assert_eq!(old.version.unwrap().to_string(), "2.5.0");

        hole.remove_env("FAKE_HOLE_MODE");
        hole.set_env("FAKE_HOLE_VERSION", "hole two");
        assert_eq!(probe(&hole).status, CapabilityStatus::Unavailable);

        hole.set_env("FAKE_HOLE_VERSION_EXIT", "3");
        let failed = probe(&hole);
        assert_eq!(failed.status, CapabilityStatus::Unavailable);
        assert!(failed.message.contains("exit code 3"), "{}", failed.message);

        let missing = Hole::new(&hole.runner_for("/nonexistent/hole")).probe();
        assert_eq!(missing.status, CapabilityStatus::NotFound);
        assert!(!missing.can_start());
    }

    #[test]
    fn version_serialises_as_text() {
        let capability =
            HoleCapability::new(CapabilityStatus::Supported, "", Some(HoleVersion::RESOLVE));
        assert_eq!(
            serde_json::to_string(&capability).unwrap(),
            r#"{"status":"supported","message":"","version":"2.8.0"}"#
        );
    }
}
