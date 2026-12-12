use std::collections::BTreeMap;

use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle};

pub const BG: Color32 = Color32::from_rgb(0x0b, 0x0c, 0x10);
pub const SURFACE: Color32 = Color32::from_rgb(0x12, 0x14, 0x1a);
pub const SURFACE_ALT: Color32 = Color32::from_rgb(0x18, 0x1b, 0x23);
pub const BORDER: Color32 = Color32::from_rgb(0x24, 0x27, 0x31);
pub const TEXT: Color32 = Color32::from_rgb(0xe8, 0xea, 0xf0);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x8c, 0x95, 0xa6);
pub const TEXT_DIM: Color32 = Color32::from_rgb(0x5f, 0x68, 0x7a);
pub const ACCENT: Color32 = Color32::from_rgb(0x7c, 0x8c, 0xff);
pub const SUCCESS: Color32 = Color32::from_rgb(0x34, 0xd3, 0x99);
pub const WARNING: Color32 = Color32::from_rgb(0xfb, 0xbf, 0x24);
pub const DANGER: Color32 = Color32::from_rgb(0xfb, 0x71, 0x85);

pub const SPACE_XS: f32 = 4.0;
pub const SPACE_SM: f32 = 8.0;
pub const SPACE_MD: f32 = 14.0;
pub const SPACE_LG: f32 = 24.0;
pub const RADIUS: u8 = 4;
pub const SIDEBAR_WIDTH: f32 = 268.0;

pub fn apply(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(SPACE_SM, SPACE_SM);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.indent = 14.0;
    style.spacing.interact_size.y = 24.0;
    style.text_styles = text_styles();
    style.visuals = visuals();
    ctx.set_style(style);
}

pub fn top_bar_frame() -> egui::Frame {
    egui::Frame {
        fill: SURFACE,
        stroke: Stroke::new(1.0_f32, BORDER),
        inner_margin: egui::Margin::symmetric(16, 10),
        ..egui::Frame::default()
    }
}

pub fn side_panel_frame() -> egui::Frame {
    egui::Frame {
        fill: BG,
        stroke: Stroke::new(1.0_f32, BORDER),
        inner_margin: egui::Margin::symmetric(14, 12),
        ..egui::Frame::default()
    }
}

pub fn content_frame() -> egui::Frame {
    egui::Frame {
        fill: BG,
        inner_margin: egui::Margin::symmetric(18, 14),
        ..egui::Frame::default()
    }
}

pub fn status_bar_frame() -> egui::Frame {
    egui::Frame {
        fill: SURFACE,
        stroke: Stroke::new(1.0_f32, BORDER),
        inner_margin: egui::Margin::symmetric(16, 6),
        ..egui::Frame::default()
    }
}

fn visuals() -> egui::Visuals {
    let mut visuals = egui::Visuals::dark();
    visuals.override_text_color = Some(TEXT);
    visuals.panel_fill = BG;
    visuals.window_fill = SURFACE;
    visuals.extreme_bg_color = Color32::from_rgb(0x08, 0x09, 0x0d);
    visuals.faint_bg_color = SURFACE;
    visuals.code_bg_color = SURFACE_ALT;
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.window_corner_radius = CornerRadius::same(RADIUS);
    visuals.menu_corner_radius = CornerRadius::same(RADIUS);
    visuals.window_shadow = egui::epaint::Shadow::NONE;
    visuals.popup_shadow = egui::epaint::Shadow::NONE;
    visuals.selection.bg_fill = ACCENT.gamma_multiply(0.35);
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.hyperlink_color = ACCENT;
    visuals.warn_fg_color = WARNING;
    visuals.error_fg_color = DANGER;

    visuals.widgets.noninteractive.bg_fill = SURFACE;
    visuals.widgets.noninteractive.weak_bg_fill = SURFACE;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(RADIUS);

    visuals.widgets.inactive.bg_fill = SURFACE_ALT;
    visuals.widgets.inactive.weak_bg_fill = SURFACE_ALT;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_MUTED);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(RADIUS);

    visuals.widgets.hovered.bg_fill = SURFACE_ALT;
    visuals.widgets.hovered.weak_bg_fill = SURFACE_ALT;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT.gamma_multiply(0.6));
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(RADIUS);

    visuals.widgets.active.bg_fill = SURFACE_ALT;
    visuals.widgets.active.weak_bg_fill = SURFACE_ALT;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.active.corner_radius = CornerRadius::same(RADIUS);

    visuals.widgets.open.bg_fill = SURFACE;
    visuals.widgets.open.weak_bg_fill = SURFACE;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.open.corner_radius = CornerRadius::same(RADIUS);

    visuals
}

fn text_styles() -> BTreeMap<TextStyle, FontId> {
    let proportional = |size| FontId::new(size, FontFamily::Proportional);
    let mut styles = BTreeMap::new();
    styles.insert(TextStyle::Name("H1".into()), proportional(17.0));
    styles.insert(TextStyle::Heading, proportional(16.0));
    styles.insert(TextStyle::Body, proportional(13.0));
    styles.insert(TextStyle::Button, proportional(12.5));
    styles.insert(TextStyle::Small, proportional(11.0));
    styles.insert(
        TextStyle::Monospace,
        FontId::new(11.5, FontFamily::Monospace),
    );
    styles
}
