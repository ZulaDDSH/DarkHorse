use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use crate::error::DesktopError;

#[derive(Debug)]
pub struct LocalHarness {
    child: Child,
}

impl LocalHarness {
    pub fn spawn(harness_url: &str, workspace: Option<&Path>) -> Result<Self, DesktopError> {
        let address = socket_address(harness_url)?;
        let binary = harness_binary();
        let mut command = Command::new(&binary);
        command.args(["serve", "--ws", &address]);
        if let Some(workspace) = workspace {
            command.arg("--workspace").arg(workspace);
        }
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit());
        let child = command
            .spawn()
            .map_err(|source| DesktopError::HarnessSpawn {
                binary: binary.display().to_string(),
                source,
            })?;
        Ok(Self { child })
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }
}

impl Drop for LocalHarness {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn socket_address(url: &str) -> Result<String, DesktopError> {
    let without_scheme = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = without_scheme.split('/').next().unwrap_or(without_scheme);
    if authority.is_empty() || !authority.contains(':') {
        return Err(DesktopError::InvalidHarnessUrl {
            url: url.to_owned(),
        });
    }
    Ok(authority.to_owned())
}

fn harness_binary() -> PathBuf {
    let sibling = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .map(|dir| dir.join(format!("darkhorse{}", std::env::consts::EXE_SUFFIX)));
    match sibling {
        Some(path) if path.is_file() => path,
        _ => PathBuf::from("darkhorse"),
    }
}
