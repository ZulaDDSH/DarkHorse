use async_trait::async_trait;
use tokio::process::Command;

use crate::error::ToolsError;
use crate::shell::backend::local::run_bounded_command;
use crate::shell::backend::{
    ExecutionBackend, ShellExecRequest, ShellRawOutput, relative_posix_subpath,
};

#[derive(Debug, Clone)]
pub struct SshBackend {
    host: String,
    user: Option<String>,
    port: Option<u16>,
    identity_file: Option<String>,
    remote_workspace: String,
}

fn is_valid_env_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn shell_single_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

impl SshBackend {
    pub fn new(
        host: &str,
        user: Option<String>,
        port: Option<u16>,
        identity_file: Option<String>,
        remote_workspace: &str,
    ) -> Result<Self, ToolsError> {
        if host.trim().is_empty() {
            return Err(ToolsError::BackendUnavailable {
                backend: "ssh".to_owned(),
                reason: "SSH host is not configured".to_owned(),
            });
        }
        if remote_workspace.trim().is_empty() {
            return Err(ToolsError::BackendUnavailable {
                backend: "ssh".to_owned(),
                reason: "SSH remote_workspace is not configured".to_owned(),
            });
        }
        Ok(Self {
            host: host.trim().to_owned(),
            user: user.map(|u| u.trim().to_owned()).filter(|u| !u.is_empty()),
            port,
            identity_file: identity_file
                .map(|p| p.trim().to_owned())
                .filter(|p| !p.is_empty()),
            remote_workspace: remote_workspace.trim().to_owned(),
        })
    }

    pub fn try_build_args(&self, req: &ShellExecRequest) -> Result<Vec<String>, ToolsError> {
        let mut args = vec![
            "-o".to_owned(),
            "BatchMode=yes".to_owned(),
            "-o".to_owned(),
            "ConnectTimeout=10".to_owned(),
        ];
        if let Some(port) = self.port {
            args.push("-p".to_owned());
            args.push(port.to_string());
        }
        if let Some(identity) = &self.identity_file {
            args.push("-i".to_owned());
            args.push(identity.clone());
        }
        let target = match &self.user {
            Some(user) => format!("{user}@{}", self.host),
            None => self.host.clone(),
        };
        args.push(target);

        let remote_dir = match relative_posix_subpath(&req.workspace_dir, &req.cwd) {
            Some(rel) => {
                let base = self.remote_workspace.trim_end_matches('/');
                if base.is_empty() {
                    format!("/{rel}")
                } else {
                    format!("{base}/{rel}")
                }
            }
            None => self.remote_workspace.clone(),
        };
        let quoted_dir = shell_single_quote(&remote_dir);

        let remote_cmd = if req.env.is_empty() {
            format!("cd {quoted_dir} && {}", req.command)
        } else {
            let mut exports = Vec::with_capacity(req.env.len());
            for (k, v) in &req.env {
                if !is_valid_env_name(k) {
                    return Err(ToolsError::InvalidInput(format!(
                        "invalid environment variable name `{k}`"
                    )));
                }
                exports.push(format!("{k}={}", shell_single_quote(v)));
            }
            format!(
                "cd {quoted_dir} && export {} && {}",
                exports.join(" "),
                req.command
            )
        };
        args.push(remote_cmd);
        Ok(args)
    }

    pub fn build_args(&self, req: &ShellExecRequest) -> Vec<String> {
        self.try_build_args(req).unwrap_or_default()
    }
}

#[async_trait]
impl ExecutionBackend for SshBackend {
    fn name(&self) -> &'static str {
        "ssh"
    }

    async fn execute(&self, req: &ShellExecRequest) -> Result<ShellRawOutput, ToolsError> {
        let mut cmd = Command::new("ssh");
        cmd.args(self.try_build_args(req)?);
        let output = run_bounded_command(cmd, req)
            .await
            .map_err(|err| match err {
                ToolsError::Io(io_err) => ToolsError::BackendUnavailable {
                    backend: "ssh".to_owned(),
                    reason: format!("failed to invoke ssh client: {io_err}"),
                },
                other => other,
            })?;
        if output.exit_code == Some(255) {
            let reason = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            return Err(ToolsError::BackendUnavailable {
                backend: "ssh".to_owned(),
                reason: if reason.is_empty() {
                    format!("SSH host `{}` unreachable", self.host)
                } else {
                    reason
                },
            });
        }
        Ok(output)
    }
}
