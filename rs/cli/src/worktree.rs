//! `--worktree`: runs a tool in its own git worktree of the current repository.

use crate::commands::mcp::on_path;
use crate::ui::{confirm, interactive};
use anyhow::{Context, Result, bail};
use console::style;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;
use uuid::Uuid;

/// The repository that holds the current folder.
#[derive(Debug)]
pub struct Repo {
    /// The root of the working tree that holds the current folder.
    top: PathBuf,
    /// The root of the main working tree. New worktrees go under it.
    main: PathBuf,
    /// The `.git` folder that all worktrees share.
    common: PathBuf,
    /// The current folder, relative to `top`.
    inside: PathBuf,
}

/// A worktree that `arc` made, or found, for one run.
#[derive(Debug)]
pub struct Worktree {
    repo: Repo,
    dir: PathBuf,
    branch: String,
    base: String,
    /// The worktree existed before this run. It is never removed.
    reused: bool,
    /// `finish` ran, so dropping the value does nothing.
    settled: bool,
}

/// What a new worktree needs.
#[derive(Debug)]
pub struct Options<'a> {
    pub name: Option<&'a str>,
    pub tool: &'a str,
    /// The branch or commit to start from. The default is `HEAD`.
    pub base: Option<&'a str>,
}

/// A worktree that `arc` made, as `arc worktree` lists it.
#[derive(Debug, serde::Serialize)]
pub struct Entry {
    pub name: String,
    pub dir: PathBuf,
    pub branch: String,
    pub dirty: bool,
    /// Commits on the branch that the main working tree does not have.
    pub ahead: usize,
}

/// Commits of `dir` that `base` does not have. An unreadable count is 0.
fn count_ahead(dir: &Path, base: &str) -> usize {
    git(dir, &["rev-list", "--count", &format!("{base}..HEAD")])
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(0)
}

