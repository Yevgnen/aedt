//! The skills the composer's slash menu lists: the ones under the reader's
//! `~/.agents/skills`, and the ones a conversation's workspace keeps in its
//! `.agents/skills`. A workspace skill replaces a global one with the same id,
//! as the harness's own catalog does.

use std::{
    env,
    path::{Path, PathBuf},
};

use aedt_bridge::discover_skills;

/// One skill's command name and where it came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Skill {
    pub id: String,
    pub source: Source,
}

/// The two places a skill can come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Source {
    Global,
    Project,
}

impl Source {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Global => "global",
            Self::Project => "project",
        }
    }
}

/// The skills `workspace` adds to the reader's own, sorted by id.
pub(super) fn load(workspace: Option<&Path>) -> Vec<Skill> {
    let project = workspace.map(|workspace| workspace.join(".agents").join("skills"));
    let global = home_dir().map(|home| home.join(".agents").join("skills"));

    let mut roots = Vec::new();
    if let Some(project) = &project {
        roots.push(project.clone());
    }
    if let Some(global) = &global {
        roots.push(global.clone());
    }
    if roots.is_empty() {
        return Vec::new();
    }

    let (found, _problems) = discover_skills(&roots);
    let mut skills: Vec<Skill> = found
        .into_iter()
        .map(|skill| {
            let source = if project
                .as_ref()
                .is_some_and(|root| skill.file.starts_with(root))
            {
                Source::Project
            } else {
                Source::Global
            };
            Skill {
                id: skill.name,
                source,
            }
        })
        .collect();
    skills.sort_by(|a, b| a.id.cmp(&b.id));
    skills
}

/// Whether `skill` matches the lowercase `query` anywhere in its id, not only
/// at the start.
pub(super) fn matches(skill: &Skill, query: &str) -> bool {
    query.is_empty() || skill.id.to_lowercase().contains(query)
}

fn home_dir() -> Option<PathBuf> {
    env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}
