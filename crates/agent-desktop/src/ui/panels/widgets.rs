use eframe::egui::{self, Color32, RichText, Stroke};

use crate::ui::UiAction;
use crate::ui::theme;

pub fn section_title(text: &str) -> RichText {
    RichText::new(text.to_uppercase())
        .size(10.0)
        .strong()
        .color(theme::TEXT_DIM)
}

pub fn muted(text: impl Into<String>) -> RichText {
    RichText::new(text.into())
        .size(12.0)
        .color(theme::TEXT_MUTED)
}

pub fn body(text: impl Into<String>) -> RichText {
    RichText::new(text.into()).size(13.0).color(theme::TEXT)
}

pub fn mono(text: impl Into<String>) -> RichText {
    RichText::new(text.into())
        .monospace()
        .size(11.5)
        .color(theme::TEXT_MUTED)
}

pub fn empty_state(ui: &mut egui::Ui, text: &str) {
    ui.add_space(theme::SPACE_LG);
    ui.vertical_centered(|ui| {
        ui.label(muted(text));
    });
    ui.add_space(theme::SPACE_LG);
}

pub fn primary(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let button = egui::Button::new(RichText::new(text).size(12.0).strong().color(theme::BG))
        .fill(theme::ACCENT)
        .stroke(Stroke::NONE)
        .corner_radius(theme::RADIUS);
    ui.add(button)
}

pub fn danger(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let button = egui::Button::new(RichText::new(text).size(12.0).color(theme::DANGER))
        .fill(theme::SURFACE_ALT)
        .stroke(Stroke::new(1.0_f32, theme::DANGER.gamma_multiply(0.5)))
        .corner_radius(theme::RADIUS);
    ui.add(button)
}

pub fn ghost(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let button = egui::Button::new(RichText::new(text).size(12.0).color(theme::TEXT_MUTED))
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::new(1.0_f32, theme::BORDER))
        .corner_radius(theme::RADIUS);
    ui.add(button)
}

pub fn tab(ui: &mut egui::Ui, label: &str, selected: bool) -> egui::Response {
    let (fill, color, border) = if selected {
        (theme::SURFACE_ALT, theme::TEXT, theme::BORDER)
    } else {
        (
            Color32::TRANSPARENT,
            theme::TEXT_MUTED,
            Color32::TRANSPARENT,
        )
    };
    let button = egui::Button::new(RichText::new(label).size(12.0).color(color))
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(theme::RADIUS);
    ui.add(button)
}

pub fn status_dot(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.5, color);
}

pub fn card() -> egui::Frame {
    egui::Frame {
        fill: theme::SURFACE,
        stroke: Stroke::new(1.0_f32, theme::BORDER),
        corner_radius: egui::CornerRadius::same(theme::RADIUS),
        inner_margin: egui::Margin::same(12),
        ..egui::Frame::default()
    }
}

pub fn cli_command(ui: &mut egui::Ui, command: &str, actions: &mut Vec<UiAction>) {
    egui::Frame {
        fill: theme::BG,
        stroke: Stroke::new(1.0_f32, theme::BORDER),
        corner_radius: egui::CornerRadius::same(theme::RADIUS),
        inner_margin: egui::Margin::symmetric(8, 6),
        ..egui::Frame::default()
    }
    .show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(mono(command.to_owned()));
            if ui.small_button("Copy").clicked() {
                actions.push(UiAction::Copy(command.to_owned()));
            }
        });
    });
}
