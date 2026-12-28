//! Layer stack panel (`LayersPanel`) with type badges, double-click rename, blend modes, and clipping.

use crate::config::{UiCommand, UiPreferences, UiState, WorkspaceMode};
use crate::theme::{ACCENT_BLUE, CARD_BG};
use egui::{Color32, CornerRadius, Margin, RichText, Slider, Stroke};
use forge_color::BlendMode;
use forge_document::{Document, LayerContent};

pub fn show_layers_panel(
    ui: &mut egui::Ui,
    doc: &Document,
    prefs: &UiPreferences,
    ui_state: &mut UiState,
    commands: &mut Vec<UiCommand>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Layers").strong().size(14.0));
        if prefs.workspace_mode == WorkspaceMode::Simple {
            if ui
                .button("+ New Layer")
                .on_hover_text("Add a new transparent drawing layer")
                .clicked()
            {
                commands.push(UiCommand::AddLayer);
            }
        } else {
            if ui
                .button("+ Raster")
                .on_hover_text("Create a new transparent raster layer")
                .clicked()
            {
                commands.push(UiCommand::AddLayer);
            }
            if ui
                .button("+ Vector")
                .on_hover_text("Create a new scalable vector layer")
                .clicked()
            {
                commands.push(UiCommand::AddVectorLayer);
            }
            if ui
                .button("+ Anim")
                .on_hover_text("Create a frame-by-frame animation layer")
                .clicked()
            {
                commands.push(UiCommand::AddAnimationLayer);
            }
            if ui
                .button("+ 3D")
                .on_hover_text("Create a beginner-friendly 3D scene layer")
                .clicked()
            {
                commands.push(UiCommand::Add3DLayer);
            }
            if ui
                .button("Trace Anime")
                .on_hover_text("Trace active image/layer into clean anime vector ink outlines")
                .clicked()
            {
                commands.push(UiCommand::TraceActiveLayerToAnime);
            }
        }
    });
    ui.small("Double-click a layer name to rename.");
    ui.separator();

    for layer in doc.layers.iter().rev() {
        let is_active = doc.active_layer_id == Some(layer.id);
        let border = if is_active {
            Stroke::new(1.5, ACCENT_BLUE)
        } else {
            Stroke::new(1.0, Color32::from_rgb(46, 50, 62))
        };

        egui::Frame::new()
            .fill(CARD_BG)
            .stroke(border)
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::same(6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let vis_label = if layer.visible { "On" } else { "Off" };
                    if ui
                        .button(vis_label)
                        .on_hover_text("Toggle layer visibility")
                        .clicked()
                    {
                        commands.push(UiCommand::ToggleLayerVisibility(layer.id));
                    }

                    let badge = match &layer.content {
                        LayerContent::Raster(_) => "2D",
                        LayerContent::Vector(_) => "Vec",
                        LayerContent::Animation(_) => "Anim",
                        LayerContent::Scene3D(_) => "3D",
                    };
                    ui.small(RichText::new(format!("[{badge}]")).color(Color32::GRAY));

                    if ui_state.renaming_layer == Some(layer.id) {
                        let resp = ui.text_edit_singleline(&mut ui_state.rename_buffer);
                        if resp.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            let new_name = ui_state.rename_buffer.trim().to_owned();
                            if !new_name.is_empty() {
                                commands.push(UiCommand::RenameLayer {
                                    id: layer.id,
                                    name: new_name,
                                });
                            }
                            ui_state.renaming_layer = None;
                        }
                    } else {
                        let resp = ui.selectable_label(is_active, &layer.name);
                        if resp.double_clicked() {
                            ui_state.renaming_layer = Some(layer.id);
                            ui_state.rename_buffer = layer.name.clone();
                        } else if resp.clicked() {
                            commands.push(UiCommand::SelectLayer(layer.id));
                        }
                    }
                });

                ui.horizontal(|ui| {
                    let mut op_pct = layer.opacity * 100.0;
                    if ui
                        .add(Slider::new(&mut op_pct, 0.0..=100.0).suffix("%"))
                        .on_hover_text("Layer opacity")
                        .changed()
                    {
                        commands.push(UiCommand::SetLayerOpacity {
                            id: layer.id,
                            opacity: (op_pct / 100.0).clamp(0.0, 1.0),
                        });
                    }
                    if ui.small_button("Up").on_hover_text("Move up").clicked() {
                        commands.push(UiCommand::MoveLayer {
                            id: layer.id,
                            delta: 1,
                        });
                    }
                    if ui.small_button("Dn").on_hover_text("Move down").clicked() {
                        commands.push(UiCommand::MoveLayer {
                            id: layer.id,
                            delta: -1,
                        });
                    }
                    if doc.layers.len() > 1
                        && ui
                            .small_button("Del")
                            .on_hover_text("Delete layer")
                            .clicked()
                    {
                        commands.push(UiCommand::DeleteLayer(layer.id));
                    }
                });

                if prefs.workspace_mode != WorkspaceMode::Simple {
                    ui.horizontal(|ui| {
                        let mut mode = layer.blend_mode;
                        egui::ComboBox::from_id_salt(("blend_mode", layer.id))
                            .selected_text(mode.label())
                            .width(95.0)
                            .show_ui(ui, |ui| {
                                for candidate in BlendMode::ALL {
                                    if ui
                                        .selectable_value(&mut mode, candidate, candidate.label())
                                        .changed()
                                    {
                                        commands.push(UiCommand::SetLayerBlendMode {
                                            id: layer.id,
                                            blend_mode: candidate,
                                        });
                                    }
                                }
                            });
                        let mut clipped = layer.clipped_to_below;
                        if ui
                            .checkbox(&mut clipped, "Clip")
                            .on_hover_text("Clip to the alpha of the layer below")
                            .changed()
                        {
                            commands.push(UiCommand::SetLayerClipped {
                                id: layer.id,
                                clipped,
                            });
                        }
                    });
                }
            });
        ui.add_space(3.0);
    }
}
