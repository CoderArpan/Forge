//! Main top toolbar with clean File menu, undo/redo, zoom, workspace mode, and accessibility.

use crate::config::{UiCommand, UiPreferences, UiState, UiStatus, WorkspaceMode};
use crate::theme::ACCENT_BLUE;
use egui::RichText;

pub fn show_main_toolbar(
    ui: &mut egui::Ui,
    status: UiStatus,
    prefs: &mut UiPreferences,
    ui_state: &mut UiState,
    commands: &mut Vec<UiCommand>,
) {
    egui::Panel::top("forge_top_bar").show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("FORGE")
                    .strong()
                    .size(16.0)
                    .color(ACCENT_BLUE),
            );
            ui.separator();

            ui.menu_button("File", |ui| {
                if ui.button("New Canvas (1280×720)").clicked() {
                    commands.push(UiCommand::NewDocument {
                        width: 1280,
                        height: 720,
                    });
                    ui.close();
                }
                if ui.button("New Infinite Canvas").clicked() {
                    commands.push(UiCommand::NewInfiniteDocument);
                    ui.close();
                }
                if ui.button("New HD Canvas (1920×1080)").clicked() {
                    commands.push(UiCommand::NewDocument {
                        width: 1920,
                        height: 1080,
                    });
                    ui.close();
                }
                ui.separator();
                if ui
                    .button(format!("Save .forge ({})", prefs.shortcuts.save))
                    .clicked()
                {
                    commands.push(UiCommand::SaveProject);
                    ui.close();
                }
                if ui.button("Open .forge (Ctrl+O)").clicked() {
                    commands.push(UiCommand::LoadProject);
                    ui.close();
                }
                ui.separator();
                if ui.button("Export PNG (Ctrl+E)").clicked() {
                    commands.push(UiCommand::ExportPng);
                    ui.close();
                }
                if ui.button("Export OpenRaster (.ora)").clicked() {
                    commands.push(UiCommand::ExportOra);
                    ui.close();
                }
                if ui.button("Import OpenRaster (.ora)").clicked() {
                    commands.push(UiCommand::ImportOra);
                    ui.close();
                }
                if ui.button("Export SVG (Vector Layer)").clicked() {
                    commands.push(UiCommand::ExportSvg);
                    ui.close();
                }
                if ui
                    .button("Import Image (Background)")
                    .on_hover_text("Load a PNG/JPEG background image onto a raster layer")
                    .clicked()
                {
                    commands.push(UiCommand::ImportImage);
                    ui.close();
                }
                if ui.button("Import SVG").clicked() {
                    commands.push(UiCommand::ImportSvg);
                    ui.close();
                }
                if ui
                    .button("Import SVG Sequence (Animation)")
                    .on_hover_text("Select multiple .svg files to load as frame-by-frame animation")
                    .clicked()
                {
                    commands.push(UiCommand::ImportSvgSequence);
                    ui.close();
                }
            });

            if ui
                .button("Save")
                .on_hover_text(format!("Save .forge project ({})", prefs.shortcuts.save))
                .clicked()
            {
                commands.push(UiCommand::SaveProject);
            }
            if ui
                .button("Export PNG")
                .on_hover_text("Export flattened artwork as PNG (Ctrl+E)")
                .clicked()
            {
                commands.push(UiCommand::ExportPng);
            }

            ui.separator();
            if ui
                .add_enabled(status.can_undo, egui::Button::new("Undo"))
                .on_hover_text(format!("Undo last stroke ({})", prefs.shortcuts.undo))
                .clicked()
            {
                commands.push(UiCommand::Undo);
            }
            if ui
                .add_enabled(status.can_redo, egui::Button::new("Redo"))
                .on_hover_text(format!("Redo ({})", prefs.shortcuts.redo))
                .clicked()
            {
                commands.push(UiCommand::Redo);
            }

            ui.separator();
            if ui
                .button("-")
                .on_hover_text("Zoom out (Scroll Down)")
                .clicked()
            {
                commands.push(UiCommand::ZoomOut);
            }
            ui.label(format!("{:.0}%", status.zoom * 100.0));
            if ui
                .button("+")
                .on_hover_text("Zoom in (Scroll Up)")
                .clicked()
            {
                commands.push(UiCommand::ZoomIn);
            }
            if ui
                .button("Reset")
                .on_hover_text("Center canvas and reset zoom")
                .clicked()
            {
                commands.push(UiCommand::ResetView);
            }
            if ui
                .button("Infinite")
                .on_hover_text("Toggle unbounded Infinite Canvas mode")
                .clicked()
            {
                commands.push(UiCommand::ToggleInfiniteCanvas);
            }

            ui.separator();
            ui.label("Mode:");
            for mode in [
                WorkspaceMode::Simple,
                WorkspaceMode::Artist,
                WorkspaceMode::Studio,
            ] {
                if ui
                    .selectable_label(prefs.workspace_mode == mode, mode.label())
                    .on_hover_text(match mode {
                        WorkspaceMode::Simple => "Beginner-friendly essentials",
                        WorkspaceMode::Artist => "Full illustration, vector & brush presets",
                        WorkspaceMode::Studio => "Advanced timeline, 3D & properties",
                    })
                    .clicked()
                {
                    prefs.workspace_mode = mode;
                    commands.push(UiCommand::PreferencesChanged);
                }
            }

            ui.separator();
            ui.menu_button("Extras", |ui| {
                if ui.button("Shader & Texture Node Graph").clicked() {
                    ui_state.node_editor_open = !ui_state.node_editor_open;
                    ui.close();
                }
                if ui.button("Asset Hub (PolyHaven / Sketchfab)").clicked() {
                    ui_state.asset_hub_open = !ui_state.asset_hub_open;
                    ui.close();
                }
                if ui.button("Fill Sky Gradient").clicked() {
                    commands.push(UiCommand::FillLinearGradient);
                    ui.close();
                }
            });
            if ui
                .button("AI Draw")
                .on_hover_text("Connect any AI (Ollama, OpenAI, Gemini, Claude, Offline) to draw")
                .clicked()
            {
                ui_state.ai_studio_open = !ui_state.ai_studio_open;
            }
            if ui
                .button("Commands")
                .on_hover_text(format!(
                    "Searchable command palette ({})",
                    prefs.shortcuts.command_palette
                ))
                .clicked()
            {
                ui_state.command_palette_open = !ui_state.command_palette_open;
            }
            if ui
                .button("UI")
                .on_hover_text("Adjust UI scale and high contrast")
                .clicked()
            {
                ui_state.show_accessibility_popup = !ui_state.show_accessibility_popup;
            }
        });

        if ui_state.show_accessibility_popup {
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("UI Scale:");
                if ui
                    .add(egui::Slider::new(&mut prefs.ui_scale, 0.85..=1.5).suffix("x"))
                    .changed()
                {
                    commands.push(UiCommand::PreferencesChanged);
                }
                if ui
                    .checkbox(&mut prefs.high_contrast, "High Contrast")
                    .changed()
                {
                    commands.push(UiCommand::PreferencesChanged);
                }
                if ui.button("Done").clicked() {
                    ui_state.show_accessibility_popup = false;
                }
            });
        }
    });
}
