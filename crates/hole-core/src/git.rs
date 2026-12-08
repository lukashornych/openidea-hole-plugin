//! The git worktrees of a project, through `git worktree list --porcelain`.

use std::time::Duration;

use serde::Serialize;

use crate::GIT_PROGRAM;
use crate::cli::{CliError, CliRunner};
use crate::paths::{component_count, is_within};

/// One entry of `git worktree list --porcelain`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Worktree {
    /// Absolute path of the worktree.
    pub path: String,
    /// The commit the worktree is at, `None` for a bare repository.
    pub head: Option<String>,
    /// Short branch name (without `refs/heads/`), `None` when detached or bare.
    pub branch: Option<String>,
    /// The main repository is bare.
    pub bare: bool,
    pub detached: bool,
    pub locked: bool,
    /// git considers the worktree prunable (its directory is gone).
    pub prunable: bool,
}

/// `git worktree list` is local and fast.
pub const TIMEOUT: Duration = Duration::from_secs(10);

const BRANCH_PREFIX: &str = "refs/heads/";

/// The worktrees of the repository containing `directory`. Prunable worktrees are left out, because their
/// directory no longer exists.
///
/// Fails when git cannot be run, the directory is not in a git repository, or git fails.
pub fn list(
    runner: &(impl CliRunner + ?Sized),
    directory: &str,
) -> Result<Vec<Worktree>, CliError> {
    let args: Vec<String> = ["-C", directory, "worktree", "list", "--porcelain"]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    let result = runner.run(GIT_PROGRAM, &args, TIMEOUT)?;
    if !result.is_success() {
        return Err(CliError::failed(&result, "`git worktree list` failed"));
    }
    Ok(parse(&result.stdout)
        .into_iter()
        .filter(|w| !w.prunable)
        .collect())
}

/// Whether `directory` lies in a linked worktree: the innermost worktree containing it is not the first
/// one, which git always lists as the main worktree. A directory in none of them counts as the main one.
///
/// git prints physical paths; `directory` must be one too (the component cannot resolve symlinks, such as
/// macOS' `/tmp`).
pub fn is_linked(worktrees: &[Worktree], directory: &str) -> bool {
    let mut containing = None;
    let mut depth = 0;
    for (i, worktree) in worktrees.iter().enumerate() {
        let components = component_count(&worktree.path);
        // innermost wins: a linked worktree may be nested inside the main checkout
        if is_within(directory, &worktree.path) && (containing.is_none() || components > depth) {
            containing = Some(i);
            depth = components;
        }
    }
    containing.is_some_and(|i| i > 0)
}

/// The git checkout a project directory lies in, as the sandbox header labels it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Checkout {
    /// Not a git repository, git failed or may not run.
    None,
    /// The main worktree of the IDE project's repository.
    Main,
    /// A linked worktree of the IDE project's repository.
    Worktree,
    /// The main worktree of another repository.
    External,
    /// A linked worktree of another repository.
    ExternalWorktree,
}

/// Decides the checkout of `directory` from the worktrees of its repository and those of the IDE project
/// root's repository (both as git lists them, physical paths). The repository is the IDE project's when both
/// lists name the same main worktree, so a project opened through a symlink still counts as its own.
pub fn checkout(
    worktrees: &[Worktree],
    directory: &str,
    project_worktrees: &[Worktree],
) -> Checkout {
    let Some(main) = worktrees.first() else {
        return Checkout::None;
    };
    let linked = is_linked(worktrees, directory);
    let own = project_worktrees
        .first()
        .is_some_and(|w| w.path == main.path);
    match (own, linked) {
        (true, false) => Checkout::Main,
        (true, true) => Checkout::Worktree,
        (false, false) => Checkout::External,
        (false, true) => Checkout::ExternalWorktree,
    }
}

