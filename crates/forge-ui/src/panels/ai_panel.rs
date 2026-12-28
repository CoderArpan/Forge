//! Universal AI Drawing Studio (`AiStudioPanel`) allowing any AI provider to draw on FORGE.

use crate::config::{UiCommand, UiState};
use egui::RichText;
use forge_core::AiProviderKind;

pub fn show_ai_panel(ui: &mut egui::Ui, ui_state: &mut UiState, commands: &mut Vec<UiCommand>) {
    if !ui_state.ai_studio_open {
        return;
    }

    let mut open = ui_state.ai_studio_open;
    egui::Window::new("AI Drawing Studio (Connect Any AI)")
        .open(&mut open)
        .default_size([460.0, 360.0])
        .show(ui.ctx(), |ui| {
            ui.label(RichText::new("Connect Any AI Provider").strong());
            ui.horizontal(|ui| {
                ui.label("Provider:");
                egui::ComboBox::from_id_salt("ai_provider_combo")
                    .selected_text(ui_state.ai_config.provider.label())
                    .show_ui(ui, |ui| {
                        for kind in AiProviderKind::ALL {
                            if ui
                                .selectable_label(ui_state.ai_config.provider == kind, kind.label())
                                .clicked()
                            {
                                ui_state.ai_config.provider = kind;
                                ui_state.ai_config.endpoint_url =
                                    kind.default_endpoint().to_owned();
                                ui_state.ai_config.model = kind.default_model().to_owned();
                            }
                        }
                    });
            });

            if ui_state.ai_config.provider != AiProviderKind::OfflineDemo {
                ui.horizontal(|ui| {
                    ui.label("Endpoint:");
                    ui.text_edit_singleline(&mut ui_state.ai_config.endpoint_url);
                });
                ui.horizontal(|ui| {
                    ui.label("Model:     ");
                    ui.text_edit_singleline(&mut ui_state.ai_config.model);
                });
                ui.horizontal(|ui| {
                    ui.label("API Key:   ");
                    ui.add(
                        egui::TextEdit::singleline(&mut ui_state.ai_config.api_key)
                            .password(true)
                            .hint_text("Optional for local Ollama/LM Studio"),
                    );
                });
            } else {
                ui.small("Offline Built-in AI works immediately with zero API key.");
            }

            ui.separator();
            ui.label("Describe what the AI should draw or build in 3D:");
            ui.add(
                egui::TextEdit::multiline(&mut ui_state.ai_prompt)
                    .desired_rows(3)
                    .desired_width(f32::INFINITY)
                    .hint_text("e.g. Draw an anime sunset mountain, or add a 3D sphere and torus"),
            );

            ui.horizontal(|ui| {
                if ui
                    .button("Generate & Draw on Canvas")
                    .on_hover_text("Ask the connected AI to draw strokes/shapes onto the canvas")
                    .clicked()
                    && !ui_state.ai_prompt.trim().is_empty()
                {
                    commands.push(UiCommand::RunAiDraw {
                        config: ui_state.ai_config.clone(),
                        prompt: ui_state.ai_prompt.clone(),
                    });
                }
            });

            if !ui_state.ai_status.is_empty() {
                ui.separator();
                ui.small(&ui_state.ai_status);
            }

            ui.separator();
            ui.collapsing("Antigravity MCP Connection", |ui| {
                ui.small(
                    "Connect Google Antigravity directly to FORGE via stdio MCP (forge-cli mcp):",
                );
                let snippet = "{\n  \"mcpServers\": {\n    \"forge\": {\n      \"command\": \"forge-cli\",\n      \"args\": [\"mcp\"]\n    }\n  }\n}";
                ui.code(snippet);
                if ui.button("Copy Antigravity MCP Config").clicked() {
                    ui.ctx().copy_text(snippet.to_owned());
                    ui_state.ai_status =
                        "Copied Antigravity mcp_config.json snippet to clipboard!".to_owned();
                }
            });
        });
    ui_state.ai_studio_open = open;
}
