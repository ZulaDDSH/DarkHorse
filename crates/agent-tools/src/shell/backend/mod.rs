pub mod container;
pub mod local;
pub mod ssh;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use agent_protocol::ExecutionBackendConfig;
use async_trait::async_trait;

use crate::error::ToolsError;

pub use container::ContainerBackend;
pub use local::LocalBackend;
pub use ssh::SshBackend;

#[derive(Debug, Clone)]
pub struct ShellExecRequest {
    pub command: String,
    pub workspace_dir: PathBuf,
    pub cwd: PathBuf,
    pub env: BTreeMap<String, String>,
    pub timeout: Duration,
}

#[derive(Debug, Clone)]
pub struct ShellRawOutput {
    pub exit_code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub stdout_overflow: bool,
    pub stderr_overflow: bool,
}

#[async_trait]
pub trait ExecutionBackend: Send + Sync + std::fmt::Debug {
    fn name(&self) -> &str;
    async fn execute(&self, req: &ShellExecRequest) -> Result<ShellRawOutput, ToolsError>;
}

pub fn backend_from_config(
    config: &ExecutionBackendConfig,
) -> Result<Arc<dyn ExecutionBackend>, ToolsError> {
    match config {
        ExecutionBackendConfig::Local => Ok(Arc::new(LocalBackend)),
        ExecutionBackendConfig::Container {
            runtime,
            image,
            allow_network,
        } => Ok(Arc::new(ContainerBackend::new(
            runtime.clone(),
            image.clone(),
            *allow_network,
        ))),
        ExecutionBackendConfig::Ssh {
            host,
            user,
            port,
            identity_file,
            remote_workspace,
        } => Ok(Arc::new(SshBackend::new(
            host,
            user.clone(),
            *port,
            identity_file.clone(),
            remote_workspace,
        )?)),
        _ => Err(ToolsError::BackendUnavailable {
            backend: "unknown".to_owned(),
            reason: "unsupported execution backend configuration".to_owned(),
        }),
    }
}
