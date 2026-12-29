use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use agent_protocol::{SessionId, TaskNodeId, WorkerMapping};
use tokio::process::Command;

use crate::error::ControlError;
use crate::lock::{DEFAULT_REPO_LOCK_WAIT, wait_exclusive};

const DEFAULT_GIT_TIMEOUT: Duration = Duration::from_mins(1);
const BRANCH_PREFIX: &str = "darkhorse";
const GATE_PREFIX: &str = "darkhorse/gate/";
const REPO_LOCK_FILE: &str = "darkhorse-repo.lock";

/// Exclusive hold on one checkout: its `HEAD`, index and working tree.
#[derive(Debug)]
pub(crate) struct RepoLock {
    _file: File,
}

/// Short stable digest (FNV-1a) of the raw task id, so ids that sanitize to
/// the same name still get distinct branches and worktree directories.
fn id_digest(task_id: &TaskNodeId) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in task_id.as_str().bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{:08x}", hash >> 32)
}

#[derive(Debug, Clone)]
pub struct WorktreeManager {
    repo_root: PathBuf,
    worktree_root: PathBuf,
    timeout: Duration,
    lock_wait: Duration,
}

impl WorktreeManager {
    pub fn new(repo_root: PathBuf, worktree_root: PathBuf) -> Self {
        Self {
            repo_root,
            worktree_root,
            timeout: DEFAULT_GIT_TIMEOUT,
            lock_wait: DEFAULT_REPO_LOCK_WAIT,
        }
    }

    /// How long to wait for another run to release the repository.
    pub fn with_lock_wait(mut self, lock_wait: Duration) -> Self {
        self.lock_wait = lock_wait;
        self
    }

    pub(crate) async fn lock_repository(&self) -> Result<RepoLock, ControlError> {
        let git_dir = self
            .run_git(
                &self.repo_root,
                "rev-parse --absolute-git-dir",
                &["rev-parse".to_owned(), "--absolute-git-dir".to_owned()],
            )
            .await?;
        let path = Path::new(git_dir.trim_end_matches(['\r', '\n'])).join(REPO_LOCK_FILE);
        match wait_exclusive(&path, self.lock_wait).await? {
            Some(file) => Ok(RepoLock { _file: file }),
            None => Err(ControlError::RepositoryBusy(
                self.repo_root.display().to_string(),
            )),
        }
    }

    pub fn repo_root(&self) -> &Path {
        &self.repo_root
    }

    pub fn worktree_root(&self) -> &Path {
        &self.worktree_root
    }

    pub fn branch_for(task_id: &TaskNodeId) -> String {
        let safe: String = task_id
            .as_str()
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        let trimmed = safe.trim_matches('-');
        let suffix = if trimmed.is_empty() { "task" } else { trimmed };
        format!("{BRANCH_PREFIX}/{suffix}-{}", id_digest(task_id))
    }

    pub fn path_for(&self, task_id: &TaskNodeId) -> PathBuf {
        let safe: String = task_id
            .as_str()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
            .collect();
        let stem = if safe.is_empty() { "task" } else { &safe };
        self.worktree_root
            .join(format!("{stem}-{}", id_digest(task_id)))
    }

    /// Like [`Self::create`], with the branch and directory also named after
    /// `session`, because plans of different sessions reuse task ids.
    pub async fn create_for(
        &self,
        session: &SessionId,
        task_id: &TaskNodeId,
    ) -> Result<WorkerMapping, ControlError> {
        let owner = id_digest(&TaskNodeId::new(session.as_str()));
        let scoped = TaskNodeId::new(format!("{task_id}-{owner}"));
        let mut mapping = self.create(&scoped).await?;
        mapping.task_id = task_id.clone();
        Ok(mapping)
    }

    pub async fn create(&self, task_id: &TaskNodeId) -> Result<WorkerMapping, ControlError> {
        let branch = Self::branch_for(task_id);
        let path = self.path_for(task_id);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        // Check `HEAD` under the lock: an integrating run leaves it on unverified merges.
        let _lock = self.lock_repository().await?;
        self.refuse_gate_branch(&self.original_ref().await?)?;
        if path.exists() {
            self.clear_path(&path).await?;
        }
        let _ = self
            .run_git(
                &self.repo_root,
                "branch -D",
                &["branch".to_owned(), "-D".to_owned(), branch.clone()],
            )
            .await;

        self.run_git(
            &self.repo_root,
            "worktree add",
            &[
                "worktree".to_owned(),
                "add".to_owned(),
                "-B".to_owned(),
                branch.clone(),
                path.to_string_lossy().into_owned(),
                "HEAD".to_owned(),
            ],
        )
        .await?;

        Ok(WorkerMapping {
            task_id: task_id.clone(),
            path: path.to_string_lossy().into_owned(),
            branch,
        })
    }

