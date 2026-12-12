use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use agent_protocol::methods::names;
use agent_protocol::{
    ApprovalDecision, ApprovalId, ApprovalRespondParams, JsonRpcRequest, JsonRpcResponse,
    McpToggleParams, RequestId, ThreadCreateParams, ThreadCreateResult, ThreadId, TurnStartParams,
};
use eframe::egui::{self, Align, Layout, RichText};
use tokio::runtime::Handle;
use tokio::sync::watch;

use crate::bridge::DesktopApp;
use crate::state::{HarnessConnectionState, StudioSnapshot};
use crate::ui::panels;
use crate::ui::selection::Selection;
use crate::ui::snapshot::{SnapshotCache, spawn_event_pump};
use crate::ui::theme;

const NOTICE_TTL: Duration = Duration::from_secs(8);
const IDLE_REPAINT: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Chat,
    Approvals,
    Hierarchy,
    Connectors,
}

impl Tab {
    const ALL: [Self; 4] = [
        Self::Chat,
        Self::Approvals,
        Self::Hierarchy,
        Self::Connectors,
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::Chat => "Chat",
            Self::Approvals => "Approvals",
            Self::Hierarchy => "Hierarchy",
            Self::Connectors => "Connectors",
        }
    }
}

#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum UiAction {
    CreateThread,
    StartTurn {
        thread_id: ThreadId,
        input: String,
    },
    Respond {
        approval_id: ApprovalId,
        decision: ApprovalDecision,
    },
    ToggleMcp {
        name: String,
        enabled: bool,
    },
    RefreshState,
    Copy(String),
}

#[derive(Debug)]
struct Outcome {
    message: String,
    error: bool,
    thread: Option<ThreadId>,
}

impl Outcome {
    fn ok(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            error: false,
            thread: None,
        }
    }

    fn failed(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            error: true,
            thread: None,
        }
    }

    fn with_thread(message: impl Into<String>, thread: ThreadId) -> Self {
        Self {
            message: message.into(),
            error: false,
            thread: Some(thread),
        }
    }
}

#[derive(Debug, Clone)]
struct Notice {
    text: String,
    error: bool,
    at: Instant,
}

#[derive(Debug)]
pub struct DarkHorseApp {
    bridge: DesktopApp,
    runtime: Handle,
    cache: SnapshotCache,
    ctx: egui::Context,
    shutdown: watch::Sender<bool>,
    tab: Tab,
    selection: Selection,
    prompt: String,
    composer_focused: bool,
    swarm_goal: String,
    notice: Option<Notice>,
    outcome_tx: Sender<Outcome>,
    outcome_rx: Receiver<Outcome>,
}

