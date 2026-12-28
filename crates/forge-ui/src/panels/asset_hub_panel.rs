//! Built-in Asset Hub UI (`AssetHubPanel`) for searching & importing PolyHaven (CC0)
//! and Sketchfab 3D assets via FORGE's in-built MCP connector.

use crate::config::{UiCommand, UiState};
use egui::RichText;

pub fn show_asset_hub_panel(
    ui: &mut egui::Ui,
    ui_state: &mut UiState,
    commands: &mut Vec<UiCommand>,
) {
    if !ui_state.asset_hub_open {
        return;
    }

    let mut open = ui_state.asset_hub_open;
    egui::Window::new("Asset Hub (PolyHaven & Sketchfab MCP)")
        .open(&mut open)
        .default_size([440.0, 320.0])
        .show(ui.ctx(), |ui| {
            ui.horizontal(|ui| {
                ui.label("Search:");
                ui.text_edit_singleline(&mut ui_state.asset_hub_query);
            });
            ui.small("Built-in MCP Asset Hub — 1-click import into 3D Studio.");
            ui.separator();

            let hits = ui_state.asset_hub.search(&ui_state.asset_hub_query, None);
            if hits.is_empty() {
                ui.label("No matching assets found.");
            } else {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for entry in hits {
                        ui.group(|ui| {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(&entry.title).strong());
                                    ui.small(format!(
                                        "{} | {} | {}",
                                        entry.provider.label(),
                                        entry.license,
                                        entry.author
                                    ));
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if let Some(obj) = &entry.inline_obj {
                                            if ui.button("Import 3D").clicked() {
                                                commands.push(UiCommand::ImportHubAsset {
                                                    title: entry.title.clone(),
                                                    obj_data: obj.clone(),
                                                });
                                            }
                                        } else {
                                            ui.small("HDRI/Env");
                                        }
                                    },
                                );
                            });
                        });
                    }
                });
            }
        });
    ui_state.asset_hub_open = open;
}
