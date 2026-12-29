use std::fs;
use std::path::{Path, PathBuf};

use agent_harness::{PolicyEngine, SandboxPolicy};
use agent_protocol::BaselineSandbox;

use crate::error::SwarmError;
use crate::types::{AgentRole, AgentScope, SubAgentResult};

pub fn derive_child_policy(
    parent: &SandboxPolicy,
    role: AgentRole,
    scope: &AgentScope,
) -> Result<SandboxPolicy, SwarmError> {
    let parent_root =
        fs::canonicalize(&parent.workspace_root).map_err(|err| SwarmError::PolicyViolation {
            role: role.as_str().to_owned(),
            reason: format!("failed to canonicalize parent workspace: {err}"),
        })?;

    let mut child = parent.clone();
    if role == AgentRole::Explorer {
        child.read_only = true;
        child.allow_network = false;
    } else if role == AgentRole::Verifier {
        child.allow_network = false;
    }

    match scope {
        AgentScope::ReadOnlySlice { allowed_paths } => {
            child.read_only = true;
            child.workspace_root.clone_from(&parent_root);
            let mut narrowed = Vec::new();
            for p in allowed_paths {
                let candidate = if p.is_absolute() {
                    p.clone()
                } else {
                    parent_root.join(p)
                };
                let canon =
                    fs::canonicalize(&candidate).map_err(|err| SwarmError::PolicyViolation {
                        role: role.as_str().to_owned(),
                        reason: format!("invalid read slice path `{}`: {err}", candidate.display()),
                    })?;
                if !canon.starts_with(&parent_root) {
                    return Err(SwarmError::PolicyViolation {
                        role: role.as_str().to_owned(),
                        reason: format!(
                            "scope path `{}` escapes parent workspace `{}`",
                            canon.display(),
                            parent_root.display()
                        ),
                    });
                }
                if !within_parent_slice(parent, &canon) {
                    return Err(SwarmError::PolicyViolation {
                        role: role.as_str().to_owned(),
                        reason: format!(
                            "scope path `{}` is outside the parent's read slice",
                            canon.display()
                        ),
                    });
                }
                narrowed.push(canon);
            }
            child.allowed_read_paths = if narrowed.is_empty() {
                parent.allowed_read_paths.clone()
            } else {
                Some(narrowed)
            };
        }
        AgentScope::WorkspaceScoped { root } => {
            child.workspace_root = root_within_parent(&parent_root, root, role)?;
        }
        AgentScope::WriteSlice {
            root,
            allowed_paths,
        } => {
            child.workspace_root = root_within_parent(&parent_root, root, role)?;
            child.allowed_write_paths =
                Some(narrow_write_slice(parent, &child, role, allowed_paths)?);
        }
        AgentScope::GitWorktree { path } => {
            let canon = fs::canonicalize(path).map_err(|err| SwarmError::PolicyViolation {
                role: role.as_str().to_owned(),
                reason: format!("invalid git worktree path `{}`: {err}", path.display()),
            })?;
            if !canon.starts_with(&parent_root) && !is_linked_worktree_of(&canon, &parent_root) {
                return Err(SwarmError::PolicyViolation {
                    role: role.as_str().to_owned(),
                    reason: format!(
                        "git worktree `{}` is neither inside parent workspace `{}` nor a linked worktree of its repository",
                        canon.display(),
                        parent_root.display()
                    ),
                });
            }
            child.workspace_root = canon;
        }
    }

    Ok(child)
}

fn root_within_parent(
    parent_root: &Path,
    root: &Path,
    role: AgentRole,
) -> Result<PathBuf, SwarmError> {
    let candidate = if root.is_absolute() {
        root.to_path_buf()
    } else {
        parent_root.join(root)
    };
    let canon = fs::canonicalize(&candidate).map_err(|err| SwarmError::PolicyViolation {
        role: role.as_str().to_owned(),
        reason: format!("invalid workspace scope `{}`: {err}", candidate.display()),
    })?;
    if !canon.starts_with(parent_root) {
        return Err(SwarmError::PolicyViolation {
            role: role.as_str().to_owned(),
            reason: format!(
                "workspace scope `{}` escapes parent workspace `{}`",
                canon.display(),
                parent_root.display()
            ),
        });
    }
    Ok(canon)
}