impl DarkHorseApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        bridge: DesktopApp,
        runtime: Handle,
        cache: SnapshotCache,
        shutdown: watch::Sender<bool>,
    ) -> Self {
        theme::apply(&cc.egui_ctx);
        spawn_event_pump(&bridge, &cache, cc.egui_ctx.clone(), &runtime);
        let (outcome_tx, outcome_rx) = mpsc::channel();
        Self {
            bridge,
            runtime,
            cache,
            ctx: cc.egui_ctx.clone(),
            shutdown,
            tab: Tab::Chat,
            selection: Selection::default(),
            prompt: String::new(),
            composer_focused: false,
            swarm_goal: String::new(),
            notice: None,
            outcome_tx,
            outcome_rx,
        }
    }

    fn drain_outcomes(&mut self) {
        while let Ok(outcome) = self.outcome_rx.try_recv() {
            if let Some(thread) = outcome.thread {
                self.selection.thread = Some(thread);
                self.tab = Tab::Chat;
            }
            self.show_notice(outcome.message, outcome.error);
        }
    }

    fn show_notice(&mut self, text: impl Into<String>, error: bool) {
        self.notice = Some(Notice {
            text: text.into(),
            error,
            at: Instant::now(),
        });
    }

    fn reconcile_selection(&mut self, snapshot: &StudioSnapshot) {
        if self.selection.project.is_none() {
            self.selection.project = snapshot
                .hierarchy
                .projects
                .first()
                .map(|view| view.project.id.clone());
        }
        if self.selection.session.is_none() {
            let project_id = self.selection.project.clone();
            self.selection.session = snapshot
                .hierarchy
                .projects
                .iter()
                .filter(|view| project_id.as_ref().is_none_or(|id| &view.project.id == id))
                .flat_map(|view| view.sessions.iter())
                .next()
                .map(|view| view.session.id.clone());
        }
        if self.selection.thread.is_none() {
            self.selection.thread = snapshot
                .threads
                .first()
                .map(|view| view.summary.thread_id.clone());
            if self.selection.thread.is_none() {
                self.selection.thread = self
                    .selection
                    .session_view(snapshot)
                    .and_then(|view| view.threads.first())
                    .map(|info| info.id.clone());
            }
        }
    }

    fn top_bar(
        &mut self,
        ctx: &egui::Context,
        snapshot: &StudioSnapshot,
        actions: &mut Vec<UiAction>,
    ) {
        egui::TopBottomPanel::top("darkhorse.top_bar")
            .frame(theme::top_bar_frame())
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("DarkHorse")
                            .size(17.0)
                            .strong()
                            .color(theme::TEXT),
                    );
                    ui.add_space(theme::SPACE_SM);
                    let (color, label) = connection_status(snapshot);
                    panels::widgets::status_dot(ui, color);
                    ui.label(RichText::new(label).size(11.5).color(theme::TEXT_MUTED));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(self.selection.label(snapshot))
                                .size(11.5)
                                .color(theme::TEXT_MUTED),
                        );
                    });
                });
                ui.add_space(theme::SPACE_SM);
                ui.horizontal(|ui| {
                    for tab in Tab::ALL {
                        let count = if tab == Tab::Approvals {
                            snapshot.pending_approvals.len()
                        } else {
                            0
                        };
                        let label = if count > 0 {
                            format!("{} ({count})", tab.label())
                        } else {
                            tab.label().to_owned()
                        };
                        if panels::widgets::tab(ui, &label, self.tab == tab).clicked() {
                            self.tab = tab;
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if panels::widgets::primary(ui, "New Thread").clicked() {
                            actions.push(UiAction::CreateThread);
                        }
                        if panels::widgets::ghost(ui, "Refresh").clicked() {
                            actions.push(UiAction::RefreshState);
                        }
                    });
                });
            });
    }

    fn sidebar(
        &mut self,
        ctx: &egui::Context,
        snapshot: &StudioSnapshot,
        actions: &mut Vec<UiAction>,
    ) {
        egui::SidePanel::left("darkhorse.sidebar")
            .resizable(false)
            .exact_width(theme::SIDEBAR_WIDTH)
            .frame(theme::side_panel_frame())
            .show(ctx, |ui| {
                panels::sidebar::show(ui, snapshot, &mut self.selection, actions);
            });
    }

    fn central(
        &mut self,
        ctx: &egui::Context,
        snapshot: &StudioSnapshot,
        actions: &mut Vec<UiAction>,
    ) {
        egui::CentralPanel::default()
            .frame(theme::content_frame())
            .show(ctx, |ui| {
                if self.tab == Tab::Chat {
                    panels::chat::show(
                        ui,
                        snapshot,
                        &self.selection,
                        &mut self.prompt,
                        &mut self.composer_focused,
                        actions,
                    );
                    return;
                }
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.tab {
                        Tab::Approvals => panels::approvals::show(ui, snapshot, actions),
                        Tab::Hierarchy => {
                            panels::hierarchy::show(ui, snapshot, &self.selection, actions);
                        }
                        Tab::Connectors => {
                            panels::connectors::show(ui, snapshot, &mut self.swarm_goal, actions);
                        }
                        Tab::Chat => {}
                    });
            });
    }

    fn notice_bar(&mut self, ctx: &egui::Context) {
        let Some(notice) = self.notice.clone() else {
            return;
        };
        if notice.at.elapsed() > NOTICE_TTL {
            self.notice = None;
            return;
        }
        let color = if notice.error {
            theme::DANGER
        } else {
            theme::SUCCESS
        };
        egui::TopBottomPanel::bottom("darkhorse.notice")
            .frame(theme::status_bar_frame())
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(if notice.error { "error" } else { "ok" })
                            .size(10.5)
                            .strong()
                            .color(color),
                    );
                    ui.label(RichText::new(&notice.text).size(12.0).color(theme::TEXT));
                });
            });
    }

    fn dispatch(&mut self, action: UiAction) {
        match action {
            UiAction::Copy(text) => {
                self.ctx.copy_text(text);
                self.show_notice("Copied to clipboard", false);
            }
            UiAction::RefreshState => {
                let bridge = self.bridge.clone();
                let tx = self.outcome_tx.clone();
                self.runtime.spawn(async move {
                    let outcome = match bridge.refresh_from_harness().await {
                        Ok(()) => Outcome::ok("Harness state refreshed"),
                        Err(err) => Outcome::failed(err.to_string()),
                    };
                    let _ = tx.send(outcome);
                });
            }
            UiAction::CreateThread => {
                self.start_rpc(
                    names::THREAD_CREATE,
                    ThreadCreateParams::default(),
                    "Thread created",
                    true,
                );
            }
            UiAction::StartTurn { thread_id, input } => {
                self.start_rpc(
                    names::TURN_START,
                    TurnStartParams {
                        thread_id,
                        input,
                        model: None,
                    },
                    "Turn started",
                    false,
                );
            }
            UiAction::Respond {
                approval_id,
                decision,
            } => {
                self.start_rpc(
                    names::APPROVAL_RESPOND,
                    ApprovalRespondParams {
                        approval_id,
                        decision,
                    },
                    "Approval decision sent",
                    false,
                );
            }
            UiAction::ToggleMcp { name, enabled } => {
                self.start_rpc(
                    names::MCP_TOGGLE,
                    McpToggleParams { name, enabled },
                    "MCP server updated",
                    false,
                );
            }
        }
    }

    fn start_rpc<P>(
        &self,
        method: &'static str,
        params: P,
        success: &'static str,
        track_thread: bool,
    ) where
        P: serde::Serialize + Send + 'static,
    {
        let bridge = self.bridge.clone();
        let tx = self.outcome_tx.clone();
        let id = bridge.next_request_id();
        self.runtime.spawn(async move {
            let payload = match serde_json::to_value(&params) {
                Ok(value) => value,
                Err(err) => {
                    let _ = tx.send(Outcome::failed(format!(
                        "failed to encode `{method}`: {err}"
                    )));
                    return;
                }
            };
            let request = JsonRpcRequest::new(RequestId::new(id), method, Some(payload));
            let outcome = match bridge.forward_request(request).await {
                Ok(response) if response.is_error() => Outcome::failed(error_message(&response)),
                Ok(response) if track_thread => match created_thread(&response) {
                    Some(thread) => Outcome::with_thread(success, thread),
                    None => Outcome::ok(success),
                },
                Ok(_) => Outcome::ok(success),
                Err(err) => Outcome::failed(err.to_string()),
            };
            let _ = tx.send(outcome);
        });
    }
}

