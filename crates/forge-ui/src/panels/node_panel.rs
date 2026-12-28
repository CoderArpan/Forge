//! Visual Node Graph editor window (`NodeGraphPanel`) with interactive link wiring
//! and live procedural preview.

use crate::config::{UiCommand, UiState};
use egui::{Color32, RichText, Stroke};
use forge_core::NodeKind;

pub fn show_node_graph_panel(
    ui: &mut egui::Ui,
    ui_state: &mut UiState,
    commands: &mut Vec<UiCommand>,
) {
    if !ui_state.node_editor_open {
        return;
    }

    let mut open = ui_state.node_editor_open;
    let mut close_clicked = false;
    egui::Window::new("Shader & Texture Node Graph")
        .open(&mut open)
        .constrain(true)
        .default_size([540.0, 360.0])
        .show(ui.ctx(), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong("Procedural DAG");
                ui.separator();
                if ui.button("Reset Default").clicked() {
                    ui_state.node_graph = Default::default();
                }
                if ui
                    .button("Bake to Raster Layer")
                    .on_hover_text("Evaluate this Node Graph across the canvas into a new layer")
                    .clicked()
                {
                    commands.push(UiCommand::ApplyNodeGraphToRaster);
                }
                if ui
                    .button("Apply to 3D Material")
                    .on_hover_text(
                        "Apply the evaluated output color & roughness to selected 3D object",
                    )
                    .clicked()
                {
                    commands.push(UiCommand::ApplyNodeGraphTo3DMaterial);
                }
                if ui.button("Close").clicked() {
                    close_clicked = true;
                }
            });
            ui.separator();

            let node_choices: Vec<(u32, String)> = ui_state
                .node_graph
                .nodes
                .iter()
                .filter(|n| !matches!(n.kind, NodeKind::Output))
                .map(|n| (n.id, format!("#{} {}", n.id, n.kind.title())))
                .collect();

            ui.horizontal(|ui| {
                // Left: Node cards, parameters, and live link wiring
                ui.vertical(|ui| {
                    ui.set_width(350.0);
                    for node in &mut ui_state.node_graph.nodes {
                        ui.group(|ui| {
                            ui.label(
                                RichText::new(format!("#{} {}", node.id, node.kind.title()))
                                    .strong(),
                            );
                            match &mut node.kind {
                                NodeKind::Checkerboard { scale } => {
                                    ui.add(egui::Slider::new(scale, 2.0..=20.0).prefix("Scale: "));
                                }
                                NodeKind::Color(rgba) => {
                                    let mut rgb = [rgba[0], rgba[1], rgba[2]];
                                    if ui.color_edit_button_rgb(&mut rgb).changed() {
                                        rgba[0] = rgb[0];
                                        rgba[1] = rgb[1];
                                        rgba[2] = rgb[2];
                                    }
                                }
                                NodeKind::Mix { factor } => {
                                    ui.add(egui::Slider::new(factor, 0.0..=1.0).prefix("Mix: "));
                                }
                                NodeKind::Scalar(val) => {
                                    ui.add(egui::Slider::new(val, 0.0..=2.0).prefix("Value: "));
                                }
                                NodeKind::Multiply | NodeKind::Output => {}
                            }
                        });
                    }

                    // Interactive Output Link selector
                    if let Some(output_node) = ui_state
                        .node_graph
                        .nodes
                        .iter()
                        .find(|n| matches!(n.kind, NodeKind::Output))
                    {
                        let out_id = output_node.id;
                        let current_src = ui_state
                            .node_graph
                            .links
                            .iter()
                            .find(|l| l.to_node == out_id && l.to_slot == 0)
                            .map(|l| l.from_node)
                            .unwrap_or(0);
                        let current_label = node_choices
                            .iter()
                            .find(|(id, _)| *id == current_src)
                            .map_or("None", |(_, s)| s.as_str());

                        ui.horizontal(|ui| {
                            ui.label("Output Source:");
                            egui::ComboBox::from_id_salt("node_output_source")
                                .selected_text(current_label)
                                .show_ui(ui, |ui| {
                                    for (id, label) in &node_choices {
                                        if ui.selectable_label(current_src == *id, label).clicked()
                                        {
                                            ui_state.node_graph.links.retain(|l| {
                                                !(l.to_node == out_id && l.to_slot == 0)
                                            });
                                            ui_state.node_graph.links.push(forge_core::NodeLink {
                                                from_node: *id,
                                                to_node: out_id,
                                                to_slot: 0,
                                            });
                                        }
                                    }
                                });
                        });
                    }
                });

                // Right: Live 96x96 procedural preview evaluated from the DAG
                ui.vertical(|ui| {
                    ui.label("Live Output Preview");
                    let size = 96.0;
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
                    let painter = ui.painter();
                    let cells = 16;
                    let cell_px = size / cells as f32;
                    for cy in 0..cells {
                        for cx in 0..cells {
                            let u = (cx as f32 + 0.5) / cells as f32;
                            let v = (cy as f32 + 0.5) / cells as f32;
                            let c = ui_state.node_graph.evaluate_output(u, v);
                            let col = Color32::from_rgb(
                                (c[0].clamp(0.0, 1.0) * 255.0) as u8,
                                (c[1].clamp(0.0, 1.0) * 255.0) as u8,
                                (c[2].clamp(0.0, 1.0) * 255.0) as u8,
                            );
                            let min = egui::pos2(
                                rect.min.x + cx as f32 * cell_px,
                                rect.min.y + cy as f32 * cell_px,
                            );
                            let max = egui::pos2(min.x + cell_px, min.y + cell_px);
                            painter.rect_filled(egui::Rect::from_min_max(min, max), 0.0, col);
                        }
                    }
                    painter.rect_stroke(
                        rect,
                        2.0,
                        Stroke::new(1.0, Color32::GRAY),
                        egui::StrokeKind::Outside,
                    );
                    ui.small(format!("{} links active", ui_state.node_graph.links.len()));
                });
            });
        });
    ui_state.node_editor_open = open && !close_clicked;
}
