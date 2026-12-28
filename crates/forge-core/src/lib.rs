//! Core primitives, error handling, geometry, memory budgets, and logging for FORGE.

pub mod ai;
pub mod budget;
pub mod error;
pub mod geometry;
pub mod id;
pub mod logging;
pub mod nodes;
pub mod plugin;

pub use ai::{
    AiConnectionConfig, AiDrawAction, AiPlanResponse, AiProviderKind, execute_ai_prompt,
    parse_ai_draw_plan,
};
pub use budget::{HardwareProfile, MemoryBudget};
pub use error::{ForgeError, ForgeResult};
pub use geometry::{CanvasSize, DirtyRect, TILE_SIZE, TILE_SIZE_I32, TileCoord, ViewportTransform};
pub use id::EntityId;
pub use logging::init_logging;
pub use nodes::{GraphNode, NodeGraph, NodeKind, NodeLink};
pub use plugin::{
    ForgePlugin, PluginCapability, PluginMetadata, PluginRegistry, WasmPluginHost, WasmPluginModule,
};
