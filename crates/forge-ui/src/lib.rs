//! Beginner-friendly `egui` editor UI for FORGE.
//!
//! Communicates with the document engine strictly via [`UiCommand`]s.

pub mod config;
pub mod panels;
pub mod theme;

pub use config::{
    ShortcutMap, StudioRightTab, UiCommand, UiPreferences, UiState, UiStatus, WorkspaceMode,
};

use egui::{Color32, RichText};
use forge_document::Document;
use forge_tools::{BrushSettings, ToolKind};
use panels::{
    ai_panel::show_ai_panel,
    asset_hub_panel::show_asset_hub_panel,
    color_panel::show_color_panel,
    command_palette::{show_command_palette, show_context_menu},
    layers_panel::show_layers_panel,
    main_toolbar::show_main_toolbar,
    node_panel::show_node_graph_panel,
    properties_panel::show_properties_panel,
    scene3d_panel::show_scene3d_panel,
    timeline_panel::show_timeline_panel,
    tool_options::show_tool_options,
};
use theme::apply_forge_theme;

/// Draw the FORGE editor panels and return any commands triggered this frame.
pub fn draw_editor_ui(
    ui: &mut egui::Ui,
    doc: &Document,
    active_tool: ToolKind,
    brush: &mut BrushSettings,
    status: UiStatus,
    prefs: &mut UiPreferences,
    ui_state: &mut UiState,
) -> Vec<UiCommand> {
    let mut commands = Vec::new();

    // Accessibility: UI scale & cohesive FORGE theme
    ui.ctx().set_zoom_factor(prefs.ui_scale.clamp(0.85, 1.5));
    apply_forge_theme(ui.ctx(), prefs.high_contrast);

    if status.has_autosave {
        egui::Panel::top("forge_recovery_bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Unsaved crash-recovery backup found.").strong());
                if ui.button("Recover Backup").clicked() {
                    commands.push(UiCommand::RecoverAutosave);
                }
                if ui.button("Dismiss").clicked() {
                    commands.push(UiCommand::DismissAutosave);
                }
            });
        });
    }

    show_main_toolbar(ui, status, prefs, ui_state, &mut commands);

    // Left Panel: Tools + Color
    egui::Panel::left("forge_tools_panel")
        .default_size(prefs.side_panel_width)
        .resizable(true)
        .show(ui, |ui| {
            show_tool_options(ui, active_tool, brush, prefs, &mut commands);
            show_color_panel(ui, brush, &mut commands);

            if prefs.workspace_mode == WorkspaceMode::Simple {
                ui.separator();
                ui.small("Quick Start:");
                ui.small("1. Pick a swatch & draw");
                ui.small("2. Scroll to zoom, Middle-drag to pan");
                ui.small("3. Right-click canvas or Ctrl+K for more");
            }
        });

    // Right Panel: Navigator + Layers / 3D Studio / Properties
    egui::Panel::right("forge_layers_panel")
        .default_size(prefs.side_panel_width)
        .resizable(true)
        .show(ui, |ui| {
            if prefs.workspace_mode == WorkspaceMode::Studio {
                // Krita-style Navigator / Overview card
                ui.group(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Navigator").strong().size(12.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Fit").clicked() {
                                commands.push(UiCommand::ResetView);
                            }
                            ui.small(format!("{:.0}%", status.zoom * 100.0));
                        });
                    });
                    let aspect =
                        (doc.size.width as f32 / doc.size.height.max(1) as f32).clamp(0.4, 2.4);
                    let box_h = 44.0;
                    let box_w = (box_h * aspect).min(ui.available_width());
                    let (nav_rect, _) =
                        ui.allocate_exact_size(egui::vec2(box_w, box_h), egui::Sense::hover());
                    ui.painter()
                        .rect_filled(nav_rect, 3.0, Color32::from_rgb(20, 22, 28));
                    ui.painter().rect_stroke(
                        nav_rect,
                        3.0,
                        egui::Stroke::new(1.0, Color32::from_rgb(70, 78, 96)),
                        egui::StrokeKind::Outside,
                    );
                });

                ui.horizontal(|ui| {
                    for (tab, label) in [
                        (StudioRightTab::Layers, "Layers"),
                        (StudioRightTab::Scene3D, "3D Studio"),
                        (StudioRightTab::Properties, "Properties"),
                    ] {
                        if ui
                            .selectable_label(ui_state.studio_right_tab == tab, label)
                            .clicked()
                        {
                            ui_state.studio_right_tab = tab;
                        }
                    }
                });
                ui.separator();

                egui::ScrollArea::vertical().show(ui, |ui| match ui_state.studio_right_tab {
                    StudioRightTab::Layers => {
                        show_layers_panel(ui, doc, prefs, ui_state, &mut commands);
                    }
                    StudioRightTab::Scene3D => {
                        if doc.active_layer().and_then(|l| l.as_scene3d()).is_some() {
                            show_scene3d_panel(ui, doc, &mut commands);
                        } else {
                            ui.small("Select or create a + 3D layer to use 3D Studio.");
                            if ui.button("+ Add 3D Layer").clicked() {
                                commands.push(UiCommand::Add3DLayer);
                            }
                        }
                    }
                    StudioRightTab::Properties => {
                        show_properties_panel(ui, doc, status);
                    }
                });
            } else {
                show_layers_panel(ui, doc, prefs, ui_state, &mut commands);
                show_scene3d_panel(ui, doc, &mut commands);
                if prefs.workspace_mode != WorkspaceMode::Simple {
                    show_properties_panel(ui, doc, status);
                }
            }
        });

    // Studio Mode: Timeline Panel
    if prefs.workspace_mode == WorkspaceMode::Studio {
        show_timeline_panel(ui, doc, ui_state, &mut commands);
    }

    // Bottom Status Bar
    egui::Panel::bottom("forge_status_bar").show(ui, |ui| {
        ui.horizontal(|ui| {
            let dirty_mark = if doc.modified { " *" } else { "" };
            let bounds_label = if doc.infinite_canvas {
                "Infinite Canvas".to_owned()
            } else {
                format!("{}×{} px", doc.size.width, doc.size.height)
            };
            ui.label(format!(
                "{}{} | {} | Mode: {}",
                doc.name,
                dirty_mark,
                bounds_label,
                prefs.workspace_mode.label()
            ));
            ui.separator();
            ui.label(format!(
                "RAM tiles: {:.1} MB",
                status.cpu_tile_bytes as f64 / (1024.0 * 1024.0)
            ));
            ui.separator();
            ui.label(format!("GPU tiles: {}", status.cached_gpu_tiles));
            ui.separator();
            let mode = if status.is_cpu_fallback {
                "Backend: CPU Fallback"
            } else {
                "Backend: wgpu GPU"
            };
            ui.label(mode);
        });
    });

    show_command_palette(ui, ui_state, &mut commands);
    show_context_menu(ui, ui_state, &mut commands);
    show_node_graph_panel(ui, ui_state, &mut commands);
    show_asset_hub_panel(ui, ui_state, &mut commands);
    show_ai_panel(ui, ui_state, &mut commands);

    // Active Box Selection overlay (M)
    if let Some([sx, sy, sw, sh]) = ui_state.selection_screen_rect
        && sw > 1.0
        && sh > 1.0
    {
        let painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::unique("forge_selection_box"),
        ));
        let rect = egui::Rect::from_min_size(egui::pos2(sx, sy), egui::vec2(sw, sh));
        painter.rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(59, 130, 246, 28));
        painter.rect_stroke(
            rect,
            0.0,
            egui::Stroke::new(1.5, Color32::from_rgb(59, 130, 246)),
            egui::StrokeKind::Outside,
        );
    }

    // On-canvas brush/eraser cursor preview ring
    if active_tool != ToolKind::Pan
        && !ui.ctx().is_pointer_over_egui()
        && !ui_state.command_palette_open
        && let Some([cx, cy]) = status.cursor_pos
    {
        let radius = ((brush.size * 0.5) * status.zoom).max(1.5);
        let painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::unique("forge_brush_cursor"),
        ));
        painter.circle_stroke(
            egui::pos2(cx, cy),
            radius,
            egui::Stroke::new(1.5, Color32::from_rgba_unmultiplied(30, 30, 30, 200)),
        );
        painter.circle_stroke(
            egui::pos2(cx, cy),
            (radius - 1.5).max(0.5),
            egui::Stroke::new(1.0, Color32::from_rgba_unmultiplied(245, 245, 245, 200)),
        );
    }

    commands
}
