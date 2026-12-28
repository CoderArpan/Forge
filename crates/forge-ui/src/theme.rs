//! Modern, restful dark creative-app theme and high-contrast accessibility theme for FORGE.

use egui::{Color32, CornerRadius, Margin, Stroke, Visuals};

pub const ACCENT_BLUE: Color32 = Color32::from_rgb(59, 130, 246);
pub const KEYFRAME_GOLD: Color32 = Color32::from_rgb(245, 158, 11);
pub const PANEL_BG: Color32 = Color32::from_rgb(24, 26, 32);
pub const CARD_BG: Color32 = Color32::from_rgb(33, 36, 44);
pub const WIDGET_BG: Color32 = Color32::from_rgb(44, 48, 58);

/// Apply FORGE's cohesive creative-studio theme (or high-contrast accessibility theme).
pub fn apply_forge_theme(ctx: &egui::Context, high_contrast: bool) {
    let mut style = (*ctx.style_of(egui::Theme::Dark)).clone();
    style.spacing.item_spacing = egui::vec2(6.0, 5.0);
    style.spacing.button_padding = egui::vec2(8.0, 4.0);
    style.spacing.window_margin = Margin::same(8);

    let mut visuals = Visuals::dark();
    if high_contrast {
        visuals.override_text_color = Some(Color32::WHITE);
        visuals.panel_fill = Color32::from_rgb(12, 12, 14);
        visuals.window_fill = Color32::from_rgb(18, 18, 22);
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.5, Color32::LIGHT_GRAY);
        visuals.selection.bg_fill = Color32::from_rgb(0, 120, 255);
    } else {
        visuals.panel_fill = PANEL_BG;
        visuals.window_fill = CARD_BG;
        visuals.faint_bg_color = Color32::from_rgb(28, 30, 38);
        visuals.extreme_bg_color = Color32::from_rgb(16, 18, 22);

        visuals.widgets.noninteractive.bg_fill = CARD_BG;
        visuals.widgets.noninteractive.corner_radius = CornerRadius::same(5);
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(50, 55, 68));

        visuals.widgets.inactive.bg_fill = WIDGET_BG;
        visuals.widgets.inactive.corner_radius = CornerRadius::same(5);
        visuals.widgets.inactive.bg_stroke = Stroke::new(0.5, Color32::from_rgb(58, 63, 78));

        visuals.widgets.hovered.bg_fill = Color32::from_rgb(58, 64, 80);
        visuals.widgets.hovered.corner_radius = CornerRadius::same(5);
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT_BLUE);

        visuals.widgets.active.bg_fill = ACCENT_BLUE;
        visuals.widgets.active.corner_radius = CornerRadius::same(5);

        visuals.selection.bg_fill = ACCENT_BLUE;
        visuals.selection.stroke = Stroke::new(1.0, Color32::WHITE);
    }

    style.visuals = visuals;
    ctx.set_style_of(egui::Theme::Dark, style);
}
