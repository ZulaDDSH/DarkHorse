use std::process::Stdio;

use async_trait::async_trait;
use tokio::process::Command;

use crate::error::ToolsError;
use crate::shell::backend::local::run_bounded_command;
use crate::shell::backend::{ExecutionBackend, ShellExecRequest, ShellRawOutput};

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
        let mount = format!("{}:/workspace:rw", req.workspace_dir.display());
        let mut args = vec![
            "run".to_owned(),
            "--rm".to_owned(),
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
            "/workspace".to_owned(),
        ];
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

    async fn check_runtime_available(&self) -> Result<(), ToolsError> {
        let output = Command::new(&self.runtime)
            .arg("info")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .await
            .map_err(|err| ToolsError::BackendUnavailable {
                backend: self.runtime.clone(),
                reason: format!(
                    "container runtime `{}` not found or could not start: {err}",
                    self.runtime
                ),
            })?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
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
}

#[async_trait]
impl ExecutionBackend for ContainerBackend {
    fn name(&self) -> &str {
        &self.runtime
    }

    async fn execute(&self, req: &ShellExecRequest) -> Result<ShellRawOutput, ToolsError> {
        self.check_runtime_available().await?;
        let mut cmd = Command::new(&self.runtime);
        cmd.args(self.build_args(req));
        run_bounded_command(cmd, req).await
    }
}
