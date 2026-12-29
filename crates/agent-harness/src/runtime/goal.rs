use std::sync::Arc;

use agent_core::{ChatMessage, CompletionRequest, MessageRole, SessionRecord, StreamEvent};
use agent_protocol::{GoalStartParams, GoalStartResult, HarnessEvent, ThreadId, TurnId};
use chrono::Utc;
use futures_util::StreamExt as _;
use serde::Deserialize;
use tokio::sync::watch;
use tracing::warn;

use crate::error::HarnessError;

use super::HarnessRuntime;

const DEFAULT_GOAL_MAX_ITERATIONS: u32 = 12;
const MAX_GOAL_ITERATIONS: u32 = 50;
const BUSY_THREAD_POLL: std::time::Duration = std::time::Duration::from_millis(100);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GoalReviewDecision {
    pub complete: bool,
    pub summary: String,
    pub follow_up_prompt: String,
}

#[derive(Debug, Deserialize)]
struct RawReviewJson {
    #[serde(default)]
    complete: bool,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    follow_up_prompt: String,
}

pub(crate) fn parse_goal_review_json(raw: &str, goal: &str) -> GoalReviewDecision {
    let trimmed = raw.trim();
    let candidate = extract_json_object(trimmed).unwrap_or(trimmed);

    if let Ok(parsed) = serde_json::from_str::<RawReviewJson>(candidate) {
        let summary = if parsed.summary.trim().is_empty() {
            if parsed.complete {
                "Goal verified complete.".to_owned()
            } else {
                "Remaining work identified.".to_owned()
            }
        } else {
            parsed.summary.trim().to_owned()
        };

        let follow_up_prompt = if parsed.follow_up_prompt.trim().is_empty() {
            default_follow_up_prompt(goal, &summary)
        } else {
            parsed.follow_up_prompt.trim().to_owned()
        };

        return GoalReviewDecision {
            complete: parsed.complete,
            summary,
            follow_up_prompt,
        };
    }

    let summary = "Reviewer output was not structured JSON; continuing verification.".to_owned();
    GoalReviewDecision {
        complete: false,
        summary: summary.clone(),
        follow_up_prompt: default_follow_up_prompt(goal, &summary),
    }
}

fn extract_json_object(text: &str) -> Option<&str> {
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    if end > start {
        Some(&text[start..=end])
    } else {
        None
    }
}

fn default_follow_up_prompt(goal: &str, summary: &str) -> String {
    format!(
        "Continue working toward full completion of the goal: {goal}\n\nReview note: {summary}\n\nInspect what is still missing or unverified, finish the remaining implementation, run all relevant tests/checks, and confirm everything passes."
    )
}

async fn wait_for_stop(stop_rx: &mut watch::Receiver<bool>) {
    if *stop_rx.borrow() {
        return;
    }
    while stop_rx.changed().await.is_ok() {
        if *stop_rx.borrow() {
            return;
        }
    }
    std::future::pending::<()>().await;
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut out: String = text.chars().take(max_chars).collect();
    if text.chars().count() > max_chars {
        out.push_str("...[truncated]");
    }
    out
}

