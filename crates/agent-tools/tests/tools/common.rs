use std::path::Path;
use std::process::Command;

use agent_core::ToolContext;
use agent_protocol::{ThreadId, TurnId};

pub(crate) fn make_ctx(dir: &Path) -> ToolContext {
    ToolContext::new(dir.to_path_buf(), ThreadId::new_v4(), TurnId::new_v4())
}

pub(crate) fn run_git_sync(dir: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git command should spawn");
    assert!(
        output.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );
}
