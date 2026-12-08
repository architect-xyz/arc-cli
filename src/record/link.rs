//! The link from a folder to a project of the exchange.
//!
//! The link is the field `exchange_project` of `.arc/config.toml`. A
//! launcher reads it and sends the cost tag, so the receipts of each call
//! count toward the project.

use crate::config::Settings;
use crate::config::project::{self, Project, ProjectLink};
use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};

/// Why the exchange refuses `raw` as a cost tag, or `None` when it accepts it.
/// The exchange lower-cases a tag first.
pub fn tag_problem(raw: &str) -> Option<&'static str> {
    let tag = raw.trim().to_lowercase();
    let mut chars = tag.chars();
    let shaped = chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && chars
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '-' | '_'));
    if tag.is_empty() {
        Some("a cost tag cannot be empty")
    } else if tag.len() > 63 || !shaped {
        Some(
            "a cost tag has 1 to 63 characters: letters, digits, dots, dashes and underscores, \
             and it starts with a letter or digit",
        )
    } else {
        None
    }
}

/// A link for `slug`. The tag defaults to the slug, which is the default tag
/// of a new project in the console.
pub fn make(slug: &str, tag: Option<&str>) -> Result<ProjectLink> {
    let slug = slug.trim().to_lowercase();
    if let Some(problem) = tag_problem(&slug) {
        bail!("`{slug}` is not a project address: {problem}");
    }
    let tag = tag.map_or_else(|| slug.clone(), |tag| tag.trim().to_lowercase());
    if let Some(problem) = tag_problem(&tag) {
        bail!("`{tag}` is not a cost tag: {problem}");
    }
    Ok(ProjectLink { slug, tag })
}

/// The project for this run: `typed` from `--project`, else the link of the
/// folder. `None` means that no project labels this run.
pub fn resolve(settings: &Settings, typed: Option<&str>) -> Result<Option<ProjectLink>> {
    match typed {
        Some(slug) => make(slug, None).map(Some),
        None => Ok(settings
            .layer
            .as_ref()
            .and_then(|layer| layer.current().exchange_project)),
    }
}

/// The project file that a link goes in: the nearest one above `dir`, else a
/// new one in `dir`.
fn file_for(dir: &Path) -> PathBuf {
    project::find(dir).unwrap_or_else(|| project::new_path(dir))
}

/// Writes the link to the project file of `dir`.
pub fn save(dir: &Path, link: ProjectLink) -> Result<PathBuf> {
    let path = file_for(dir);
    let mut file = Project::load(&path)?;
    file.exchange_project = Some(link);
    file.save(&path)
        .with_context(|| format!("cannot write {}", path.display()))?;
    Ok(path)
}

/// What `arc project init` saves for a folder.
pub struct Setup {
    pub link: ProjectLink,
    pub workspace: Option<String>,
    pub record: Option<bool>,
    /// The settings that apply now. The file takes those it does not set, so
    /// another computer needs no other setup.
    pub settings: Project,
}

/// Writes the setup to the project file of `dir`. A field that the file
/// already holds and the setup does not name stays.
pub fn save_setup(dir: &Path, setup: Setup) -> Result<PathBuf> {
    let path = file_for(dir);
    let mut file = Project::load(&path)?;
    file.exchange_project = Some(setup.link);
    if setup.workspace.is_some() {
        file.workspace = setup.workspace;
    }
    if setup.record.is_some() {
        file.record = setup.record;
    }
    file.fill_from(&setup.settings);
    file.save(&path)
        .with_context(|| format!("cannot write {}", path.display()))?;
    Ok(path)
}

/// Removes the link from the project file of `dir`. Returns the file, or `None`
/// when no file holds a link.
pub fn remove(dir: &Path) -> Result<Option<PathBuf>> {
    let Some(path) = project::find(dir) else {
        return Ok(None);
    };
    let mut file = Project::load(&path)?;
    if file.exchange_project.take().is_none() {
        return Ok(None);
    }
    file.save(&path)
        .with_context(|| format!("cannot write {}", path.display()))?;
    Ok(Some(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_that_the_exchange_would_refuse_is_refused_here() {
        for bad in ["", "Core Light!", "-start", &"a".repeat(64)] {
            assert!(make(bad, None).is_err(), "{bad:?}");
        }
        assert!(make("ok", Some("not ok")).is_err());
    }

    #[test]
    fn a_link_is_written_to_the_project_file_and_removed_again() {
        let dir = tempfile::tempdir().unwrap();
        let link = make("corelight", Some("core-art")).unwrap();
        let path = save(dir.path(), link.clone()).unwrap();
        assert_eq!(path, project::new_path(dir.path()));
        assert_eq!(Project::load(&path).unwrap().exchange_project, Some(link));
        assert_eq!(remove(dir.path()).unwrap(), Some(path.clone()));
        assert_eq!(Project::load(&path).unwrap().exchange_project, None);
        assert_eq!(remove(dir.path()).unwrap(), None);
    }

    #[test]
    fn a_setup_writes_the_workspace_the_record_flag_and_the_settings_that_apply() {
        let dir = tempfile::tempdir().unwrap();
        let path = project::new_path(dir.path());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "rank = \"fastest\"\n").unwrap();
        let settings = Project {
            model: Some("architect.auto".into()),
            rank: Some("cheapest".into()),
            cap_usd: Some(2.0),
            ..Project::default()
        };
        save_setup(
            dir.path(),
            Setup {
                link: make("hub", None).unwrap(),
                workspace: Some("acme".into()),
                record: Some(true),
                settings,
            },
        )
        .unwrap();
        let file = Project::load(&path).unwrap();
        assert_eq!(file.workspace.as_deref(), Some("acme"));
        assert_eq!(file.record, Some(true));
        assert_eq!(file.model.as_deref(), Some("architect.auto"));
        assert_eq!(file.cap_usd, Some(2.0));
        assert_eq!(
            file.rank.as_deref(),
            Some("fastest"),
            "a setting that the file holds is not replaced"
        );
        assert_eq!(file.exchange_project.unwrap().slug, "hub");
    }

    #[test]
    fn a_setup_holds_no_secret() {
        let dir = tempfile::tempdir().unwrap();
        let path = save_setup(
            dir.path(),
            Setup {
                link: make("hub", None).unwrap(),
                workspace: Some("acme".into()),
                record: Some(false),
                settings: Project::default(),
            },
        )
        .unwrap();
        let text = std::fs::read_to_string(path).unwrap();
        assert!(
            !text.contains("api_key") && !text.contains("token"),
            "{text}"
        );
        assert!(text.contains("record = false"));
    }
}
