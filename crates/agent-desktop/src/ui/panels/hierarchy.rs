use agent_protocol::{Session, TaskNode, TaskScope, TaskStatus, WorkerRole};
use eframe::egui::{self, Align, Color32, Layout, RichText, Stroke};

use crate::state::StudioSnapshot;
use crate::ui::UiAction;
use crate::ui::panels::widgets;
use crate::ui::selection::Selection;
use crate::ui::theme;

pub fn show(
    ui: &mut egui::Ui,
    snapshot: &StudioSnapshot,
    selection: &Selection,
    actions: &mut Vec<UiAction>,
) {
    let Some(session) = selection.session(snapshot) else {
        ui.label(widgets::section_title("Hierarchy"));
        ui.add_space(theme::SPACE_SM);
        widgets::empty_state(
            ui,
            "No session selected. Create one with `darkhorse session create <project-id> <title>`.",
        );
        return;
    };

    header(ui, session);
    ui.add_space(theme::SPACE_MD);
    budget(ui, session);
    ui.add_space(theme::SPACE_MD);
    worktrees(ui, session);
    ui.add_space(theme::SPACE_MD);

    ui.label(widgets::section_title("Task DAG"));
    ui.add_space(theme::SPACE_XS);
    if session.task_dag.is_empty() {
        ui.label(widgets::muted(
            "No plan yet. Plan one with `darkhorse control plan <session-id> \"<goal>\"`.",
        ));
    } else {
        for node in &session.task_dag.nodes {
            node_card(ui, node);
        }
    }

    ui.add_space(theme::SPACE_MD);
    ui.label(widgets::section_title("Master control"));
    ui.add_space(theme::SPACE_XS);
    ui.label(widgets::muted(
        "Controlled runs are started from the CLI; this panel updates live from harness events.",
    ));
    widgets::cli_command(
        ui,
        &format!("darkhorse control run {}", session.id.as_str()),
        actions,
    );
}

fn header(ui: &mut egui::Ui, session: &Session) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(&session.title)
                .size(15.0)
                .strong()
                .color(theme::TEXT),
        );
        ui.label(
            RichText::new(session.status.as_str())
                .size(11.0)
                .strong()
                .color(session_color(session)),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(format!(
                    "{}  ·  {}",
                    session.workstream,
                    session.id.as_str()
                ))
                .size(10.5)
                .color(theme::TEXT_DIM),
            );
        });
    });
}

fn budget(ui: &mut egui::Ui, session: &Session) {
    let budget = session.budget;
    ui.label(widgets::section_title("Session budget"));
    ui.add_space(theme::SPACE_XS);
    ui.horizontal(|ui| {
        ui.label(widgets::muted(format!(
            "tokens {} / {}",
            budget.tokens_used, budget.max_total_tokens
        )));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(widgets::muted(format!(
                "steps {} / {}  ·  concurrency {}",
                budget.steps_used, budget.max_steps, budget.max_concurrency
            )));
        });
    });
    meter(ui, budget.tokens_used, budget.max_total_tokens);
    ui.add_space(theme::SPACE_XS);
    meter(ui, budget.steps_used, budget.max_steps);
}

fn meter(ui: &mut egui::Ui, used: u64, max: u64) {
    let fraction = f32::from(percent(used, max)) / 100.0;
    let color = if fraction >= 0.9 {
        theme::DANGER
    } else if fraction >= 0.7 {
        theme::WARNING
    } else {
        theme::ACCENT
    };
    ui.add(
        egui::ProgressBar::new(fraction)
            .desired_height(4.0)
            .fill(color)
            .text(""),
    );
}

fn worktrees(ui: &mut egui::Ui, session: &Session) {
    if session.worktrees.is_empty() {
        return;
    }
    ui.label(widgets::section_title("Worker worktrees"));
    ui.add_space(theme::SPACE_XS);
    for mapping in &session.worktrees {
        ui.label(widgets::mono(format!(
            "{}  ->  {} ({})",
            mapping.task_id.as_str(),
            mapping.path,
            mapping.branch
        )));
    }
}

fn node_card(ui: &mut egui::Ui, node: &TaskNode) {
    egui::Frame {
        fill: theme::SURFACE,
        stroke: Stroke::new(1.0_f32, theme::BORDER),
        corner_radius: egui::CornerRadius::same(theme::RADIUS),
        inner_margin: egui::Margin::same(10),
        ..egui::Frame::default()
    }
    .show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(node.role.as_str().to_uppercase())
                    .size(10.0)
                    .strong()
                    .color(role_color(node.role)),
            );
            ui.label(
                RichText::new(&node.title)
                    .size(12.5)
                    .strong()
                    .color(theme::TEXT),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(node.status.as_str())
                        .size(10.5)
                        .color(status_color(node.status)),
                );
            });
        });
        ui.label(widgets::muted(node.objective.clone()));
        ui.label(
            RichText::new(format!(
                "{}  ·  budget {} tokens  ·  deps: {}",
                scope_label(&node.scope),
                node.token_budget,
                dependencies(node)
            ))
            .monospace()
            .size(10.5)
            .color(theme::TEXT_DIM),
        );
    });
    ui.add_space(theme::SPACE_XS);
}

fn dependencies(node: &TaskNode) -> String {
    if node.depends_on.is_empty() {
        return "none".to_owned();
    }
    node.depends_on
        .iter()
        .map(agent_protocol::TaskNodeId::as_str)
        .collect::<Vec<_>>()
        .join(", ")
}

fn scope_label(scope: &TaskScope) -> String {
    match scope {
        TaskScope::ReadOnly { allowed_paths } => {
            format!("read-only [{}]", allowed_paths.join(", "))
        }
        TaskScope::Workspace { root } => format!("workspace {root}"),
        TaskScope::Worktree { path, branch } => format!("worktree {path} ({branch})"),
        _ => "unknown scope".to_owned(),
    }
}

fn percent(used: u64, max: u64) -> u8 {
    if max == 0 {
        return 0;
    }
    u8::try_from(used.saturating_mul(100) / max).unwrap_or(100)
}

fn session_color(session: &Session) -> Color32 {
    if session.status.is_terminal() {
        theme::SUCCESS
    } else {
        theme::WARNING
    }
}

fn role_color(role: WorkerRole) -> Color32 {
    match role {
        WorkerRole::Scout => theme::TEXT_MUTED,
        WorkerRole::Coder => theme::ACCENT,
        WorkerRole::Verifier => theme::SUCCESS,
        _ => theme::TEXT_DIM,
    }
}

fn status_color(status: TaskStatus) -> Color32 {
    match status {
        TaskStatus::Running => theme::WARNING,
        TaskStatus::Succeeded => theme::SUCCESS,
        TaskStatus::Failed => theme::DANGER,
        TaskStatus::Skipped => theme::TEXT_MUTED,
        _ => theme::TEXT_DIM,
    }
}
