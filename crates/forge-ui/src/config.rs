//! Workspace modes, configurable shortcuts, accessibility settings, and persistent UI preferences.

use forge_3d::{InteractionMode3D, MeshPrimitive, Modifier3D, SculptMode};
use forge_assets::AssetHubClient;
use forge_color::{BlendMode, ColorRgba8};
use forge_core::{AiConnectionConfig, AiPlanResponse, EntityId, NodeGraph};
use forge_tools::{BrushSettings, ToolKind};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Three progressive workspace configurations tailored to user experience level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum WorkspaceMode {
    /// Essential drawing tools, basic layers, guided beginner-friendly interface.
    #[default]
    Simple,
    /// Full drawing toolbar, brush presets, color controls, and properties.
    Artist,
    /// Advanced editing panels including timeline and compositing properties.
    Studio,
}

impl WorkspaceMode {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Simple => "Simple",
            Self::Artist => "Artist",
            Self::Studio => "Studio",
        }
    }
}

/// Configurable keyboard shortcut labels (persisted across restarts).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShortcutMap {
    pub brush: String,
    pub eraser: String,
    pub pan: String,
    pub undo: String,
    pub redo: String,
    pub save: String,
    pub command_palette: String,
}

impl Default for ShortcutMap {
    fn default() -> Self {
        Self {
            brush: "B".to_owned(),
            eraser: "E".to_owned(),
            pan: "H".to_owned(),
            undo: "Ctrl+Z".to_owned(),
            redo: "Ctrl+Shift+Z".to_owned(),
            save: "Ctrl+S".to_owned(),
            command_palette: "Ctrl+K".to_owned(),
        }
    }
}

/// Persistent UI layout and accessibility preferences.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiPreferences {
    pub workspace_mode: WorkspaceMode,
    pub ui_scale: f32,
    pub high_contrast: bool,
    pub side_panel_width: f32,
    pub shortcuts: ShortcutMap,
}

impl Default for UiPreferences {
    fn default() -> Self {
        Self {
            workspace_mode: WorkspaceMode::Simple,
            ui_scale: 1.0,
            high_contrast: false,
            side_panel_width: 220.0,
            shortcuts: ShortcutMap::default(),
        }
    }
}

impl UiPreferences {
    /// Platform-appropriate user preferences file path.
    #[must_use]
    pub fn prefs_path() -> PathBuf {
        let base = std::env::var_os("APPDATA")
            .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        base.join("forge-creative").join("ui_prefs.json")
    }

    /// Load preferences from disk or fall back to beginner-friendly defaults.
    #[must_use]
    pub fn load_or_default() -> Self {
        let path = Self::prefs_path();
        let Ok(bytes) = std::fs::read(&path) else {
            return Self::default();
        };
        serde_json::from_slice(&bytes).unwrap_or_default()
    }

    /// Persist preferences to disk without blocking the UI on failure.
    pub fn save(&self) {
        let path = Self::prefs_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_vec_pretty(self) {
            let _ = std::fs::write(path, json);
        }
    }
}

