use agent_protocol::{ThreadId, ToolOutputEnvelope};
use eframe::egui::{self, Align, Layout, RichText, Stroke};

use crate::state::{StudioSnapshot, ThreadItem, ThreadView};
use crate::ui::UiAction;
use crate::ui::panels::widgets;
use crate::ui::selection::{Selection, thread_title};
use crate::ui::theme;

const MAX_OUTPUT_HEIGHT: f32 = 180.0;
const COMPOSER_RESERVED: f32 = 132.0;

pub fn show(
    ui: &mut egui::Ui,
    snapshot: &StudioSnapshot,
    selection: &Selection,
    prompt: &mut String,
    composer_focused: &mut bool,
    actions: &mut Vec<UiAction>,
) {
    let Some(view) = selection.thread_view(snapshot) else {
        widgets::empty_state(
            ui,
            "Select a thread in the sidebar or create one to stream a transcript.",
        );
        return;
    };

    header(ui, view);
    ui.separator();
    transcript(ui, view);
    composer(
        ui,
        &view.summary.thread_id,
        prompt,
        composer_focused,
        actions,
    );
}

fn header(ui: &mut egui::Ui, view: &ThreadView) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(thread_title(view))
                .size(15.0)
                .strong()
                .color(theme::TEXT),
        );
        ui.label(
            RichText::new(&view.status_label)
                .size(11.0)
                .color(theme::TEXT_MUTED),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(format!(
                    "{} turns  ·  {}",
                    view.summary.turn_count,
                    view.summary.thread_id.as_str()
                ))
                .size(11.0)
                .color(theme::TEXT_DIM),
            );
        });
    });
    ui.add_space(theme::SPACE_XS);
}

fn transcript(ui: &mut egui::Ui, view: &ThreadView) {
    let height = (ui.available_height() - COMPOSER_RESERVED).max(160.0);
    egui::ScrollArea::vertical()
        .stick_to_bottom(true)
        .auto_shrink([false, false])
        .max_height(height)
        .show(ui, |ui| {
            if view.items.is_empty() {
                ui.label(widgets::muted(
                    "Thread is ready. Send a prompt to start a turn.",
                ));
            }
            for item in &view.items {
                render_item(ui, item);
            }
        });
}

fn render_item(ui: &mut egui::Ui, item: &ThreadItem) {
    match item {
        ThreadItem::UserMessage { text, .. } => {
            ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                widgets::card().fill(theme::SURFACE_ALT).show(ui, |ui| {
                    ui.set_max_width(ui.available_width() * 0.72);
                    ui.label(RichText::new(text).size(13.0).color(theme::TEXT));
                });
            });
        }
        ThreadItem::AssistantText { text, .. } => {
            ui.label(
                RichText::new("assistant")
                    .size(10.0)
                    .strong()
                    .color(theme::TEXT_DIM),
            );
            ui.add(
                egui::Label::new(RichText::new(text).size(13.0).color(theme::TEXT))
                    .selectable(true),
            );
        }
        ThreadItem::ToolCall {
            item_id,
            tool_name,
            arguments,
            output,
            is_error,
            completed,
            ..
        } => {
            render_tool_call(
                ui,
                item_id.as_str(),
                tool_name,
                arguments,
                output.as_ref(),
                *is_error,
                *completed,
            );
        }
        ThreadItem::SystemNote { text, .. } => {
            let color = if text.starts_with("Turn failed") {
                theme::DANGER
            } else {
                theme::TEXT_DIM
            };
            ui.label(RichText::new(text).size(11.5).color(color).italics());
        }
    }
    ui.add_space(theme::SPACE_SM);
}

fn render_tool_call(
    ui: &mut egui::Ui,
    item_id: &str,
    tool_name: &str,
    arguments: &serde_json::Value,
    output: Option<&ToolOutputEnvelope>,
    is_error: bool,
    completed: bool,
) {
    let (status, color) = if !completed {
        ("running", theme::WARNING)
    } else if is_error {
        ("failed", theme::DANGER)
    } else {
        ("ok", theme::SUCCESS)
    };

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
                RichText::new(format!("tool  {tool_name}"))
                    .monospace()
                    .size(12.0)
                    .color(theme::TEXT),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(status).size(10.5).strong().color(color));
            });
        });

        egui::CollapsingHeader::new(
            RichText::new("arguments")
                .size(11.5)
                .color(theme::TEXT_MUTED),
        )
        .id_salt(format!("args-{item_id}"))
        .show(ui, |ui| {
            ui.label(widgets::mono(pretty_json(arguments)));
        });

        let Some(output) = output else {
            return;
        };

        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!(
                    "exit {}  ·  {} ms  ·  {} bytes  ·  {} lines",
                    output
                        .exit_code
                        .map_or_else(|| "n/a".to_owned(), |code| code.to_string()),
                    output.duration_ms,
                    output.total_bytes,
                    output.total_lines
                ))
                .size(10.5)
                .color(theme::TEXT_DIM),
            );
            if output.truncated {
                ui.label(
                    RichText::new("truncated")
                        .size(10.0)
                        .strong()
                        .color(theme::WARNING),
                );
            }
        });

        if !output.stdout.is_empty() {
            output_block(ui, format!("stdout-{item_id}"), "stdout", &output.stdout);
        }
        if !output.stderr.is_empty() {
            output_block(ui, format!("stderr-{item_id}"), "stderr", &output.stderr);
        }
    });
}

fn output_block(ui: &mut egui::Ui, salt: String, label: &str, text: &str) {
    egui::CollapsingHeader::new(RichText::new(label).size(11.5).color(theme::TEXT_MUTED))
        .id_salt(salt)
        .default_open(false)
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .max_height(MAX_OUTPUT_HEIGHT)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(text)
                                .monospace()
                                .size(11.5)
                                .color(theme::TEXT),
                        )
                        .selectable(true),
                    );
                });
        });
}

fn composer(
    ui: &mut egui::Ui,
    thread_id: &ThreadId,
    prompt: &mut String,
    composer_focused: &mut bool,
    actions: &mut Vec<UiAction>,
) {
    ui.add_space(theme::SPACE_SM);
    let can_send = !prompt.trim().is_empty();
    let mut send = false;

    if *composer_focused
        && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
    {
        send = can_send;
    }

    egui::Frame {
        fill: theme::SURFACE,
        stroke: Stroke::new(1.0_f32, theme::BORDER),
        corner_radius: egui::CornerRadius::same(theme::RADIUS),
        inner_margin: egui::Margin::symmetric(10, 8),
        ..egui::Frame::default()
    }
    .show(ui, |ui| {
        ui.horizontal(|ui| {
            let response = ui.add(
                egui::TextEdit::multiline(prompt)
                    .desired_rows(2)
                    .desired_width(f32::INFINITY)
                    .hint_text(
                        "Send a prompt to agent-harness (Enter to send, Shift+Enter for a newline)",
                    )
                    .frame(false),
            );
            *composer_focused = response.has_focus();
            if widgets::primary(ui, "Send").clicked() {
                send = can_send;
            }
        });
    });

    if send {
        let input = prompt.trim().to_owned();
        prompt.clear();
        actions.push(UiAction::StartTurn {
            thread_id: thread_id.clone(),
            input,
        });
    }
}

fn pretty_json(value: &serde_json::Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
}