    pub async fn commit_all(
        &self,
        mapping: &WorkerMapping,
        message: &str,
    ) -> Result<bool, ControlError> {
        let worktree = PathBuf::from(&mapping.path);
        self.run_git(&worktree, "add", &["add".to_owned(), "-A".to_owned()])
            .await?;

        let status = self
            .run_git(
                &worktree,
                "status",
                &["status".to_owned(), "--porcelain".to_owned()],
            )
            .await?;
        if status.trim().is_empty() {
            return Ok(false);
        }

        self.run_git(
            &worktree,
            "commit",
            &["commit".to_owned(), "-m".to_owned(), message.to_owned()],
        )
        .await?;
        Ok(true)
    }

    pub async fn merge(&self, mapping: &WorkerMapping) -> Result<(), ControlError> {
        self.run_git(
            &self.repo_root,
            "merge",
            &[
                "merge".to_owned(),
                "--no-ff".to_owned(),
                "-m".to_owned(),
                format!("merge worker branch {}", mapping.branch),
                mapping.branch.clone(),
            ],
        )
        .await?;
        Ok(())
    }

    /// Frees `path` for a new worktree, moving aside one that holds uncommitted work.
    async fn clear_path(&self, path: &Path) -> Result<(), ControlError> {
        if path.join(".git").exists() {
            let status = self
                .run_git(
                    path,
                    "status",
                    &[
                        "status".to_owned(),
                        "--porcelain".to_owned(),
                        "--untracked-files=normal".to_owned(),
                    ],
                )
                .await?;
            if !status.trim().is_empty() {
                return self.set_aside(path).await;
            }
        }
        self.remove_stale(path).await;
        Ok(())
    }

    async fn set_aside(&self, path: &Path) -> Result<(), ControlError> {
        let mut index = 1_u32;
        while path.with_extension(format!("kept-{index}")).exists() {
            index += 1;
        }
        let kept = path.with_extension(format!("kept-{index}"));
        // Detached so the task branch can be recreated while this tree keeps its commits.
        self.run_git(
            path,
            "checkout --detach",
            &["checkout".to_owned(), "--detach".to_owned()],
        )
        .await?;
        self.run_git(
            &self.repo_root,
            "worktree move",
            &[
                "worktree".to_owned(),
                "move".to_owned(),
                path.to_string_lossy().into_owned(),
                kept.to_string_lossy().into_owned(),
            ],
        )
        .await?;
        Ok(())
    }

    async fn remove_stale(&self, path: &Path) {
        let _ = self
            .run_git(
                &self.repo_root,
                "worktree remove",
                &[
                    "worktree".to_owned(),
                    "remove".to_owned(),
                    "--force".to_owned(),
                    path.to_string_lossy().into_owned(),
                ],
            )
            .await;
        if path.exists() {
            let _ = std::fs::remove_dir_all(path);
        }
        let _ = self
            .run_git(
                &self.repo_root,
                "worktree prune",
                &["worktree".to_owned(), "prune".to_owned()],
            )
            .await;
    }

    pub async fn current_branch(&self) -> Result<String, ControlError> {
        let out = self
            .run_git(
                &self.repo_root,
                "rev-parse --abbrev-ref HEAD",
                &[
                    "rev-parse".to_owned(),
                    "--abbrev-ref".to_owned(),
                    "HEAD".to_owned(),
                ],
            )
            .await?;
        Ok(out.trim().to_owned())
    }

    /// Ref to return to after integration: the checked-out branch name, or
    /// the commit sha when `HEAD` is detached (`rev-parse --abbrev-ref` would
    /// only report the literal `HEAD`, which cannot be checked out again).
    async fn original_ref(&self) -> Result<String, ControlError> {
        if let Ok(branch) = self
            .run_git(
                &self.repo_root,
                "symbolic-ref",
                &[
                    "symbolic-ref".to_owned(),
                    "--quiet".to_owned(),
                    "--short".to_owned(),
                    "HEAD".to_owned(),
                ],
            )
            .await
        {
            let branch = branch.trim();
            if !branch.is_empty() {
                return Ok(branch.to_owned());
            }
        }
        let sha = self
            .run_git(
                &self.repo_root,
                "rev-parse HEAD",
                &[
                    "rev-parse".to_owned(),
                    "--verify".to_owned(),
                    "HEAD".to_owned(),
                ],
            )
            .await?;
        Ok(sha.trim().to_owned())
    }

    /// Call under the repository lock, where no live run can own a gate branch.
    fn refuse_gate_branch(&self, head: &str) -> Result<(), ControlError> {
        if head.starts_with(GATE_PREFIX) {
            return Err(ControlError::InterruptedRun {
                repo: self.repo_root.display().to_string(),
                branch: head.to_owned(),
            });
        }
        Ok(())
    }

