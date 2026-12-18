use std::process::Stdio;
use std::time::Duration;

use async_trait::async_trait;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::time::{Instant, timeout};
use uuid::Uuid;

use crate::error::ToolsError;
use crate::shell::backend::local::run_bounded_command;
use crate::shell::backend::{
    ExecutionBackend, ShellExecRequest, ShellRawOutput, relative_posix_subpath,
};

#[derive(Debug, Clone)]
pub struct ContainerBackend {
    runtime: String,
    image: String,
    allow_network: bool,
}

impl ContainerBackend {
    pub fn new(runtime: impl Into<String>, image: impl Into<String>, allow_network: bool) -> Self {
        Self {
            runtime: runtime.into(),
            image: image.into(),
            allow_network,
        }
    }

    pub fn build_args(&self, req: &ShellExecRequest) -> Vec<String> {
        self.build_args_with_name(req, None)
    }

    pub fn build_args_with_name(
        &self,
        req: &ShellExecRequest,
        container_name: Option<&str>,
    ) -> Vec<String> {
        let mount = format!("{}:/workspace:rw", req.workspace_dir.display());
        let workdir = match relative_posix_subpath(&req.workspace_dir, &req.cwd) {
            Some(rel) => format!("/workspace/{rel}"),
            None => "/workspace".to_owned(),
        };
        let mut args = vec!["run".to_owned(), "--rm".to_owned()];
        if let Some(name) = container_name {
            args.push("--name".to_owned());
            args.push(name.to_owned());
        }
        args.extend([
            "--read-only".to_owned(),
            "--cap-drop=ALL".to_owned(),
            "--pids-limit".to_owned(),
            "256".to_owned(),
            "--network".to_owned(),
            if self.allow_network {
                "bridge".to_owned()
            } else {
                "none".to_owned()
            },
            "-v".to_owned(),
            mount,
            "-w".to_owned(),
            workdir,
        ]);
        for (k, v) in &req.env {
            args.push("-e".to_owned());
            args.push(format!("{k}={v}"));
        }
        args.push(self.image.clone());
        args.push("sh".to_owned());
        args.push("-c".to_owned());
        args.push(req.command.clone());
        args
    }

    async fn check_runtime_available(
        &self,
        budget: Duration,
        command: &str,
        total_timeout_ms: u64,
    ) -> Result<(), ToolsError> {
        let mut child = Command::new(&self.runtime)
            .arg("info")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|err| ToolsError::BackendUnavailable {
                backend: self.runtime.clone(),
                reason: format!(
                    "container runtime `{}` not found or could not start: {err}",
                    self.runtime
                ),
            })?;
        let mut stderr_pipe = child.stderr.take();
        let status = match timeout(budget, child.wait()).await {
            Ok(Ok(status)) => status,
            Ok(Err(err)) => {
                return Err(ToolsError::BackendUnavailable {
                    backend: self.runtime.clone(),
                    reason: format!(
                        "container runtime `{}` availability check failed: {err}",
                        self.runtime
                    ),
                });
            }
            Err(_) => {
                if let Some(pid) = child.id() {
                    crate::process::kill_process_tree_async(pid).await;
                }
                let _ = child.kill().await;
                let _ = child.wait().await;
                return Err(ToolsError::Timeout {
                    command: command.to_owned(),
                    timeout_ms: total_timeout_ms,
                });
            }
        };
        if !status.success() {
            let mut stderr_bytes = Vec::new();
            if let Some(pipe) = stderr_pipe.as_mut() {
                let _ = timeout(Duration::from_secs(1), pipe.read_to_end(&mut stderr_bytes)).await;
            }
            let stderr = String::from_utf8_lossy(&stderr_bytes).trim().to_owned();
            return Err(ToolsError::BackendUnavailable {
                backend: self.runtime.clone(),
                reason: if stderr.is_empty() {
                    format!("container daemon `{}` is not running", self.runtime)
                } else {
                    stderr
                },
            });
        }
        Ok(())
    }

    async fn force_remove_container(&self, container_name: &str) {
        let mut cmd = Command::new(&self.runtime);
        cmd.args(["rm", "-f", container_name])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        if let Ok(mut child) = cmd.spawn() {
            let _ = timeout(Duration::from_secs(5), child.wait()).await;
        }
    }
}

#[async_trait]
impl ExecutionBackend for ContainerBackend {
    fn name(&self) -> &str {
        &self.runtime
    }

    async fn execute(&self, req: &ShellExecRequest) -> Result<ShellRawOutput, ToolsError> {
        let total_timeout_ms = u64::try_from(req.timeout.as_millis()).unwrap_or(u64::MAX);
        let deadline = Instant::now() + req.timeout;
        self.check_runtime_available(req.timeout, &req.command, total_timeout_ms)
            .await?;

        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(ToolsError::Timeout {
                command: req.command.clone(),
                timeout_ms: total_timeout_ms,
            });
        }

        let container_name = format!("darkhorse-{}", Uuid::new_v4().simple());
        let mut scoped_req = req.clone();
        scoped_req.timeout = remaining;
        let mut cmd = Command::new(&self.runtime);
        cmd.args(self.build_args_with_name(&scoped_req, Some(&container_name)));
        match run_bounded_command(cmd, &scoped_req).await {
            Err(ToolsError::Timeout { command, .. }) => {
                self.force_remove_container(&container_name).await;
                Err(ToolsError::Timeout {
                    command,
                    timeout_ms: total_timeout_ms,
                })
            }
            other => other,
        }
    }
}