impl HarnessRuntime {
    pub fn start_goal(
        self: &Arc<Self>,
        params: GoalStartParams,
    ) -> Result<GoalStartResult, HarnessError> {
        let goal = params.goal.trim().to_owned();
        if goal.is_empty() {
            return Err(HarnessError::InvalidState(
                "goal objective cannot be empty".to_owned(),
            ));
        }

        if let Some(enabled) = params.team_mode {
            self.set_thread_team_mode(&params.thread_id, enabled);
        }
        if let Some(window) = params.context_window {
            self.set_thread_context_window(&params.thread_id, Some(window));
        }

        let max_iterations = params
            .max_iterations
            .unwrap_or(DEFAULT_GOAL_MAX_ITERATIONS)
            .clamp(1, MAX_GOAL_ITERATIONS);
        let goal_id = format!("goal-{}", uuid::Uuid::new_v4());
        let (stop_tx, stop_rx) = watch::channel(false);

        // Only replace a running goal: stop_goal also cancels the thread's turns.
        let replacing = self
            .active_goals
            .lock()
            .is_ok_and(|guard| guard.contains_key(&params.thread_id));
        if replacing {
            let _ = self.stop_goal(&params.thread_id);
        }
        {
            let mut guard = self
                .active_goals
                .lock()
                .map_err(|_| HarnessError::InvalidState("active_goals lock poisoned".to_owned()))?;
            guard.insert(params.thread_id.clone(), (goal_id.clone(), stop_tx));
        }

        let runtime = Arc::clone(self);
        let thread_id = params.thread_id.clone();
        let goal_id_for_task = goal_id.clone();
        tokio::spawn(async move {
            runtime
                .run_goal_loop(
                    thread_id,
                    goal_id_for_task,
                    goal,
                    params.model,
                    params.compact_at_tokens,
                    params.access_mode,
                    max_iterations,
                    stop_rx,
                )
                .await;
        });

        Ok(GoalStartResult {
            goal_id,
            thread_id: params.thread_id,
            max_iterations,
        })
    }

    pub fn stop_goal(&self, thread_id: &ThreadId) -> bool {
        let stopped = if let Ok(mut guard) = self.active_goals.lock() {
            if let Some((_, tx)) = guard.remove(thread_id) {
                let _ = tx.send(true);
                true
            } else {
                false
            }
        } else {
            false
        };

        let turns_to_cancel: Vec<TurnId> = self
            .active_turns
            .lock()
            .map(|guard| {
                guard
                    .iter()
                    .filter(|(_, (tid, _))| tid == thread_id)
                    .map(|(turn_id, _)| turn_id.clone())
                    .collect()
            })
            .unwrap_or_default();

        for turn_id in turns_to_cancel {
            let _ = self.cancel_turn(&turn_id);
        }

        stopped
    }