/// Parses the porcelain format: records separated by blank lines, each starting with `worktree <path>`,
/// followed by `HEAD <sha>`, `branch <ref>`, `bare`, `detached`, `locked [reason]` and
/// `prunable [reason]` lines. Unknown lines are ignored.
pub fn parse(porcelain: &str) -> Vec<Worktree> {
    let mut worktrees = Vec::new();
    let mut current: Option<Worktree> = None;
    for raw in porcelain.lines() {
        let line = raw.trim_end();
        if line.is_empty() {
            worktrees.extend(current.take());
            continue;
        }
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        if key == "worktree" {
            worktrees.extend(current.take());
            current = Some(Worktree {
                path: value.to_owned(),
                ..Worktree::default()
            });
            continue;
        }
        let Some(worktree) = current.as_mut() else {
            continue;
        };
        match key {
            "HEAD" => worktree.head = Some(value.to_owned()),
            "branch" => {
                worktree.branch = Some(
                    value
                        .strip_prefix(BRANCH_PREFIX)
                        .unwrap_or(value)
                        .to_owned(),
                );
            }
            "bare" => worktree.bare = true,
            "detached" => worktree.detached = true,
            "locked" => worktree.locked = true,
            "prunable" => worktree.prunable = true,
            // newer git versions may add attributes
            _ => {}
        }
    }
    worktrees.extend(current);
    worktrees
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{StdCliRunner, TempDir};

    #[test]
    fn parses_porcelain_output() {
        let worktrees = parse(
            "worktree /work/app\n\
             HEAD 1234567890abcdef1234567890abcdef12345678\n\
             branch refs/heads/main\n\
             \n\
             worktree /work/app-worktrees/fix entity index\n\
             HEAD abcdefabcdefabcdefabcdefabcdefabcdefabcd\n\
             branch refs/heads/fix/entity-index\n\
             locked reason why\n\
             \n\
             worktree /work/app-worktrees/detached\n\
             HEAD 0000000000000000000000000000000000000000\n\
             detached\n\
             \n\
             worktree /work/gone\n\
             HEAD 1111111111111111111111111111111111111111\n\
             branch refs/heads/gone\n\
             prunable gitdir file points to non-existent location\n\
             future-attribute value\n",
        );
        assert_eq!(worktrees.len(), 4);
        assert_eq!(
            worktrees[0],
            Worktree {
                path: "/work/app".into(),
                head: Some("1234567890abcdef1234567890abcdef12345678".into()),
                branch: Some("main".into()),
                ..Worktree::default()
            }
        );
        assert_eq!(worktrees[1].path, "/work/app-worktrees/fix entity index");
        assert_eq!(worktrees[1].branch.as_deref(), Some("fix/entity-index"));
        assert!(worktrees[1].locked);
        assert!(worktrees[2].detached);
        assert_eq!(worktrees[2].branch, None);
        assert!(worktrees[3].prunable);
    }

    #[test]
    fn parses_a_bare_repository_and_a_missing_trailing_blank_line() {
        let worktrees =
            parse("worktree /repo.git\nbare\n\nworktree /wt\r\nHEAD abc\nbranch refs/heads/x");
        assert_eq!(worktrees.len(), 2);
        assert!(worktrees[0].bare);
        assert_eq!(worktrees[0].head, None);
        assert_eq!(worktrees[1].branch.as_deref(), Some("x"));
        assert!(parse("").is_empty());
    }

    #[test]
    fn linked_is_decided_by_the_innermost_containing_worktree() {
        let worktrees = parse(
            "worktree /work/app\nHEAD abc\n\nworktree /work/app-worktrees/fix\nHEAD def\n\n\
             worktree /work/app/.worktrees/nested\nHEAD 123\n",
        );
        assert!(!is_linked(&worktrees, "/work/app"));
        assert!(
            !is_linked(&worktrees, "/work/app/module"),
            "a subdirectory of the main worktree"
        );
        assert!(is_linked(&worktrees, "/work/app-worktrees/fix"));
        assert!(
            is_linked(&worktrees, "/work/app/.worktrees/nested/module"),
            "nested in the main checkout"
        );
        assert!(
            !is_linked(&worktrees, "/work/app-worktrees"),
            "contained in none of them"
        );
        assert!(!is_linked(&[], "/work/app"));
    }

    #[test]
    fn checkout_tells_the_ide_projects_repository_from_others() {
        let app = parse("worktree /work/app\nHEAD a\n\nworktree /work/app-worktrees/fix\nHEAD b\n");
        let other = parse("worktree /work/other\nHEAD c\n");
        assert_eq!(checkout(&app, "/work/app", &app), Checkout::Main);
        assert_eq!(checkout(&app, "/work/app/module", &app), Checkout::Main);
        assert_eq!(
            checkout(&app, "/work/app-worktrees/fix", &app),
            Checkout::Worktree
        );
        assert_eq!(checkout(&app, "/work/app", &other), Checkout::External);
        assert_eq!(
            checkout(&app, "/work/app-worktrees/fix", &other),
            Checkout::ExternalWorktree
        );
        assert_eq!(
            checkout(&app, "/work/app", &[]),
            Checkout::External,
            "the IDE project outside git"
        );
        assert_eq!(checkout(&[], "/work/app", &app), Checkout::None);
    }

    fn git_runner() -> StdCliRunner {
        // no git configuration of the developer's machine influences the test
        let mut runner = StdCliRunner::with_path();
        runner
            .environment
            .insert("GIT_CONFIG_NOSYSTEM".into(), "1".into());
        runner
            .environment
            .insert("HOME".into(), "/nonexistent".into());
        runner
    }

    fn git(directory: &str, args: &[&str]) {
        let mut all = vec!["-C".to_owned(), directory.to_owned()];
        all.extend(args.iter().map(|a| (*a).to_owned()));
        let result = git_runner()
            .run("git", &all, Duration::from_secs(30))
            .unwrap();
        assert_eq!(result.exit_code, 0, "{}", result.stderr);
    }

    #[test]
    fn lists_real_worktrees() {
        let temp = TempDir::new();
        let repo = temp.dir("repo with space").display().to_string();
        git(&repo, &["init", "-q", "-b", "main"]);
        temp.file("repo with space/README", "x");
        git(&repo, &["add", "README"]);
        git(
            &repo,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.com",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-q",
                "-m",
                "init",
            ],
        );
        let worktree = format!("{}/wt-feature", temp.path().display());
        git(
            &repo,
            &["worktree", "add", "-q", "-b", "feature", &worktree],
        );

        let worktrees = list(&git_runner(), &repo).unwrap();
        assert_eq!(worktrees.len(), 2);
        assert_eq!(worktrees[0].path, repo);
        assert_eq!(worktrees[0].branch.as_deref(), Some("main"));
        assert_eq!(worktrees[1].path, worktree);
        assert_eq!(worktrees[1].branch.as_deref(), Some("feature"));
        assert!(worktrees[1].head.is_some());
        assert!(!is_linked(&worktrees, &repo));
        assert!(is_linked(&worktrees, &worktree));

        // a removed worktree directory makes the entry prunable; it is not suggested
        std::fs::remove_dir_all(&worktree).unwrap();
        let after = list(&git_runner(), &repo).unwrap();
        assert_eq!(after.len(), 1);
    }

    #[test]
    fn not_a_repository() {
        let temp = TempDir::new();
        let plain = temp.dir("plain").display().to_string();
        assert!(list(&git_runner(), &plain).unwrap_err().exit_code.is_some());
    }
}