/// Each entry may not exist yet, but must stay inside the child root and the parent's write slice.
fn narrow_write_slice(
    parent: &SandboxPolicy,
    child: &SandboxPolicy,
    role: AgentRole,
    allowed_paths: &[PathBuf],
) -> Result<Vec<PathBuf>, SwarmError> {
    let engine = PolicyEngine::new(child.clone())?;
    let mut narrowed = Vec::with_capacity(allowed_paths.len());
    for path in allowed_paths {
        let resolved = engine.canonicalize_target(path)?;
        let within_parent = parent.allowed_write_paths.as_ref().is_none_or(|slice| {
            slice.iter().any(|allowed| {
                let allowed = parent.workspace_root.join(allowed);
                let allowed = fs::canonicalize(&allowed).unwrap_or(allowed);
                resolved.starts_with(allowed)
            })
        });
        if !resolved.starts_with(engine.canonical_root()) || !within_parent {
            return Err(SwarmError::PolicyViolation {
                role: role.as_str().to_owned(),
                reason: format!(
                    "write slice path `{}` is outside the workspace or the parent's write slice",
                    path.display()
                ),
            });
        }
        narrowed.push(resolved);
    }
    Ok(narrowed)
}

// Only narrows. An empty baseline allow-list adds no restriction.
pub(crate) fn narrow_to_baseline(policy: &mut SandboxPolicy, baseline: &BaselineSandbox) {
    policy.read_only |= baseline.read_only;
    policy.allow_network &= baseline.allow_network;
    if !baseline.allowed_commands.is_empty() {
        policy
            .allowed_commands
            .retain(|command| baseline.allowed_commands.contains(command));
    }
    for command in &baseline.denied_commands {
        if !policy.denied_commands.contains(command) {
            policy.denied_commands.push(command.clone());
        }
    }
}

fn within_parent_slice(parent: &SandboxPolicy, path: &Path) -> bool {
    parent.allowed_read_paths.as_ref().is_none_or(|slice| {
        slice.iter().any(|allowed| {
            let allowed = fs::canonicalize(allowed).unwrap_or_else(|_| allowed.clone());
            path.starts_with(allowed)
        })
    })
}

/// True when `worktree` is a linked git worktree whose admin dir lives in the
/// `.git/worktrees` of `parent_root` or of one of its ancestors.
fn is_linked_worktree_of(worktree: &Path, parent_root: &Path) -> bool {
    let Ok(marker) = fs::read_to_string(worktree.join(".git")) else {
        return false;
    };
    let Some(gitdir) = marker.trim().strip_prefix("gitdir:") else {
        return false;
    };
    let gitdir = PathBuf::from(gitdir.trim());
    let gitdir = if gitdir.is_absolute() {
        gitdir
    } else {
        worktree.join(gitdir)
    };
    let Ok(gitdir) = fs::canonicalize(gitdir) else {
        return false;
    };
    parent_root
        .ancestors()
        .any(|repo| gitdir.starts_with(repo.join(".git").join("worktrees")))
}