impl eframe::App for DarkHorseApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_outcomes();
        let snapshot = self.cache.load();
        self.reconcile_selection(&snapshot);

        let mut actions: Vec<UiAction> = Vec::new();
        self.top_bar(ctx, &snapshot, &mut actions);
        self.sidebar(ctx, &snapshot, &mut actions);
        self.central(ctx, &snapshot, &mut actions);
        panels::approvals::modal(ctx, &snapshot, &mut actions);
        self.notice_bar(ctx);

        for action in actions {
            self.dispatch(action);
        }
        ctx.request_repaint_after(IDLE_REPAINT);
    }
}

impl Drop for DarkHorseApp {
    fn drop(&mut self) {
        let _ = self.shutdown.send(true);
    }
}

fn connection_status(snapshot: &StudioSnapshot) -> (egui::Color32, &'static str) {
    match snapshot.harness_status {
        HarnessConnectionState::Connected => (theme::SUCCESS, "connected to agent-harness"),
        HarnessConnectionState::Connecting => (theme::WARNING, "connecting to agent-harness"),
        HarnessConnectionState::Disconnected => (theme::DANGER, "agent-harness offline"),
    }
}

fn error_message(response: &JsonRpcResponse) -> String {
    response.error.as_ref().map_or_else(
        || "agent-harness returned an error".to_owned(),
        |err| err.message.clone(),
    )
}

fn created_thread(response: &JsonRpcResponse) -> Option<ThreadId> {
    let result = response.result.as_ref()?.clone();
    serde_json::from_value::<ThreadCreateResult>(result)
        .ok()
        .map(|parsed| parsed.thread.thread_id)
}
