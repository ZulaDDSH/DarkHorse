use agent_protocol::{AuthMode, ConnectorStatus, McpServerConfig, McpTransport, ProviderKind};
use eframe::egui::{self, Align, Layout, RichText, Stroke};

use crate::state::StudioSnapshot;
use crate::ui::UiAction;
use crate::ui::panels::widgets;
use crate::ui::theme;

pub fn show(
    ui: &mut egui::Ui,
    snapshot: &StudioSnapshot,
    swarm_goal: &mut String,
    actions: &mut Vec<UiAction>,
) {
    ui.label(widgets::section_title("Model connectors"));
    ui.add_space(theme::SPACE_XS);
    for connector in &snapshot.connectors {
        connector_card(ui, connector);
    }

    ui.add_space(theme::SPACE_MD);
    ui.label(widgets::section_title("MCP servers"));
    ui.add_space(theme::SPACE_XS);
    if snapshot.mcp_servers.is_empty() {
        ui.label(widgets::muted(
            "No MCP servers registered. Add one with `darkhorse mcp add`.",
        ));
    }
    for server in &snapshot.mcp_servers {
        mcp_row(ui, server, actions);
    }

    ui.add_space(theme::SPACE_MD);
    ui.label(widgets::section_title("Swarm"));
    ui.add_space(theme::SPACE_XS);
    ui.label(widgets::muted(
        "Swarm runs start from the CLI; progress streams into Chat and the hierarchy panel.",
    ));
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(swarm_goal)
                .hint_text("swarm goal")
                .desired_width(f32::INFINITY),
        );
        if widgets::primary(ui, "Copy CLI Command").clicked() {
            actions.push(UiAction::Copy(swarm_command(swarm_goal)));
        }
    });
    ui.add_space(theme::SPACE_XS);
    widgets::cli_command(ui, &swarm_command(swarm_goal), actions);
}

fn connector_card(ui: &mut egui::Ui, connector: &ConnectorStatus) {
    egui::Frame {
        fill: theme::SURFACE,
        stroke: Stroke::new(1.0_f32, theme::BORDER),
        corner_radius: egui::CornerRadius::same(theme::RADIUS),
        inner_margin: egui::Margin::same(11),
        ..egui::Frame::default()
    }
    .show(ui, |ui| {
        ui.horizontal(|ui| {
            widgets::status_dot(
                ui,
                if connector.connected {
                    theme::SUCCESS
                } else {
                    theme::TEXT_DIM
                },
            );
            ui.label(
                RichText::new(provider_label(&connector.provider))
                    .size(12.5)
                    .strong()
                    .color(theme::TEXT),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(auth_label(connector.auth_mode))
                        .size(10.5)
                        .color(theme::TEXT_DIM),
                );
            });
        });
        if let Some(model) = connector.model.as_deref() {
            ui.label(widgets::mono(format!("model: {model}")));
        }
        if let Some(account) = connector.account_label.as_deref() {
            ui.label(widgets::mono(format!("account: {account}")));
        }
        if let Some(error) = connector.error.as_deref() {
            ui.label(
                RichText::new(error)
                    .size(11.0)
                    .color(if connector.connected {
                        theme::TEXT_MUTED
                    } else {
                        theme::DANGER
                    }),
            );
        }
    });
    ui.add_space(theme::SPACE_XS);
}

fn mcp_row(ui: &mut egui::Ui, server: &McpServerConfig, actions: &mut Vec<UiAction>) {
    egui::Frame {
        fill: theme::SURFACE,
        stroke: Stroke::new(1.0_f32, theme::BORDER),
        corner_radius: egui::CornerRadius::same(theme::RADIUS),
        inner_margin: egui::Margin::same(10),
        ..egui::Frame::default()
    }
    .show(ui, |ui| {
        ui.horizontal(|ui| {
            let mut enabled = server.enabled;
            if ui.checkbox(&mut enabled, "").changed() {
                actions.push(UiAction::ToggleMcp {
                    name: server.name.clone(),
                    enabled,
                });
            }
            ui.label(
                RichText::new(&server.name)
                    .size(12.5)
                    .strong()
                    .color(theme::TEXT),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(transport_label(&server.transport))
                        .size(10.5)
                        .color(theme::TEXT_DIM),
                );
            });
        });
    });
    ui.add_space(theme::SPACE_XS);
}

fn swarm_command(goal: &str) -> String {
    let goal = goal.trim();
    if goal.is_empty() {
        "darkhorse swarm run \"<goal>\"".to_owned()
    } else {
        format!("darkhorse swarm run \"{goal}\"")
    }
}

fn provider_label(provider: &ProviderKind) -> String {
    match provider {
        ProviderKind::Anthropic => "Anthropic".to_owned(),
        ProviderKind::OpenAi => "OpenAI".to_owned(),
        ProviderKind::OpenAiCompatible => "OpenAI-compatible".to_owned(),
        ProviderKind::Custom(name) => name.clone(),
        _ => "Unknown provider".to_owned(),
    }
}

fn auth_label(mode: AuthMode) -> &'static str {
    match mode {
        AuthMode::OAuth => "oauth",
        AuthMode::ApiKey => "api-key",
        AuthMode::Cli => "cli",
        _ => "unknown",
    }
}

fn transport_label(transport: &McpTransport) -> String {
    match transport {
        McpTransport::Stdio { command, .. } => format!("stdio · {command}"),
        McpTransport::StreamableHttp { url, .. } => format!("http · {url}"),
        _ => "unknown transport".to_owned(),
    }
}