    /// Waits out a user turn on the thread; `None` means the goal was stopped first.
    async fn reserve_goal_turn(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        stop_rx: &mut watch::Receiver<bool>,
    ) -> Result<Option<watch::Receiver<bool>>, HarnessError> {
        loop {
            if *stop_rx.borrow() {
                return Ok(None);
            }
            if let Some(cancel_rx) = self.reserve_turn(thread_id, turn_id)? {
                return Ok(Some(cancel_rx));
            }
            tokio::select! {
                () = wait_for_stop(stop_rx) => return Ok(None),
                () = tokio::time::sleep(BUSY_THREAD_POLL) => {}
            }
        }
    }

    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    async fn run_goal_loop(
        &self,
        thread_id: ThreadId,
        goal_id: String,
        goal: String,
        model_override: Option<String>,
        compact_at_tokens: Option<u64>,
        access_mode: Option<agent_protocol::AccessMode>,
        max_iterations: u32,
        mut stop_rx: watch::Receiver<bool>,
    ) {
        let _ = self.event_tx.send(HarnessEvent::GoalStarted {
            thread_id: thread_id.clone(),
            goal_id: goal_id.clone(),
            goal: goal.clone(),
            max_iterations,
            started_at: Utc::now(),
        });

        let mut next_prompt = format!(
            "[GOAL MODE — AUTONOMOUS COMPLETION]\nGoal: {goal}\n\nWork autonomously until this goal is 100% complete and verified. Plan briefly, implement all required changes, run tests/checks, and clearly report what was completed and verified."
        );

        let mut completed_iterations: u32 = 0;

        for iteration in 1..=max_iterations {
            if *stop_rx.borrow() {
                self.emit_goal_stopped(
                    &thread_id,
                    &goal_id,
                    completed_iterations,
                    "Stopped by user".to_owned(),
                );
                self.cleanup_goal_handle(&thread_id, &goal_id);
                return;
            }

            let turn_id = TurnId::new_v4();
            let cancel_rx = match self
                .reserve_goal_turn(&thread_id, &turn_id, &mut stop_rx)
                .await
            {
                Ok(Some(cancel_rx)) => cancel_rx,
                not_reserved => {
                    let reason = match not_reserved {
                        Err(err) => format!("Turn failed: {err}"),
                        Ok(_) => "Stopped by user".to_owned(),
                    };
                    self.emit_goal_stopped(&thread_id, &goal_id, completed_iterations, reason);
                    self.cleanup_goal_handle(&thread_id, &goal_id);
                    return;
                }
            };
            let turn = self.run_reserved_turn(
                &thread_id,
                &turn_id,
                Some(next_prompt),
                model_override.clone(),
                compact_at_tokens,
                access_mode,
                None,
                cancel_rx,
            );
            tokio::pin!(turn);
            let turn_result = tokio::select! {
                biased;
                () = wait_for_stop(&mut stop_rx) => {
                    // A turn that already started must run its own cleanup (active_turns, terminal event).
                    if self.cancel_turn(&turn_id) {
                        let _ = turn.as_mut().await;
                    }
                    None
                }
                res = turn.as_mut() => Some(res),
            };
            let Some(turn_result) = turn_result else {
                self.emit_goal_stopped(
                    &thread_id,
                    &goal_id,
                    completed_iterations,
                    "Stopped by user".to_owned(),
                );
                self.cleanup_goal_handle(&thread_id, &goal_id);
                return;
            };

            completed_iterations = iteration;

            let assistant_output = match turn_result {
                Ok(text) => text,
                Err(HarnessError::TurnCancelled { .. }) => {
                    self.emit_goal_stopped(
                        &thread_id,
                        &goal_id,
                        completed_iterations,
                        "Stopped by user".to_owned(),
                    );
                    self.cleanup_goal_handle(&thread_id, &goal_id);
                    return;
                }
                Err(err) => {
                    warn!(error = %err, goal_id = %goal_id, "goal turn failed");
                    self.emit_goal_stopped(
                        &thread_id,
                        &goal_id,
                        completed_iterations,
                        format!("Turn failed: {err}"),
                    );
                    self.cleanup_goal_handle(&thread_id, &goal_id);
                    return;
                }
            };

            if *stop_rx.borrow() {
                self.emit_goal_stopped(
                    &thread_id,
                    &goal_id,
                    completed_iterations,
                    "Stopped by user".to_owned(),
                );
                self.cleanup_goal_handle(&thread_id, &goal_id);
                return;
            }

            let _ = self.event_tx.send(HarnessEvent::GoalReviewing {
                thread_id: thread_id.clone(),
                goal_id: goal_id.clone(),
                iteration,
                max_iterations,
                message: format!(
                    "Turn {iteration}/{max_iterations} stopped — reviewing progress against goal…"
                ),
            });

            let review_model = self
                .promote_and_resolve_turn_model(&thread_id, model_override.clone())
                .unwrap_or_else(|_| {
                    model_override
                        .clone()
                        .unwrap_or_else(|| self.config.default_model.clone())
                });

            let decision = match self
                .review_goal_progress(
                    &thread_id,
                    &goal,
                    &review_model,
                    &assistant_output,
                    &mut stop_rx,
                )
                .await
            {
                Ok(dec) => dec,
                Err(err) => {
                    warn!(error = %err, goal_id = %goal_id, "goal review step failed");
                    self.emit_goal_stopped(
                        &thread_id,
                        &goal_id,
                        completed_iterations,
                        format!("Goal review failed: {err}"),
                    );
                    self.cleanup_goal_handle(&thread_id, &goal_id);
                    return;
                }
            };

            if *stop_rx.borrow() {
                self.emit_goal_stopped(
                    &thread_id,
                    &goal_id,
                    completed_iterations,
                    "Stopped by user".to_owned(),
                );
                self.cleanup_goal_handle(&thread_id, &goal_id);
                return;
            }

            if decision.complete {
                let _ = self.event_tx.send(HarnessEvent::GoalCompleted {
                    thread_id: thread_id.clone(),
                    goal_id: goal_id.clone(),
                    iterations: completed_iterations,
                    summary: decision.summary,
                    completed_at: Utc::now(),
                });
                self.cleanup_goal_handle(&thread_id, &goal_id);
                return;
            }

            if iteration >= max_iterations {
                self.emit_goal_stopped(
                    &thread_id,
                    &goal_id,
                    completed_iterations,
                    format!(
                        "Reached max iterations ({max_iterations}). Last review: {}",
                        decision.summary
                    ),
                );
                self.cleanup_goal_handle(&thread_id, &goal_id);
                return;
            }

            let next_iter = iteration.saturating_add(1);
            let _ = self.event_tx.send(HarnessEvent::GoalFollowUpSent {
                thread_id: thread_id.clone(),
                goal_id: goal_id.clone(),
                iteration: next_iter,
                max_iterations,
                prompt: decision.follow_up_prompt.clone(),
            });

            next_prompt = format!(
                "[GOAL FOLLOW-UP {next_iter}/{max_iterations}]\nReview summary: {}\n\nNext action:\n{}",
                decision.summary, decision.follow_up_prompt
            );
        }

        self.cleanup_goal_handle(&thread_id, &goal_id);
    }

