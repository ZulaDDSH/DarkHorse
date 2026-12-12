use agent_protocol::ApprovalDecision;
use eframe::egui::{self, Align, Layout, RichText, Stroke};

use crate::state::{PendingApproval, StudioSnapshot};
use crate::ui::UiAction;
use crate::ui::panels::widgets;
use crate::ui::theme;

pub fn show(ui: &mut egui::Ui, snapshot: &StudioSnapshot, actions: &mut Vec<UiAction>) {
    ui.horizontal(|ui| {
        ui.label(widgets::section_title("Approval queue"));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(format!("{} pending", snapshot.pending_approvals.len()))
                    .size(11.0)
                    .color(theme::TEXT_MUTED),
            );
        });
    });
    ui.add_space(theme::SPACE_SM);

    if snapshot.pending_approvals.is_empty() {
        widgets::empty_state(
            ui,
            "No approvals waiting. Gated tool calls from agent-harness appear here.",
        );
        return;
    }

    for pending in &snapshot.pending_approvals {
        card(ui, pending, actions, true);
    }
}

pub fn modal(ctx: &egui::Context, snapshot: &StudioSnapshot, actions: &mut Vec<UiAction>) {
    let Some(pending) = snapshot.pending_approvals.first() else {
        return;
    };

    egui::Window::new("Approval required")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .frame(egui::Frame {
            fill: theme::SURFACE,
            stroke: Stroke::new(1.0_f32, theme::WARNING.gamma_multiply(0.6)),
            corner_radius: egui::CornerRadius::same(theme::RADIUS),
            inner_margin: egui::Margin::same(16),
            ..egui::Frame::default()
        })
        .show(ctx, |ui| {
            ui.set_max_width(520.0);
            card(ui, pending, actions, false);
        });
}

fn card(ui: &mut egui::Ui, pending: &PendingApproval, actions: &mut Vec<UiAction>, framed: bool) {
    let mut render = |ui: &mut egui::Ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("{:?}", pending.request.kind))
                    .size(11.0)
                    .strong()
                    .color(theme::WARNING),
            );
            ui.label(
                RichText::new(pending.request.id.as_str())
                    .monospace()
                    .size(10.5)
                    .color(theme::TEXT_DIM),
            );
        });
        ui.label(
            RichText::new(&pending.request.summary)
                .size(13.5)
                .color(theme::TEXT),
        );
        ui.label(
            RichText::new(format!(
                "thread {}  ·  turn {}",
                pending.thread_id.as_str(),
                pending.turn_id.as_str()
            ))
            .size(10.5)
            .color(theme::TEXT_DIM),
        );
        ui.add_space(theme::SPACE_XS);

        egui::ScrollArea::vertical()
            .max_height(160.0)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.label(widgets::mono(pretty_json(&pending.request.details)));
            });

        ui.add_space(theme::SPACE_SM);
        ui.horizontal(|ui| {
            if widgets::primary(ui, "Approve once").clicked() {
                actions.push(UiAction::Respond {
                    approval_id: pending.request.id.clone(),
                    decision: ApprovalDecision::ApproveOnce,
                });
            }
            if widgets::ghost(ui, "Approve for session").clicked() {
                actions.push(UiAction::Respond {
                    approval_id: pending.request.id.clone(),
                    decision: ApprovalDecision::ApproveForSession,
                });
            }
            if widgets::danger(ui, "Deny").clicked() {
                actions.push(UiAction::Respond {
                    approval_id: pending.request.id.clone(),
                    decision: ApprovalDecision::Deny { reason: None },
                });
            }
        });
    };

    if framed {
        widgets::card().fill(theme::SURFACE_ALT).show(ui, render);
        ui.add_space(theme::SPACE_SM);
    } else {
        render(ui);
    }
}

fn pretty_json(value: &serde_json::Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
}
