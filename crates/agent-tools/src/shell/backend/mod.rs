pub mod container;
pub mod local;
pub mod ssh;

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use agent_protocol::ExecutionBackendConfig;
use async_trait::async_trait;

use crate::error::ToolsError;

pub use container::ContainerBackend;
pub use local::LocalBackend;
pub use ssh::SshBackend;

#[derive(Debug, Clone)]
pub struct DynamicBackend {
    inner: Arc<RwLock<Arc<dyn ExecutionBackend>>>,
}

impl DynamicBackend {
    pub fn new(backend: Arc<dyn ExecutionBackend>) -> Self {
        Self {
            inner: Arc::new(RwLock::new(backend)),
        }
    }

    pub fn from_config(config: &ExecutionBackendConfig) -> Result<Self, ToolsError> {
        Ok(Self::new(backend_from_config(config)?))
    }

    pub fn set_config(&self, config: &ExecutionBackendConfig) -> Result<(), ToolsError> {
        let next = backend_from_config(config)?;
        let mut guard = self
            .inner
            .write()
            .map_err(|_| ToolsError::BackendUnavailable {
                backend: "dynamic".to_owned(),
                reason: "execution backend lock poisoned".to_owned(),
            })?;
        *guard = next;
        Ok(())
    }

    pub fn current(&self) -> Arc<dyn ExecutionBackend> {
        self.inner.read().map_or_else(
            |_| Arc::new(LocalBackend) as Arc<dyn ExecutionBackend>,
            |guard| Arc::clone(&guard),
        )
    }
}

#[async_trait]
impl ExecutionBackend for DynamicBackend {
    fn name(&self) -> &'static str {
        "dynamic"
    }

    async fn execute(&self, req: &ShellExecRequest) -> Result<ShellRawOutput, ToolsError> {
        let backend = self.current();
        backend.execute(req).await
    }
}

pub(crate) fn relative_posix_subpath(workspace_dir: &Path, cwd: &Path) -> Option<String> {
    let rel = cwd
        .strip_prefix(workspace_dir)
        .ok()
        .map(Path::to_path_buf)
        .or_else(|| {
            let canon_ws = workspace_dir.canonicalize().ok()?;
            let canon_cwd = cwd.canonicalize().ok()?;
            canon_cwd
                .strip_prefix(&canon_ws)
                .ok()
                .map(Path::to_path_buf)
        })?;
    let parts: Vec<String> = rel
        .components()
        .filter_map(|c| match c {
            Component::Normal(seg) => Some(seg.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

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
