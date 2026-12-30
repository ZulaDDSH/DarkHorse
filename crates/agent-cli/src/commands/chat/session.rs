use std::sync::Arc;

use agent_harness::HarnessRuntime;
use agent_protocol::{ThreadCreateParams, ThreadId, ThreadListParams, TurnId};
use anyhow::{Result, bail};
use tokio::task::JoinHandle;

use super::command::{ChatCommand, help_lines};

/// The runtime, the current thread and the model shared by the line and full-screen chats.
pub(crate) struct ChatSession {
    runtime: Arc<HarnessRuntime>,
    thread_id: ThreadId,
    model: Option<String>,
}

impl ChatSession {
    pub(crate) fn open(
        runtime: Arc<HarnessRuntime>,
        thread: Option<&str>,
        model: Option<String>,
    ) -> Result<Self> {
        let thread_id = match thread {
            Some(existing) => {
                let tid = ThreadId::new(existing.to_owned());
                let _ = runtime.resume_thread(&tid)?;
                tid
            }
            None => {
                runtime
                    .create_thread(ThreadCreateParams {
                        title: Some("interactive chat".to_owned()),
                        workspace_dir: Some(
                            runtime
                                .config()
                                .workspace_dir
                                .to_string_lossy()
                                .into_owned(),
                        ),
                        model: model.clone(),
                        session_id: None,
                    })?
                    .thread_id
            }
        };
        Ok(Self {
            runtime,
            thread_id,
            model,
        })
    }

    pub(crate) fn runtime(&self) -> &Arc<HarnessRuntime> {
        &self.runtime
    }

    pub(crate) fn thread_id(&self) -> &ThreadId {
        &self.thread_id
    }

    pub(crate) fn model_label(&self) -> String {
        self.runtime.config().default_model.clone()
    }

    /// Runs one turn on the current thread and waits for the reply.
    pub(crate) async fn run_turn(&self, prompt: String) -> Result<String> {
        run_turn_on(&self.runtime, &self.thread_id, prompt, self.model.clone()).await
    }

    /// Starts one turn in the background so a front end can keep drawing while it streams.
    pub(crate) fn spawn_turn(&self, prompt: String) -> JoinHandle<Result<String>> {
        let runtime = Arc::clone(&self.runtime);
        let thread_id = self.thread_id.clone();
        let model = self.model.clone();
        tokio::spawn(async move { run_turn_on(&runtime, &thread_id, prompt, model).await })
    }

    /// Runs a slash command and returns the lines to show. Errors come back as `error:` lines.
    pub(crate) fn execute_command(&mut self, command: &ChatCommand) -> Vec<String> {
        match command {
            ChatCommand::Threads => self.thread_lines(),
            ChatCommand::Resume(id) => match self.resume(id) {
                Ok(()) => vec![format!("Resumed thread {}", self.thread_id)],
                Err(err) => vec![format!("error: {err}")],
            },
            ChatCommand::Status => vec![format!(
                "thread={} model={} workspace={}",
                self.thread_id,
                self.runtime.config().default_model,
                self.runtime.config().workspace_dir.display()
            )],
            ChatCommand::Help => help_lines(),
            ChatCommand::Exit | ChatCommand::Prompt(_) => Vec::new(),
        }
    }

    fn resume(&mut self, id: &str) -> Result<()> {
        let id = id.trim();
        if id.is_empty() {
            bail!("usage: /resume <thread-id>");
        }
        let (summary, _) = self.runtime.resume_thread(&ThreadId::new(id.to_owned()))?;
        self.thread_id = summary.thread_id;
        Ok(())
    }

    fn thread_lines(&self) -> Vec<String> {
        let params = ThreadListParams {
            limit: Some(20),
            cursor: None,
        };
        match self.runtime.list_threads(&params) {
            Ok(threads) => threads
                .iter()
                .map(|thread| {
                    format!(
                        "  {}  {}  (turns: {})",
                        thread.thread_id,
                        thread.title.as_deref().unwrap_or("<untitled>"),
                        thread.turn_count
                    )
                })
                .collect(),
            Err(err) => vec![format!("error: {err}")],
        }
    }
}

async fn run_turn_on(
    runtime: &HarnessRuntime,
    thread_id: &ThreadId,
    prompt: String,
    model: Option<String>,
) -> Result<String> {
    let turn_id = TurnId::new_v4();
    let reply = Box::pin(runtime.run_turn(thread_id, &turn_id, prompt, model)).await?;
    Ok(reply)
}
