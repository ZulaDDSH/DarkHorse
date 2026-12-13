use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use agent_core::truncate_head_tail;
use tokio::process::Command;

pub const DEFAULT_GATE_TIMEOUT: Duration = Duration::from_secs(300);

pub const MAX_GATE_OUTPUT_BYTES: usize = 16 * 1024;

pub const MAX_GATE_OUTPUT_LINES: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateCommand {
    pub label: String,
    pub program: String,
    pub args: Vec<String>,
}

impl GateCommand {
    pub fn new(label: impl Into<String>, program: impl Into<String>, args: &[&str]) -> Self {
        Self {
            label: label.into(),
            program: program.into(),
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        }
    }

    pub fn cargo_fmt() -> Self {
        Self::new("cargo fmt", "cargo", &["fmt", "--all", "--", "--check"])
    }

    pub fn cargo_clippy() -> Self {
        Self::new(
            "cargo clippy",
            "cargo",
            &[
                "clippy",
                "--workspace",
                "--all-targets",
                "--",
                "-D",
                "warnings",
            ],
        )
    }

    pub fn cargo_test() -> Self {
        Self::new("cargo test", "cargo", &["test", "--workspace"])
    }

    pub fn workspace_defaults() -> Vec<Self> {
        vec![Self::cargo_fmt(), Self::cargo_clippy(), Self::cargo_test()]
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateCheck {
    pub label: String,
    pub success: bool,
    pub exit_code: Option<i32>,
    pub duration_ms: u64,
    pub output: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateReport {
    pub checks: Vec<GateCheck>,
    pub passed: bool,
}

impl GateReport {
    pub fn failed_count(&self) -> usize {
        self.checks.iter().filter(|check| !check.success).count()
    }

    pub fn failed_checks(&self) -> impl Iterator<Item = &GateCheck> {
        self.checks.iter().filter(|check| !check.success)
    }

    pub fn failure_summary(&self) -> Option<String> {
        let failed: Vec<String> = self
            .failed_checks()
            .map(|check| match check.exit_code {
                Some(code) => format!("{} (exit {code})", check.label),
                None => format!("{} (no exit code)", check.label),
            })
            .collect();
        if failed.is_empty() {
            None
        } else {
            Some(failed.join("; "))
        }
    }
}

#[derive(Debug, Clone)]
pub struct VerificationGate {
    commands: Vec<GateCommand>,
    timeout: Duration,
}

impl Default for VerificationGate {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

impl VerificationGate {
    pub fn new(commands: Vec<GateCommand>) -> Self {
        Self {
            commands,
            timeout: DEFAULT_GATE_TIMEOUT,
        }
    }

    pub fn workspace_defaults() -> Self {
        Self::new(GateCommand::workspace_defaults())
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    pub fn commands(&self) -> &[GateCommand] {
        &self.commands
    }

    pub async fn run(&self, cwd: &Path) -> GateReport {
        let mut checks = Vec::with_capacity(self.commands.len());
        let mut passed = true;

        for command in &self.commands {
            let check = self.run_one(command, cwd).await;
            if !check.success {
                passed = false;
            }
            checks.push(check);
        }

        GateReport { checks, passed }
    }

    async fn run_one(&self, command: &GateCommand, cwd: &Path) -> GateCheck {
        let started = Instant::now();
        let mut builder = Command::new(&command.program);
        builder
            .args(&command.args)
            .current_dir(cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        let (success, exit_code, raw_output) =
            match tokio::time::timeout(self.timeout, builder.output()).await {
                Ok(Ok(output)) => {
                    let mut combined = String::from_utf8_lossy(&output.stdout).into_owned();
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    if !stderr.trim().is_empty() {
                        if !combined.is_empty() {
                            combined.push('\n');
                        }
                        combined.push_str(&stderr);
                    }
                    (output.status.success(), output.status.code(), combined)
                }
                Ok(Err(err)) => (
                    false,
                    None,
                    format!("failed to spawn `{}`: {err}", command.program),
                ),
                Err(_) => (
                    false,
                    None,
                    format!(
                        "`{}` timed out after {} ms",
                        command.label,
                        u64::try_from(self.timeout.as_millis()).unwrap_or(u64::MAX)
                    ),
                ),
            };

        let truncated =
            truncate_head_tail(&raw_output, MAX_GATE_OUTPUT_BYTES, MAX_GATE_OUTPUT_LINES);

        GateCheck {
            label: command.label.clone(),
            success,
            exit_code,
            duration_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            output: truncated.content,
        }
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn failing_command_reports_failure_without_erroring() {
        let gate = VerificationGate::new(vec![GateCommand::new(
            "missing binary",
            "darkhorse-definitely-not-a-real-binary",
            &[],
        )]);
        let report = gate.run(Path::new(".")).await;
        assert!(!report.passed);
        assert_eq!(report.failed_count(), 1);
        assert!(!report.checks[0].success);
    }

    #[test]
    fn failure_summary_names_only_failed_checks() {
        let report = GateReport {
            passed: false,
            checks: vec![
                GateCheck {
                    label: "cargo fmt".to_owned(),
                    success: true,
                    exit_code: Some(0),
                    duration_ms: 5,
                    output: String::new(),
                },
                GateCheck {
                    label: "cargo clippy".to_owned(),
                    success: false,
                    exit_code: Some(101),
                    duration_ms: 9,
                    output: "error: unused import".to_owned(),
                },
                GateCheck {
                    label: "cargo test".to_owned(),
                    success: false,
                    exit_code: None,
                    duration_ms: 2,
                    output: "failed to spawn `cargo`".to_owned(),
                },
            ],
        };
        assert_eq!(report.failed_count(), 2);
        assert_eq!(
            report.failure_summary().as_deref(),
            Some("cargo clippy (exit 101); cargo test (no exit code)")
        );
    }

    #[test]
    fn passing_report_has_no_failure_summary() {
        let report = GateReport {
            passed: true,
            checks: Vec::new(),
        };
        assert!(report.failure_summary().is_none());
    }

    #[tokio::test]
    async fn empty_gate_passes_vacuously() {
        let gate = VerificationGate::default();
        let report = gate.run(Path::new(".")).await;
        assert!(report.passed);
        assert_eq!(report.checks.len(), 0);
    }
}