/// Explicit commands emitted by the UI to the application controller.
#[derive(Debug, Clone)]
pub enum UiCommand {
    NewDocument {
        width: u32,
        height: u32,
    },
    NewInfiniteDocument,
    ToggleInfiniteCanvas,
    SaveProject,
    LoadProject,
    ExportPng,
    ExportOra,
    ImportOra,
    RecoverAutosave,
    DismissAutosave,
    Undo,
    Redo,
    ResetView,
    ZoomIn,
    ZoomOut,
    SelectTool(ToolKind),
    UpdateBrush(BrushSettings),
    AddLayer,
    AddVectorLayer,
    AddAnimationLayer,
    Add3DLayer,
    Add3DPrimitive(MeshPrimitive),
    Update3DCamera {
        yaw_deg: f32,
        pitch_deg: f32,
        distance: f32,
    },
    Update3DObject {
        index: usize,
        pos: [f32; 3],
        rot_deg: [f32; 3],
        scale: [f32; 3],
        color: ColorRgba8,
    },
    Select3DObject(usize),
    Delete3DObject(usize),
    Duplicate3DObject(usize),
    Update3DSceneFlags {
        show_grid: bool,
        wireframe: bool,
    },
    Render3DPathTraced {
        samples: u32,
    },
    ApplyNodeGraphToRaster,
    ApplyNodeGraphTo3DMaterial,
    TraceActiveLayerToAnime,
    ImportHubAsset {
        title: String,
        obj_data: String,
    },
    RunAiDraw {
        config: AiConnectionConfig,
        prompt: String,
    },
    ApplyAiPlan(AiPlanResponse),
    Set3DMode(InteractionMode3D),
    Subdivide3DObject(usize),
    Extrude3DFace {
        index: usize,
        distance: f32,
    },
    Toggle3DModifier {
        index: usize,
        modifier: Modifier3D,
    },
    Update3DSculpt {
        mode: SculptMode,
        radius: f32,
        strength: f32,
    },
    Keyframe3DObject(usize),
    Update3DMaterial {
        index: usize,
        metallic: f32,
        roughness: f32,
        emission: f32,
        toon_shading: bool,
    },
    Add3DBone(usize),
    Bend3DBone {
        obj_index: usize,
        rot_deg: [f32; 3],
    },
    Toggle3DParticles(bool),
    ExportSvg,
    ImportSvg,
    ImportSvgSequence,
    ImportImage,
    FillLinearGradient,
    ExportGif,
    ExportPngSequence,
    TogglePlayback,
    SetCurrentFrame(u32),
    SetFps(f32),
    SetFrameCount(u32),
    ToggleOnionSkin,
    TogglePinRefFrame,
    SetLayerKeyframe {
        offset_x: f32,
        offset_y: f32,
        scale: f32,
        rotation_deg: f32,
    },
    SetCamera2DKeyframe {
        pan_x: f32,
        pan_y: f32,
        zoom: f32,
        shake: f32,
    },
    ToggleBeatMarker,
    DeleteLayer(EntityId),
    SelectLayer(EntityId),
    RenameLayer {
        id: EntityId,
        name: String,
    },
    ToggleLayerVisibility(EntityId),
    SetLayerOpacity {
        id: EntityId,
        opacity: f32,
    },
    SetLayerBlendMode {
        id: EntityId,
        blend_mode: BlendMode,
    },
    SetLayerClipped {
        id: EntityId,
        clipped: bool,
    },
    MoveLayer {
        id: EntityId,
        delta: isize,
    },
    PreferencesChanged,
}

/// Snapshot of read-only application metrics shown in the status bar and cursor overlay.
#[derive(Debug, Clone, Copy)]
pub struct UiStatus {
    pub zoom: f32,
    pub can_undo: bool,
    pub can_redo: bool,
    pub cached_gpu_tiles: usize,
    pub cpu_tile_bytes: usize,
    pub is_cpu_fallback: bool,
    pub has_autosave: bool,
    pub cursor_pos: Option<[f32; 2]>,
}

/// Persistent UI-only editing state (rename buffer, command palette, right-click menu).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StudioRightTab {
    #[default]
    Layers,
    Scene3D,
    Properties,
}

#[derive(Debug, Default)]
pub struct UiState {
    pub renaming_layer: Option<EntityId>,
    pub rename_buffer: String,
    pub command_palette_open: bool,
    pub command_query: String,
    pub context_menu_pos: Option<[f32; 2]>,
    pub show_accessibility_popup: bool,
    pub node_editor_open: bool,
    pub node_graph: NodeGraph,
    pub asset_hub_open: bool,
    pub asset_hub_query: String,
    pub asset_hub: AssetHubClient,
    pub ai_studio_open: bool,
    pub ai_config: AiConnectionConfig,
    pub ai_prompt: String,
    pub ai_status: String,
    pub tween_offset_x: f32,
    pub tween_offset_y: f32,
    pub tween_scale: f32,
    pub tween_rot_deg: f32,
    pub studio_right_tab: StudioRightTab,
    /// Optional active box selection in screen-space `[x, y, w, h]` for overlay preview.
    pub selection_screen_rect: Option<[f32; 4]>,
    pub cam_pan_x: f32,
    pub cam_pan_y: f32,
    pub cam_zoom: f32,
    pub cam_shake: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_workspace_is_simple() {
        let prefs = UiPreferences::default();
        assert_eq!(prefs.workspace_mode, WorkspaceMode::Simple);
        assert_eq!(prefs.shortcuts.redo, "Ctrl+Shift+Z");
    }
}