fn git(dir: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .map_err(|e| match e.kind() {
            ErrorKind::NotFound => anyhow::anyhow!("`git` is not installed or not on PATH"),
            _ => anyhow::Error::new(e).context("cannot run `git`"),
        })?;
    if !output.status.success() {
        bail!(
            "`git {}` failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

impl Entry {
    /// No uncommitted changes and no commits of its own.
    pub fn is_clean(&self) -> bool {
        !self.dirty && self.ahead == 0
    }

    /// What the run left in the worktree, in words.
    pub fn state(&self) -> String {
        let mut parts = vec![];
        if self.dirty {
            parts.push("uncommitted changes".to_string());
        }
        if self.ahead > 0 {
            parts.push(format!("{} new commit(s)", self.ahead));
        }
        if parts.is_empty() {
            "clean".to_string()
        } else {
            parts.join(", ")
        }
    }
}

impl Repo {
    /// The repository of the current folder.
    pub fn current() -> Result<Self> {
        let dir = std::env::current_dir().context("cannot read the current folder")?;
        Self::find(&dir)
    }

    /// Removes every worktree that [`Entry::is_clean`] says has nothing to
    /// keep. Returns the ones removed, or with `dry_run` the ones it would remove.
    pub fn prune(&self, dry_run: bool) -> Result<Vec<Entry>> {
        let (clean, _): (Vec<_>, Vec<_>) = self.entries()?.into_iter().partition(Entry::is_clean);
        if !dry_run {
            for entry in &clean {
                self.remove(entry, false)?;
            }
        }
        Ok(clean)
    }

    /// Finds the repository of `dir`. It fails when `dir` is in none, or when
    /// the repository has no commit, because a worktree needs one to start from.
    pub fn find(dir: &Path) -> Result<Self> {
        let dir = dir
            .canonicalize()
            .with_context(|| format!("cannot read {}", dir.display()))?;
        let top = match git(&dir, &["rev-parse", "--show-toplevel"]) {
            Ok(top) => PathBuf::from(top),
            Err(e) if e.to_string().contains("not installed") => return Err(e),
            Err(_) => bail!(
                "`--worktree` needs a git repository, and {} is not in one. \
                 Run it inside a repository, or run `git init` first",
                dir.display()
            ),
        };
        git(&dir, &["rev-parse", "--verify", "--quiet", "HEAD"]).map_err(|_| {
            anyhow::anyhow!(
                "the repository at {} has no commit yet, so there is nothing to branch a worktree from",
                top.display()
            )
        })?;
        let common = PathBuf::from(git(
            &dir,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )?);
        let main = match common.file_name() {
            Some(name) if name == ".git" => common.parent().unwrap_or(&top).to_path_buf(),
            _ => top.clone(),
        };
        let inside = dir
            .strip_prefix(&top)
            .unwrap_or(Path::new(""))
            .to_path_buf();
        Ok(Self {
            top,
            main,
            common,
            inside,
        })
    }

    fn worktrees_dir(&self) -> PathBuf {
        self.main.join(".arc").join("worktrees")
    }

    /// The folder and the branch prefix of the versions before the rename.
    /// Worktrees there stay listed, used again and removable.
    fn legacy_worktrees_dir(&self) -> PathBuf {
        self.main.join(".liquid").join("worktrees")
    }

    /// Makes a worktree on a new branch `arc/<name>`. Without a name, it
    /// makes one from the tool. A worktree of that name that `arc` made
    /// before is used again.
    pub fn create(self, options: &Options<'_>) -> Result<Worktree> {
        let name = match options.name {
            Some(name) => valid_name(name)?.to_string(),
            None => format!(
                "{}-{}",
                options.tool,
                &Uuid::new_v4().simple().to_string()[..8]
            ),
        };
        if options.name.is_some() {
            let old_dir = self.legacy_worktrees_dir().join(&name);
            let old_branch = format!("liquid/{name}");
            if old_dir.exists()
                && self.is_worktree(&old_dir, &format!("refs/heads/{old_branch}"))?
            {
                return self.reuse(old_dir, old_branch);
            }
        }
        let branch = format!("arc/{name}");
        let dir = self.worktrees_dir().join(&name);
        let branch_ref = format!("refs/heads/{branch}");
        let branch_exists = git(
            &self.top,
            &["rev-parse", "--verify", "--quiet", &branch_ref],
        )
        .is_ok();
        if dir.exists() {
            if options.name.is_some() && branch_exists && self.is_worktree(&dir, &branch_ref)? {
                return self.reuse(dir, branch);
            }
            bail!(
                "the folder {} exists and is not a worktree of `{branch}`. Choose another name",
                dir.display()
            );
        }
        if branch_exists {
            bail!("the branch `{branch}` already exists. Choose another worktree name");
        }
        let start = options.base.unwrap_or("HEAD");
        let base = git(
            &self.top,
            &["rev-parse", "--verify", &format!("{start}^{{commit}}")],
        )
        .map_err(|_| anyhow::anyhow!("`{start}` is not a branch or commit of this repository"))?;
        self.exclude_worktrees()?;
        let target = dir.to_string_lossy();
        git(
            &self.top,
            &["worktree", "add", "-b", &branch, &target, &base],
        )?;
        eprintln!(
            "{} worktree {} on branch {} from {}",
            style("arc").color256(crate::ui::BLUE).bold(),
            dir.display(),
            style(&branch).bold(),
            start
        );
        Ok(Worktree {
            repo: self,
            dir,
            branch,
            base,
            reused: false,
            settled: false,
        })
    }

    fn is_worktree(&self, dir: &Path, branch_ref: &str) -> Result<bool> {
        Ok(self
            .listed()?
            .iter()
            .any(|(path, branch)| path == dir && branch == branch_ref))
    }

    fn reuse(self, dir: PathBuf, branch: String) -> Result<Worktree> {
        let main_head = git(&self.top, &["rev-parse", "HEAD"])?;
        let base = git(&dir, &["merge-base", "HEAD", &main_head]).unwrap_or(main_head);
        eprintln!(
            "{} using the worktree {} on branch {}",
            style("arc").color256(crate::ui::BLUE).bold(),
            dir.display(),
            style(&branch).bold()
        );
        Ok(Worktree {
            repo: self,
            dir,
            branch,
            base,
            reused: true,
            settled: false,
        })
    }

    /// The `(path, branch ref)` of each worktree of the repository.
    fn listed(&self) -> Result<Vec<(PathBuf, String)>> {
        let text = git(&self.top, &["worktree", "list", "--porcelain"])?;
        let mut found = vec![];
        for block in text.split("\n\n") {
            let mut path = None;
            let mut branch = String::new();
            for line in block.lines() {
                if let Some(value) = line.strip_prefix("worktree ") {
                    path = Some(PathBuf::from(value));
                } else if let Some(value) = line.strip_prefix("branch ") {
                    branch = value.to_string();
                }
            }
            if let Some(path) = path {
                found.push((path.canonicalize().unwrap_or(path), branch));
            }
        }
        Ok(found)
    }

    /// The worktrees that `arc` made, by name.
    pub fn entries(&self) -> Result<Vec<Entry>> {
        let roots: Vec<PathBuf> = [self.worktrees_dir(), self.legacy_worktrees_dir()]
            .into_iter()
            .map(|root| root.canonicalize().unwrap_or(root))
            .collect();
        let main_head = git(&self.main, &["rev-parse", "HEAD"])?;
        let mut entries = vec![];
        for (dir, branch) in self.listed()? {
            let Some(rest) = roots.iter().find_map(|root| dir.strip_prefix(root).ok()) else {
                continue;
            };
            let Some(name) = rest.to_str().filter(|n| !n.is_empty() && !n.contains('/')) else {
                continue;
            };
            let dirty = git(&dir, &["status", "--porcelain"]).map_or(true, |out| !out.is_empty());
            let ahead = count_ahead(&dir, &main_head);
            entries.push(Entry {
                name: name.to_string(),
                dir: dir.clone(),
                branch: branch.trim_start_matches("refs/heads/").to_string(),
                dirty,
                ahead,
            });
        }
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(entries)
    }

    /// Removes the worktree of that name and its branch. Returns the entry and
    /// whether the branch went too.
    pub fn remove_named(&self, name: &str, force: bool) -> Result<(Entry, bool)> {
        let entry = self
            .entries()?
            .into_iter()
            .find(|e| e.name == name)
            .with_context(|| format!("no worktree `{name}`; run `arc worktree` to list them"))?;
        let branch_gone = self.remove(&entry, force)?;
        Ok((entry, branch_gone))
    }

    /// Removes a worktree and its branch. A branch with commits that are not
    /// merged stays unless `force` is set. Returns whether the branch went.
    pub fn remove(&self, entry: &Entry, force: bool) -> Result<bool> {
        if entry.dirty && !force {
            bail!(
                "the worktree `{}` has uncommitted changes; commit them, or use `--force` to discard them",
                entry.name
            );
        }
        let target = entry.dir.to_string_lossy();
        let mut args = vec!["worktree", "remove"];
        if force {
            args.push("--force");
        }
        args.push(&target);
        git(&self.top, &args)?;
        let flag = if force { "-D" } else { "-d" };
        Ok(git(&self.top, &["branch", flag, &entry.branch]).is_ok())
    }

    /// Keeps the worktrees out of `git status` of the main working tree,
    /// without a change to a file that the repository tracks.
    fn exclude_worktrees(&self) -> Result<()> {
        const LINE: &str = "/.arc/worktrees/";
        let path = self.common.join("info").join("exclude");
        let current = fs::read_to_string(&path).unwrap_or_default();
        if current.lines().any(|line| line.trim() == LINE) {
            return Ok(());
        }
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
        }
        let separator = if current.is_empty() || current.ends_with('\n') {
            ""
        } else {
            "\n"
        };
        fs::write(&path, format!("{current}{separator}{LINE}\n"))
            .with_context(|| format!("cannot write {}", path.display()))
    }
}

/// A name becomes a folder name and part of a branch name.
fn valid_name(name: &str) -> Result<&str> {
    let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-');
    if name.is_empty()
        || name.starts_with(['.', '-'])
        || name.ends_with(".lock")
        || name.contains("..")
        || !name.chars().all(allowed)
    {
        bail!(
            "`{name}` is not a valid worktree name; use letters, digits, `.`, `_` and `-`, and start with a letter or a digit"
        );
    }
    Ok(name)
}

/// A path from a project file must stay inside the repository.
pub(crate) fn inside_repo(path: &str) -> Result<&Path> {
    let path = Path::new(path);
    let plain = path
        .components()
        .all(|c| matches!(c, std::path::Component::Normal(_)));
    if path.as_os_str().is_empty() || !plain {
        bail!(
            "`{}` cannot be copied; write a path inside the repository, such as `.env`",
            path.display()
        );
    }
    Ok(path)
}

fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(from)?;
    if meta.file_type().is_symlink() {
        return Ok(());
    }
    if meta.is_dir() {
        fs::create_dir_all(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            copy_tree(&entry.path(), &to.join(entry.file_name()))?;
        }
    } else {
        if let Some(dir) = to.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::copy(from, to)?;
    }
    Ok(())
}

impl Drop for Worktree {
    fn drop(&mut self) {
        if !self.settled {
            self.settle(false, false);
        }
    }
}

impl Worktree {
    /// The folder to run the tool in: the folder of the worktree that matches
    /// the current folder.
    pub fn run_dir(&self) -> PathBuf {
        let same = self.dir.join(&self.repo.inside);
        if same.is_dir() {
            same
        } else {
            self.dir.clone()
        }
    }

    /// Copies the files that git does not track, then runs the setup command.
    /// A worktree that was used before is left as it is.
    pub fn prepare(&self, copy: &[String], setup: Option<&str>) -> Result<()> {
        if self.reused {
            return Ok(());
        }
        for name in copy {
            let relative = inside_repo(name)?;
            let from = self.repo.top.join(relative);
            if fs::symlink_metadata(&from).is_err() {
                continue;
            }
            copy_tree(&from, &self.dir.join(relative))
                .with_context(|| format!("cannot copy {name} into the worktree"))?;
        }
        if let Some(setup) = setup {
            eprintln!(
                "{} setup: {setup}",
                style("arc").color256(crate::ui::BLUE).bold()
            );
            let status = Command::new("sh")
                .arg("-c")
                .arg(setup)
                .current_dir(self.run_dir())
                .status()
                .context("cannot run the setup command")?;
            if !status.success() {
                bail!("the setup command failed ({status})");
            }
        }
        Ok(())
    }

    /// Removes the worktree and its branch when the run changed nothing, unless
    /// `keep` is set. Else keeps both and says where they are. At a terminal,
    /// a branch with commits can become a pull request. A worktree that is
    /// dropped without `finish`, because the run failed early, is settled as
    /// with `keep` unset and no pull request offer.
    pub fn finish(mut self, keep: bool) {
        self.settle(keep, true);
    }

    fn settle(&mut self, keep: bool, offer: bool) {
        self.settled = true;
        let unchanged = !self.reused && !keep && self.unchanged().unwrap_or(false);
        if unchanged {
            let target = self.dir.to_string_lossy();
            let removed = git(&self.repo.top, &["worktree", "remove", &target]).is_ok()
                && git(&self.repo.top, &["branch", "-d", &self.branch]).is_ok();
            if removed {
                eprintln!(
                    "{} removed the worktree, which has no changes",
                    style("arc").color256(crate::ui::BLUE).bold()
                );
                return;
            }
        }
        eprintln!(
            "{} kept the worktree {} on branch {}",
            style("arc").color256(crate::ui::BLUE).bold(),
            self.dir.display(),
            style(&self.branch).bold()
        );
        eprintln!(
            "  To remove it later: arc worktree rm {}",
            self.dir
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("<name>")
        );
        if offer {
            self.offer_pull_request();
        }
    }

    fn offer_pull_request(&self) {
        if !interactive() || !on_path("gh") {
            return;
        }
        let ahead = count_ahead(&self.dir, &self.base);
        if ahead == 0 {
            return;
        }
        let prompt = format!(
            "Push {} and open a pull request ({ahead} commit{})?",
            self.branch,
            if ahead == 1 { "" } else { "s" }
        );
        if !confirm(prompt).unwrap_or(false) {
            return;
        }
        let pushed = Command::new("git")
            .args(["push", "-u", "origin", &self.branch])
            .current_dir(&self.dir)
            .status()
            .is_ok_and(|s| s.success());
        if !pushed {
            eprintln!(
                "{} the push failed, so no pull request",
                style("note:").yellow().bold()
            );
            return;
        }
        let _ = Command::new("gh")
            .args(["pr", "create", "--fill"])
            .current_dir(&self.dir)
            .status();
    }

    fn unchanged(&self) -> Result<bool> {
        let clean = git(&self.dir, &["status", "--porcelain"])?.is_empty();
        let head = git(&self.dir, &["rev-parse", "HEAD"])?;
        Ok(clean && head == self.base)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(dir: &Path, args: &[&str]) -> String {
        git(dir, args).unwrap()
    }

    fn repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        run(dir.path(), &["init", "-q", "-b", "main"]);
        run(dir.path(), &["config", "user.email", "t@example.test"]);
        run(dir.path(), &["config", "user.name", "t"]);
        run(dir.path(), &["config", "commit.gpgsign", "false"]);
        fs::create_dir_all(dir.path().join("sub")).unwrap();
        fs::write(dir.path().join("sub").join("a.txt"), "a").unwrap();
        run(dir.path(), &["add", "."]);
        run(dir.path(), &["commit", "-q", "-m", "first"]);
        dir
    }

    fn make(dir: &Path, name: Option<&str>) -> Worktree {
        make_from(dir, name, None)
    }

    fn make_from(dir: &Path, name: Option<&str>, base: Option<&str>) -> Worktree {
        Repo::find(dir)
            .unwrap()
            .create(&Options {
                name,
                tool: "omp",
                base,
            })
            .unwrap()
    }

    #[test]
    fn a_folder_outside_a_repository_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let e = Repo::find(dir.path()).unwrap_err().to_string();
        assert!(e.contains("needs a git repository"), "{e}");
    }

    #[test]
    fn a_repository_with_no_commit_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        run(dir.path(), &["init", "-q"]);
        let e = Repo::find(dir.path()).unwrap_err().to_string();
        assert!(e.contains("no commit"), "{e}");
    }

    #[test]
    fn names_that_git_or_the_file_system_would_misread_are_refused() {
        for bad in ["", "-x", ".x", "a/b", "a b", "a..b", "x.lock"] {
            assert!(valid_name(bad).is_err(), "{bad}");
        }
        assert_eq!(valid_name("fix-1_a.b").unwrap(), "fix-1_a.b");
    }

    #[test]
    fn a_worktree_runs_in_the_same_subfolder_and_goes_when_unchanged() {
        let dir = repo();
        let worktree = make(&dir.path().join("sub"), Some("try"));
        let expected = worktree.dir.join("sub");
        assert_eq!(worktree.run_dir(), expected);
        assert!(expected.join("a.txt").is_file());
        let exclude = fs::read_to_string(worktree.repo.common.join("info/exclude")).unwrap();
        assert!(exclude.contains("/.arc/worktrees/"));
        assert!(run(dir.path(), &["status", "--porcelain"]).is_empty());
        let (path, branch) = (worktree.dir.clone(), worktree.branch.clone());
        worktree.finish(false);
        assert!(!path.exists());
        assert!(!run(dir.path(), &["branch", "--list", &branch]).contains("arc/try"));
    }

    #[test]
    fn a_worktree_dropped_without_finish_is_settled_like_a_finished_one() {
        let dir = repo();
        let unchanged = make(dir.path(), Some("early"));
        let path = unchanged.dir.clone();
        drop(unchanged);
        assert!(!path.exists(), "an unchanged worktree goes");

        let changed = make(dir.path(), Some("late"));
        fs::write(changed.dir.join("new.txt"), "x").unwrap();
        let path = changed.dir.clone();
        drop(changed);
        assert!(path.is_dir(), "a worktree with changes stays");
    }

    #[test]
    fn a_worktree_of_an_older_version_is_listed_and_used_again() {
        let dir = repo();
        let old = dir.path().join(".liquid/worktrees/old");
        run(
            dir.path(),
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "liquid/old",
                old.to_str().unwrap(),
            ],
        );
        let entries = Repo::find(dir.path()).unwrap().entries().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].branch, "liquid/old");
        let again = make(dir.path(), Some("old"));
        assert!(again.reused);
        assert_eq!(again.branch, "liquid/old");
    }

    #[test]
    fn a_worktree_with_changes_or_commits_stays() {
        let dir = repo();
        let changed = make(dir.path(), Some("x"));
        fs::write(changed.dir.join("new.txt"), "x").unwrap();
        let path = changed.dir.clone();
        changed.finish(false);
        assert!(path.join("new.txt").is_file());

        let committed = make(dir.path(), Some("c"));
        run(&committed.dir, &["config", "commit.gpgsign", "false"]);
        run(
            &committed.dir,
            &["commit", "-q", "--allow-empty", "-m", "x"],
        );
        let path = committed.dir.clone();
        committed.finish(false);
        assert!(path.is_dir());
    }

    #[test]
    fn a_name_in_use_by_a_folder_that_is_not_a_worktree_is_refused() {
        let dir = repo();
        fs::create_dir_all(dir.path().join(".arc/worktrees/same")).unwrap();
        let e = Repo::find(dir.path())
            .unwrap()
            .create(&Options {
                name: Some("same"),
                tool: "omp",
                base: None,
            })
            .unwrap_err()
            .to_string();
        assert!(e.contains("is not a worktree"), "{e}");
    }

    #[test]
    fn a_named_worktree_that_exists_is_used_again_and_never_removed() {
        let dir = repo();
        let first = make(dir.path(), Some("again"));
        fs::write(first.dir.join("work.txt"), "w").unwrap();
        first.finish(false);
        let second = make(dir.path(), Some("again"));
        assert!(second.reused);
        let path = second.dir.clone();
        fs::remove_file(path.join("work.txt")).unwrap();
        second.finish(false);
        assert!(path.is_dir(), "a worktree used again stays");
    }

    #[test]
    fn a_base_picks_the_start_and_an_unknown_one_is_refused() {
        let dir = repo();
        run(dir.path(), &["branch", "old"]);
        fs::write(dir.path().join("later.txt"), "l").unwrap();
        run(dir.path(), &["add", "."]);
        run(dir.path(), &["commit", "-q", "-m", "second"]);
        let worktree = make_from(dir.path(), Some("b"), Some("old"));
        assert!(!worktree.dir.join("later.txt").exists());
        worktree.finish(false);
        let e = Repo::find(dir.path())
            .unwrap()
            .create(&Options {
                name: Some("c"),
                tool: "omp",
                base: Some("nope"),
            })
            .unwrap_err()
            .to_string();
        assert!(e.contains("not a branch or commit"), "{e}");
    }

    #[test]
    fn prepare_copies_ignored_files_and_runs_the_setup_command() {
        let dir = repo();
        fs::write(dir.path().join(".gitignore"), ".env\nbuild/\n").unwrap();
        fs::write(dir.path().join(".env"), "SECRET=1").unwrap();
        fs::create_dir_all(dir.path().join("build")).unwrap();
        fs::write(dir.path().join("build").join("o.txt"), "o").unwrap();
        let worktree = make(dir.path(), Some("p"));
        let copy = vec![
            ".env".to_string(),
            "build".to_string(),
            "missing".to_string(),
        ];
        worktree
            .prepare(&copy, Some("echo done > setup.txt"))
            .unwrap();
        assert_eq!(
            fs::read_to_string(worktree.dir.join(".env")).unwrap(),
            "SECRET=1"
        );
        assert!(worktree.dir.join("build/o.txt").is_file());
        assert!(worktree.dir.join("setup.txt").is_file());
        assert!(worktree.prepare(&[], Some("exit 3")).is_err());
        worktree.finish(false);
    }

    #[test]
    fn a_copy_path_outside_the_repository_is_refused() {
        let dir = repo();
        let worktree = make(dir.path(), Some("q"));
        for bad in ["../x", "/etc/passwd", ""] {
            assert!(worktree.prepare(&[bad.to_string()], None).is_err(), "{bad}");
        }
        worktree.finish(false);
    }

    #[test]
    fn the_list_shows_state_and_remove_and_prune_keep_work_safe() {
        let dir = repo();
        let clean = make(dir.path(), Some("clean"));
        let dirty = make(dir.path(), Some("dirty"));
        fs::write(dirty.dir.join("w.txt"), "w").unwrap();
        let repo = Repo::find(dir.path()).unwrap();
        let entries = repo.entries().unwrap();
        let names: Vec<_> = entries.iter().map(|e| (e.name.as_str(), e.dirty)).collect();
        assert_eq!(names, [("clean", false), ("dirty", true)]);

        assert!(repo.remove(&entries[1], false).is_err());
        assert_eq!(repo.prune(true).unwrap().len(), 1);
        assert!(clean.dir.exists(), "a dry run removes nothing");
        assert_eq!(repo.prune(false).unwrap().len(), 1);
        assert!(!clean.dir.exists());
        assert!(dirty.dir.exists());
        let entries = repo.entries().unwrap();
        assert!(repo.remove(&entries[0], true).unwrap());
        assert!(!dirty.dir.exists());
    }
}