    async fn review_goal_progress(
        &self,
        thread_id: &ThreadId,
        goal: &str,
        model: &str,
        latest_output: &str,
        stop_rx: &mut watch::Receiver<bool>,
    ) -> Result<GoalReviewDecision, HarnessError> {
        let mut transcript_lines = Vec::new();
        if let Ok(records) = self.sessions.load(thread_id) {
            let messages: Vec<ChatMessage> = records
                .into_iter()
                .filter_map(|rec| match rec {
                    SessionRecord::Message(msg) => Some(msg),
                    _ => None,
                })
                .collect();
            let start = messages.len().saturating_sub(14);
            for msg in &messages[start..] {
                let role_label = match msg.role {
                    MessageRole::User => "USER",
                    MessageRole::Assistant => "ASSISTANT",
                    MessageRole::Tool => "TOOL",
                    MessageRole::System => "SYSTEM",
                    _ => "OTHER",
                };
                transcript_lines.push(format!(
                    "[{role_label}]: {}",
                    truncate_chars(&msg.content, 1_000)
                ));
            }
        }

        let thread_workspace = self.resolve_thread_workspace(thread_id);
        let review_system = format!(
            "Working directory: {}\n\nYou are a strict autonomous goal-completion reviewer. Inspect the goal and the work done so far. Decide whether the goal is genuinely 100% complete and verified, or whether more work/testing/fixing is still needed. Respond ONLY with a single JSON object (no markdown fences) with keys: {{\"complete\": boolean, \"summary\": string, \"follow_up_prompt\": string}}. If complete is false, follow_up_prompt MUST be a concrete, actionable prompt telling the agent exactly what to do next to finish the goal.",
            thread_workspace.display()
        );

        let review_user = format!(
            "{review_system}\n\nORIGINAL GOAL:\n{goal}\n\nRECENT TRANSCRIPT:\n{}\n\nLATEST ASSISTANT OUTPUT:\n{}\n\nReturn strict JSON now.",
            transcript_lines.join("\n\n"),
            truncate_chars(latest_output, 1_500)
        );

        let req = CompletionRequest {
            model: model.to_owned(),
            system: Some(review_system),
            messages: vec![ChatMessage::user(review_user)],
            tools: Vec::new(),
            max_tokens: Some(800),
            temperature: Some(0.1),
            reasoning_effort: None,
            session_id: None,
            access_mode: Some(agent_protocol::AccessMode::ReadOnly),
        };

        let mut stream = tokio::select! {
            biased;
            () = wait_for_stop(stop_rx) => {
                return Ok(GoalReviewDecision {
                    complete: false,
                    summary: "Stopped by user".to_owned(),
                    follow_up_prompt: String::new(),
                });
            }
            res = self.provider.stream_completion(req) => res?,
        };
        let mut raw = String::new();
        loop {
            let next_item = tokio::select! {
                biased;
                () = wait_for_stop(stop_rx) => {
                    return Ok(GoalReviewDecision {
                        complete: false,
                        summary: "Stopped by user".to_owned(),
                        follow_up_prompt: String::new(),
                    });
                }
                item = stream.next() => item,
            };
            let Some(item) = next_item else {
                break;
            };
            if let StreamEvent::TextDelta(delta) = item? {
                raw.push_str(&delta);
            }
        }

        Ok(parse_goal_review_json(&raw, goal))
    }