pub(crate) fn synthesize_explorer_findings(objective: &str, results: &[SubAgentResult]) -> String {
    let mut lines = vec![format!("Swarm objective: {objective}")];
    if results.is_empty() {
        lines.push("No explorer findings.".to_owned());
    } else {
        lines.push("Explorer findings:".to_owned());
        for res in results {
            lines.push(format!("- [{}]: {}", res.id, res.summary));
        }
    }
    lines.join("\n")
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn project_baseline_only_narrows() {
        let mut policy = SandboxPolicy::workspace_default(PathBuf::from("."));
        policy.allow_network = true;
        policy.allowed_commands = vec!["git".to_owned(), "ls".to_owned()];
        let mut baseline = BaselineSandbox::new(".");
        baseline.read_only = true;
        baseline.allowed_commands = vec!["ls".to_owned(), "curl".to_owned()];
        baseline.denied_commands = vec!["git push".to_owned()];

        narrow_to_baseline(&mut policy, &baseline);

        assert!(policy.read_only);
        assert!(!policy.allow_network);
        assert_eq!(policy.allowed_commands, vec!["ls".to_owned()]);
        assert!(policy.denied_commands.contains(&"git push".to_owned()));
        assert!(policy.denied_commands.contains(&"mkfs".to_owned()));

        let mut open = BaselineSandbox::new(".");
        open.allow_network = true;
        narrow_to_baseline(&mut policy, &open);
        assert!(policy.read_only);
        assert!(!policy.allow_network);
        assert_eq!(policy.allowed_commands, vec!["ls".to_owned()]);
    }

    #[test]
    fn read_slice_is_intersected_with_parent_slice() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = fs::canonicalize(dir.path()).expect("canon");
        fs::create_dir_all(root.join("a/inner")).expect("mkdir");
        fs::create_dir_all(root.join("b")).expect("mkdir");
        let mut parent = SandboxPolicy::workspace_default(root.clone());
        parent.allowed_read_paths = Some(vec![root.join("a")]);

        let widened = derive_child_policy(
            &parent,
            AgentRole::Explorer,
            &AgentScope::ReadOnlySlice {
                allowed_paths: vec![PathBuf::from("b")],
            },
        );
        assert!(matches!(widened, Err(SwarmError::PolicyViolation { .. })));

        let narrowed = derive_child_policy(
            &parent,
            AgentRole::Explorer,
            &AgentScope::ReadOnlySlice {
                allowed_paths: vec![PathBuf::from("a/inner")],
            },
        )
        .expect("narrowed");
        assert_eq!(
            narrowed.allowed_read_paths,
            Some(vec![root.join("a/inner")])
        );

        let empty = derive_child_policy(
            &parent,
            AgentRole::Explorer,
            &AgentScope::ReadOnlySlice {
                allowed_paths: Vec::new(),
            },
        )
        .expect("empty");
        assert_eq!(empty.allowed_read_paths, Some(vec![root.join("a")]));
    }

    #[test]
    fn git_worktree_scope_must_belong_to_parent_repository() {
        let outer = tempfile::tempdir().expect("tempdir");
        let outer_root = fs::canonicalize(outer.path()).expect("canon");
        let repo = outer_root.join("repo");
        let admin = repo.join(".git/worktrees/w1");
        fs::create_dir_all(&admin).expect("mkdir");
        let linked = outer_root.join("elsewhere/w1");
        fs::create_dir_all(&linked).expect("mkdir");
        fs::write(
            linked.join(".git"),
            format!("gitdir: {}\n", admin.display()),
        )
        .expect("write");
        let stray = outer_root.join("stray");
        fs::create_dir_all(&stray).expect("mkdir");

        let parent = SandboxPolicy::workspace_default(repo.clone());
        let ok = derive_child_policy(
            &parent,
            AgentRole::Implementer,
            &AgentScope::GitWorktree {
                path: linked.clone(),
            },
        )
        .expect("linked worktree accepted");
        assert_eq!(ok.workspace_root, linked);

        let denied = derive_child_policy(
            &parent,
            AgentRole::Implementer,
            &AgentScope::GitWorktree { path: stray },
        );
        assert!(matches!(denied, Err(SwarmError::PolicyViolation { .. })));
    }

    #[test]
    fn write_slice_resolves_inside_the_workspace() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = fs::canonicalize(dir.path()).expect("canon");
        fs::create_dir_all(root.join("src")).expect("mkdir");
        let parent = SandboxPolicy::workspace_default(root.clone());
        let slice = |allowed: &str| {
            derive_child_policy(
                &parent,
                AgentRole::Implementer,
                &AgentScope::WriteSlice {
                    root: root.clone(),
                    allowed_paths: vec![PathBuf::from(allowed)],
                },
            )
        };

        let child = slice("src/new.rs").expect("a file that does not exist yet");
        assert_eq!(
            child.allowed_write_paths,
            Some(vec![root.join("src/new.rs")])
        );
        assert!(matches!(
            slice(".."),
            Err(SwarmError::PolicyViolation { .. })
        ));
    }
}
