//! Searchable command palette (`Ctrl+K`) and contextual right-click canvas menu.

use crate::config::{UiCommand, UiState};
use forge_tools::ToolKind;

struct PaletteAction {
    label: &'static str,
    shortcut: &'static str,
    build: fn() -> UiCommand,
}

const ACTIONS: &[PaletteAction] = &[
    PaletteAction {
        label: "Select Brush Tool",
        shortcut: "B",
        build: || UiCommand::SelectTool(ToolKind::Brush),
    },
    PaletteAction {
        label: "Select Eraser Tool",
        shortcut: "E",
        build: || UiCommand::SelectTool(ToolKind::Eraser),
    },
    PaletteAction {
        label: "Select Pan Tool",
        shortcut: "H",
        build: || UiCommand::SelectTool(ToolKind::Pan),
    },
    PaletteAction {
        label: "Add New Layer",
        shortcut: "",
        build: || UiCommand::AddLayer,
    },
    PaletteAction {
        label: "Undo Last Stroke",
        shortcut: "Ctrl+Z",
        build: || UiCommand::Undo,
    },
    PaletteAction {
        label: "Redo Stroke",
        shortcut: "Ctrl+Shift+Z",
        build: || UiCommand::Redo,
    },
    PaletteAction {
        label: "Reset Canvas View",
        shortcut: "",
        build: || UiCommand::ResetView,
    },
    PaletteAction {
        label: "Save Project (.forge)",
        shortcut: "Ctrl+S",
        build: || UiCommand::SaveProject,
    },
    PaletteAction {
        label: "Open Project (.forge)",
        shortcut: "Ctrl+O",
        build: || UiCommand::LoadProject,
    },
    PaletteAction {
        label: "Export PNG",
        shortcut: "Ctrl+E",
        build: || UiCommand::ExportPng,
    },
    PaletteAction {
        label: "Add Vector Layer",
        shortcut: "",
        build: || UiCommand::AddVectorLayer,
    },
    PaletteAction {
        label: "Import Image (Background)",
        shortcut: "",
        build: || UiCommand::ImportImage,
    },
    PaletteAction {
        label: "Fill Sky Linear Gradient",
        shortcut: "",
        build: || UiCommand::FillLinearGradient,
    },
    PaletteAction {
        label: "Import SVG",
        shortcut: "",
        build: || UiCommand::ImportSvg,
    },
    PaletteAction {
        label: "Import SVG Sequence (Animation)",
        shortcut: "",
        build: || UiCommand::ImportSvgSequence,
    },
    PaletteAction {
        label: "Export SVG",
        shortcut: "",
        build: || UiCommand::ExportSvg,
    },
    PaletteAction {
        label: "Add Animation Layer",
        shortcut: "",
        build: || UiCommand::AddAnimationLayer,
    },
    PaletteAction {
        label: "Toggle Animation Playback",
        shortcut: "",
        build: || UiCommand::TogglePlayback,
    },
    PaletteAction {
        label: "Export Animated GIF",
        shortcut: "",
        build: || UiCommand::ExportGif,
    },
    PaletteAction {
        label: "Export PNG Sequence",
        shortcut: "",
        build: || UiCommand::ExportPngSequence,
    },
    PaletteAction {
        label: "Toggle Infinite Canvas",
        shortcut: "",
        build: || UiCommand::ToggleInfiniteCanvas,
    },
];

pub fn show_command_palette(
    ui: &mut egui::Ui,
    ui_state: &mut UiState,
    commands: &mut Vec<UiCommand>,
) {
    if !ui_state.command_palette_open {
        return;
    }

    let mut open = ui_state.command_palette_open;
    egui::Window::new("Command Palette")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_TOP, [0.0, 64.0])
        .show(ui.ctx(), |ui| {
            let edit = ui.text_edit_singleline(&mut ui_state.command_query);
            edit.request_focus();
            ui.separator();

            let q = ui_state.command_query.trim().to_lowercase();
            for action in ACTIONS {
                if !q.is_empty() && !action.label.to_lowercase().contains(&q) {
                    continue;
                }
                ui.horizontal(|ui| {
                    if ui.button(action.label).clicked() {
                        commands.push((action.build)());
                        ui_state.command_palette_open = false;
                        ui_state.command_query.clear();
                    }
                    if !action.shortcut.is_empty() {
                        ui.small(action.shortcut);
                    }
                });
            }
        });
    ui_state.command_palette_open = open;
}

pub fn show_context_menu(ui: &mut egui::Ui, ui_state: &mut UiState, commands: &mut Vec<UiCommand>) {
    let Some([x, y]) = ui_state.context_menu_pos else {
        return;
    };

    let mut close = false;
    egui::Area::new(egui::Id::unique("forge_canvas_context_menu"))
        .fixed_pos(egui::pos2(x, y))
        .order(egui::Order::Foreground)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_min_width(140.0);
                if ui.button("Brush (B)").clicked() {
                    commands.push(UiCommand::SelectTool(ToolKind::Brush));
                    close = true;
                }
                if ui.button("Eraser (E)").clicked() {
                    commands.push(UiCommand::SelectTool(ToolKind::Eraser));
                    close = true;
                }
                ui.separator();
                if ui.button("Add Layer").clicked() {
                    commands.push(UiCommand::AddLayer);
                    close = true;
                }
                if ui.button("Reset View").clicked() {
                    commands.push(UiCommand::ResetView);
                    close = true;
                }
                if ui.button("Export PNG").clicked() {
                    commands.push(UiCommand::ExportPng);
                    close = true;
                }
                ui.separator();
                if ui.button("Close").clicked() {
                    close = true;
                }
            });
        });

    if close {
        ui_state.context_menu_pos = None;
    }
}
