//! Tool selector, live brush preview, beginner-friendly options, and presets (`ToolOptions`).

use crate::config::{UiCommand, UiPreferences, WorkspaceMode};
use egui::{Color32, RichText, Slider, Stroke};
use forge_tools::{BrushSettings, ToolKind};

pub fn show_tool_options(
    ui: &mut egui::Ui,
    active_tool: ToolKind,
    brush: &mut BrushSettings,
    prefs: &UiPreferences,
    commands: &mut Vec<UiCommand>,
) {
    ui.label(RichText::new("Tools").strong().size(14.0));
    ui.add_space(2.0);
    let mut tools: Vec<(ToolKind, &str, String)> = vec![
        (
            ToolKind::Brush,
            "Brush (B)",
            format!("Draw on canvas ({})", prefs.shortcuts.brush),
        ),
        (
            ToolKind::Eraser,
            "Eraser (E)",
            format!("Erase pixels ({})", prefs.shortcuts.eraser),
        ),
        (
            ToolKind::Fill,
            "Fill (G)",
            "Paint Bucket flood fill (G) — respects visible ink lines".to_owned(),
        ),
        (
            ToolKind::SelectRect,
            "Select (M)",
            "Box selection (M) — drag to select, Delete to clear".to_owned(),
        ),
        (
            ToolKind::Pan,
            "Pan (H)",
            format!("Move canvas ({} or Middle Mouse)", prefs.shortcuts.pan),
        ),
    ];
    if prefs.workspace_mode != WorkspaceMode::Simple {
        tools.extend([
            (
                ToolKind::VectorPen,
                "Vector Pen",
                "Draw scalable vector paths (auto-creates a Vector layer)".to_owned(),
            ),
            (
                ToolKind::Move,
                "Move / Orbit",
                "Move vector paths or orbit 3D camera on canvas".to_owned(),
            ),
            (
                ToolKind::Blur,
                "Blur",
                "Soften and blur painted pixels".to_owned(),
            ),
            (
                ToolKind::Smudge,
                "Smudge",
                "Smudge and blend wet paint along strokes".to_owned(),
            ),
        ]);
    }

    egui::Grid::new("forge_tools_grid")
        .num_columns(2)
        .spacing([4.0, 4.0])
        .show(ui, |ui| {
            for (idx, (kind, label, tip)) in tools.into_iter().enumerate() {
                if ui
                    .selectable_label(active_tool == kind, label)
                    .on_hover_text(tip)
                    .clicked()
                {
                    commands.push(UiCommand::SelectTool(kind));
                }
                if idx % 2 == 1 {
                    ui.end_row();
                }
            }
        });

    ui.separator();

    // Live Brush Size & Opacity Preview Circle
    ui.horizontal(|ui| {
        let preview_size = 42.0;
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(preview_size, preview_size), egui::Sense::hover());
        ui.painter()
            .rect_filled(rect, 6.0, Color32::from_rgb(20, 22, 26));
        let radius = ((brush.size / 128.0) * (preview_size * 0.42)).clamp(2.0, preview_size * 0.44);
        let fill = if active_tool == ToolKind::Eraser {
            Color32::from_rgba_unmultiplied(220, 220, 220, (brush.opacity * 200.0) as u8)
        } else {
            Color32::from_rgba_unmultiplied(
                brush.color.r,
                brush.color.g,
                brush.color.b,
                (brush.opacity * 255.0) as u8,
            )
        };
        ui.painter().circle(
            rect.center(),
            radius,
            fill,
            Stroke::new(1.0, Color32::from_white_alpha(90)),
        );
        ui.vertical(|ui| {
            ui.label(RichText::new(format!("{:.0} px", brush.size)).strong());
            ui.small(format!("{:.0}% opacity", brush.opacity * 100.0));
        });
    });

    ui.add_space(4.0);
    ui.label("Brush Size");
    let mut changed = ui
        .add(Slider::new(&mut brush.size, 2.0..=128.0).suffix(" px"))
        .on_hover_text("Tip: Press [ or ] to resize quickly")
        .changed();

    ui.label("Opacity");
    let mut opacity_pct = brush.opacity * 100.0;
    if ui
        .add(Slider::new(&mut opacity_pct, 5.0..=100.0).suffix("%"))
        .changed()
    {
        brush.opacity = (opacity_pct / 100.0).clamp(0.05, 1.0);
        changed = true;
    }

    if prefs.workspace_mode != WorkspaceMode::Simple {
        ui.label("Hardness");
        changed |= ui
            .add(Slider::new(&mut brush.hardness, 0.0..=1.0))
            .on_hover_text("0.0 = soft airbrush, 1.0 = crisp edge")
            .changed();

        ui.label("Stroke Spacing");
        changed |= ui
            .add(Slider::new(&mut brush.spacing, 0.1..=1.0))
            .on_hover_text("Lower values produce smoother strokes")
            .changed();

        ui.horizontal(|ui| {
            changed |= ui
                .checkbox(&mut brush.pressure_size, "Pressure Size")
                .changed();
            changed |= ui
                .checkbox(&mut brush.pressure_opacity, "Pressure Opacity")
                .changed();
        });

        ui.add_space(4.0);
        ui.label(RichText::new("Brush Presets").strong());
        let presets: [(&str, f32, f32, f32, f32); 6] = [
            ("Pencil", 6.0, 0.85, 0.2, 0.9),
            ("G-Pen Ink", 12.0, 1.0, 0.12, 1.0),
            ("Airbrush", 42.0, 0.4, 0.2, 0.15),
            ("Marker", 22.0, 0.9, 0.15, 0.95),
            ("Watercolor", 28.0, 0.55, 0.25, 0.45),
            ("Anime Glow", 32.0, 0.35, 0.18, 0.1),
        ];
        egui::Grid::new("forge_brush_preset_grid")
            .num_columns(2)
            .spacing([4.0, 4.0])
            .show(ui, |ui| {
                for (idx, &(label, sz, op, sp, hd)) in presets.iter().enumerate() {
                    let active =
                        (brush.size - sz).abs() < 0.5 && (brush.hardness - hd).abs() < 0.08;
                    if ui
                        .selectable_label(active, label)
                        .on_hover_text(format!("{sz}px | {:.0}% opacity", op * 100.0))
                        .clicked()
                    {
                        brush.size = sz;
                        brush.opacity = op;
                        brush.spacing = sp;
                        brush.hardness = hd;
                        changed = true;
                    }
                    if idx % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
    }

    if changed {
        commands.push(UiCommand::UpdateBrush(*brush));
    }
}
