//! Artist/Studio document & memory diagnostics panel (`PropertiesPanel`).

use crate::config::UiStatus;
use forge_document::Document;

pub fn show_properties_panel(ui: &mut egui::Ui, doc: &Document, status: UiStatus) {
    ui.separator();
    ui.heading("Properties");
    ui.label(format!("Canvas: {}×{} px", doc.size.width, doc.size.height));
    ui.label(format!("Color Space: {:?}", doc.color_space));
    ui.label(format!("Layers: {}", doc.layers.len()));
    ui.label(format!(
        "CPU Tiles: {:.2} MB",
        status.cpu_tile_bytes as f64 / (1024.0 * 1024.0)
    ));
    ui.label(format!("GPU Cached Tiles: {}", status.cached_gpu_tiles));
}