    pub async fn begin_integration(
        &self,
        session_id: &str,
    ) -> Result<(String, String), ControlError> {
        let original = self.original_ref().await?;
        let safe: String = session_id
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        let branch = format!("{GATE_PREFIX}{safe}");
        self.refuse_gate_branch(&original)?;
        self.run_git(
            &self.repo_root,
            "checkout -B",
            &[
                "checkout".to_owned(),
                "-B".to_owned(),
                branch.clone(),
                original.clone(),
            ],
        )
        .await?;
        Ok((original, branch))
    }

    pub async fn checkout_branch(&self, branch: &str) -> Result<(), ControlError> {
        self.run_git(
            &self.repo_root,
            "checkout",
            &["checkout".to_owned(), branch.to_owned()],
        )
        .await?;
        Ok(())
    }

    pub async fn fast_forward(&self, branch: &str) -> Result<(), ControlError> {
        self.run_git(
            &self.repo_root,
            "merge --ff-only",
            &[
                "merge".to_owned(),
                "--ff-only".to_owned(),
                branch.to_owned(),
            ],
        )
        .await?;
        Ok(())
    }

    pub async fn delete_branch(&self, branch: &str) -> Result<(), ControlError> {
        self.run_git(
            &self.repo_root,
            "branch -D",
            &["branch".to_owned(), "-D".to_owned(), branch.to_owned()],
        )
        .await?;
        Ok(())
    }

    pub async fn abort_merge(&self) -> Result<(), ControlError> {
        self.run_git(
            &self.repo_root,
            "merge --abort",
            &["merge".to_owned(), "--abort".to_owned()],
        )
        .await?;
        Ok(())
    }

    /// Removes a worker worktree, refusing when it still holds uncommitted
    /// changes so they are never discarded.
    pub async fn remove(&self, mapping: &WorkerMapping) -> Result<(), ControlError> {
        let worktree = PathBuf::from(&mapping.path);
        let status = self
            .run_git(
                &worktree,
                "status",
                &["status".to_owned(), "--porcelain".to_owned()],
            )
            .await?;
        if !status.trim().is_empty() {
            return Err(ControlError::Git {
                operation: "worktree remove".to_owned(),
                cwd: worktree.display().to_string(),
                message: "worktree has uncommitted changes; keeping it".to_owned(),
            });
        }
        self.run_git(
            &self.repo_root,
            "worktree remove",
            &[
                "worktree".to_owned(),
                "remove".to_owned(),
                "--force".to_owned(),
                mapping.path.clone(),
            ],
        )
        .await?;
        Ok(())
    }

    async fn run_git(
        &self,
        cwd: &Path,
        operation: &str,
        args: &[String],
    ) -> Result<String, ControlError> {
        let mut builder = Command::new("git");
        #[cfg(windows)]
        builder.creation_flags(0x0800_0000);
        builder
            .args(args)
            .current_dir(cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        let output = tokio::time::timeout(self.timeout, builder.output())
            .await
            .map_err(|_| ControlError::Git {
                operation: operation.to_owned(),
                cwd: cwd.display().to_string(),
                message: "git command timed out".to_owned(),
            })??;

        if !output.status.success() {
            return Err(ControlError::Git {
                operation: operation.to_owned(),
                cwd: cwd.display().to_string(),
                message: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
            });
        }

        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn branch_names_are_deterministic_and_git_safe() {
        let id = TaskNodeId::new("abc/123 def");
        let branch = WorktreeManager::branch_for(&id);
        assert_eq!(branch, WorktreeManager::branch_for(&id));
        assert!(branch.starts_with("darkhorse/abc-123-def-"), "{branch}");
        assert!(
            branch
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '/')
        );
        let manager = WorktreeManager::new(PathBuf::from("."), PathBuf::from("/tmp/wt"));
        let path = manager.path_for(&id);
        assert!(
            path.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("abc123def-")),
            "{}",
            path.display()
        );
    }

    #[test]
    fn ids_that_sanitize_alike_get_distinct_names() {
        let manager = WorktreeManager::new(PathBuf::from("."), PathBuf::from("/tmp/wt"));
        let a = TaskNodeId::new("fix/a");
        let b = TaskNodeId::new("fix a");
        let c = TaskNodeId::new("fixa");
        assert_ne!(
            WorktreeManager::branch_for(&a),
            WorktreeManager::branch_for(&b)
        );
        assert_ne!(manager.path_for(&a), manager.path_for(&b));
        assert_ne!(manager.path_for(&a), manager.path_for(&c));
    }
}
