//! `arc worktree`: lists and removes the worktrees that `--worktree` made.

use crate::ui::table;
use crate::worktree::{Entry, Repo};
use anyhow::Result;
use console::style;

fn removed(entry: &Entry) {
    println!(
        "{} removed {}",
        style("✓").green().bold(),
        entry.dir.display()
    );
}

pub fn list(json: bool) -> Result<()> {
    let entries = Repo::current()?.entries()?;
    if json {
        println!("{}", serde_json::to_string_pretty(&entries)?);
        return Ok(());
    }
    if entries.is_empty() {
        println!("no worktrees from `arc --worktree` in this repository");
        return Ok(());
    }
    let rows: Vec<Vec<String>> = entries
        .iter()
        .map(|e| {
            vec![
                e.name.clone(),
                e.branch.clone(),
                e.state(),
                e.dir.display().to_string(),
            ]
        })
        .collect();
    println!("{}", table(&["name", "branch", "state", "path"], &rows));
    Ok(())
}

pub fn rm(name: &str, force: bool) -> Result<()> {
    let (entry, branch_gone) = Repo::current()?.remove_named(name, force)?;
    removed(&entry);
    if !branch_gone {
        println!(
            "  The branch {} has commits that are not merged, so it stays. Use `--force` to delete it.",
            entry.branch
        );
    }
    Ok(())
}

pub fn prune(dry_run: bool) -> Result<()> {
    let pruned = Repo::current()?.prune(dry_run)?;
    if pruned.is_empty() {
        println!("nothing to remove");
    }
    for entry in &pruned {
        if dry_run {
            println!("would remove {}", entry.dir.display());
        } else {
            removed(entry);
        }
    }
    Ok(())
}