    fn emit_goal_stopped(
        &self,
        thread_id: &ThreadId,
        goal_id: &str,
        iterations: u32,
        reason: String,
    ) {
        let _ = self.event_tx.send(HarnessEvent::GoalStopped {
            thread_id: thread_id.clone(),
            goal_id: goal_id.to_owned(),
            iterations,
            reason,
            stopped_at: Utc::now(),
        });
    }

    fn cleanup_goal_handle(&self, thread_id: &ThreadId, goal_id: &str) {
        if let Ok(mut guard) = self.active_goals.lock() {
            let matches = guard
                .get(thread_id)
                .is_some_and(|(active_id, _)| active_id == goal_id);
            if matches {
                guard.remove(thread_id);
            }
        }
    }

    pub async fn enhance_prompt(
        &self,
        prompt: &str,
        model_override: Option<&str>,
    ) -> Result<String, HarnessError> {
        let trimmed = prompt.trim();
        if trimmed.is_empty() {
            return Err(HarnessError::InvalidState(
                "prompt cannot be empty".to_owned(),
            ));
        }

        let model = model_override
            .map(str::trim)
            .filter(|m| !m.is_empty())
            .unwrap_or(&self.config.default_model)
            .to_owned();

        let system = "You are a concise, expert prompt enhancer for an AI coding assistant. Rewrite the user's draft prompt so it is crystal clear, specific, structured, and actionable while preserving 100% of their original intent and any @file mentions or constraints. Return ONLY the improved prompt text with no preamble, no quotes, and no explanation.";

        let user_prompt = format!(
            "Rewrite and improve the following draft prompt for a coding assistant. Fix typos, clarify intent, and make it structured and actionable while preserving all original intent and @file mentions. Do NOT answer the prompt or write code — output ONLY the improved prompt text with no preamble or quotes.\n\nDraft prompt:\n{trimmed}"
        );

        let req = CompletionRequest {
            model,
            system: Some(system.to_owned()),
            messages: vec![ChatMessage::user(user_prompt)],
            tools: Vec::new(),
            max_tokens: Some(1_024),
            temperature: Some(0.3),
            reasoning_effort: None,
            session_id: None,
            access_mode: Some(agent_protocol::AccessMode::ReadOnly),
        };

        let mut stream = self.provider.stream_completion(req).await?;
        let mut out = String::new();
        let mut cut_off = false;
        while let Some(item) = stream.next().await {
            match item? {
                StreamEvent::TextDelta(delta) => out.push_str(&delta),
                StreamEvent::Finished {
                    stop_reason: Some(reason),
                } => cut_off |= agent_core::is_truncated_stop(&reason),
                _ => {}
            }
        }
        // A half-rewritten prompt is worse than the draft.
        if cut_off {
            return Ok(trimmed.to_owned());
        }

        let enhanced = out
            .trim()
            .trim_start_matches("```markdown")
            .trim_start_matches("```text")
            .trim_start_matches("```")
            .trim_end_matches("```")
            .trim()
            .to_owned();
        if enhanced.is_empty() {
            Ok(trimmed.to_owned())
        } else {
            Ok(enhanced)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use agent_core::{
        ContextCompactor, JsonlSessionStore, MockProvider, StreamEvent, ToolRegistry,
    };
    use agent_protocol::{GoalStartParams, HarnessEvent, ThreadCreateParams};

    use super::*;
    use crate::approval::ApprovalBroker;
    use crate::policy::{PolicyEngine, SandboxPolicy};
    use crate::runtime::HarnessConfig;

    #[test]
    fn parses_structured_and_fenced_review_json() {
        let fenced = "```json\n{\"complete\": false, \"summary\": \"Tests not run yet\", \"follow_up_prompt\": \"Run cargo test and fix any failures\"}\n```";
        let dec = parse_goal_review_json(fenced, "Ship feature");
        assert!(!dec.complete);
        assert_eq!(dec.summary, "Tests not run yet");
        assert_eq!(dec.follow_up_prompt, "Run cargo test and fix any failures");

        let done =
            "{\"complete\": true, \"summary\": \"All tests passed\", \"follow_up_prompt\": \"\"}";
        let dec_done = parse_goal_review_json(done, "Ship feature");
        assert!(dec_done.complete);
        assert_eq!(dec_done.summary, "All tests passed");
    }

    #[tokio::test]
    async fn goal_loop_reviews_sends_follow_up_and_completes()
    -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let provider = Arc::new(MockProvider::new(vec![
            vec![Ok(StreamEvent::TextDelta(
                "Implemented step 1, still need tests.".to_owned(),
            ))],
            vec![Ok(StreamEvent::TextDelta(
                r#"{"complete": false, "summary": "Missing tests", "follow_up_prompt": "Write and run unit tests for step 1"}"#.to_owned(),
            ))],
            vec![Ok(StreamEvent::TextDelta(
                "Added unit tests and verified all pass.".to_owned(),
            ))],
            vec![Ok(StreamEvent::TextDelta(
                r#"{"complete": true, "summary": "Implementation and tests verified", "follow_up_prompt": ""}"#.to_owned(),
            ))],
        ]));

        let policy = PolicyEngine::new(SandboxPolicy::workspace_default(tmp.path().to_path_buf()))?;
        let runtime = Arc::new(HarnessRuntime::new(
            provider.clone(),
            Arc::new(ToolRegistry::new()),
            Arc::new(policy),
            Arc::new(ApprovalBroker::default()),
            JsonlSessionStore::new(tmp.path().join("sessions")),
            ContextCompactor::new(32_000, 8),
            HarnessConfig::new(tmp.path().to_path_buf(), "test-model"),
        ));

        let thread = runtime.create_thread(ThreadCreateParams::default())?;
        let mut rx = runtime.subscribe();

        let started = runtime.start_goal(GoalStartParams {
            thread_id: thread.thread_id.clone(),
            goal: "Build and test feature X".to_owned(),
            model: Some("test-model".to_owned()),
            compact_at_tokens: None,
            access_mode: None,
            max_iterations: Some(5),
            team_mode: None,
            context_window: None,
        })?;

        let mut saw_started = false;
        let mut saw_reviewing = 0u32;
        let mut saw_follow_up = false;
        let mut saw_completed = false;

        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while tokio::time::Instant::now() < deadline {
            match tokio::time::timeout(Duration::from_millis(500), rx.recv()).await {
                Ok(Ok(HarnessEvent::GoalStarted { goal_id, .. })) if goal_id == started.goal_id => {
                    saw_started = true;
                }
                Ok(Ok(HarnessEvent::GoalReviewing { goal_id, .. }))
                    if goal_id == started.goal_id =>
                {
                    saw_reviewing = saw_reviewing.saturating_add(1);
                }
                Ok(Ok(HarnessEvent::GoalFollowUpSent {
                    goal_id, prompt, ..
                })) if goal_id == started.goal_id => {
                    assert!(prompt.contains("Write and run unit tests"));
                    saw_follow_up = true;
                }
                Ok(Ok(HarnessEvent::GoalCompleted {
                    goal_id,
                    iterations,
                    summary,
                    ..
                })) if goal_id == started.goal_id => {
                    assert_eq!(iterations, 2);
                    assert_eq!(summary, "Implementation and tests verified");
                    saw_completed = true;
                    break;
                }
                _ => {}
            }
        }

        assert!(saw_started);
        assert_eq!(saw_reviewing, 2);
        assert!(saw_follow_up);
        assert!(saw_completed);
        assert_eq!(provider.recorded_requests().await.len(), 4);
        Ok(())
    }
}
